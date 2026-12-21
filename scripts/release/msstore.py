#!/usr/bin/env python3
# Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
"""Submit the Store MSIX packages of one release to the Microsoft Store (task 251).

Uses the documented Microsoft Store submission API (Partner Center, Entra ID client
credentials). Only the packages and the release notes change; the rest of the listing is
cloned from the last published submission. Credentials come from the environment
(MSSTORE_TENANT_ID, MSSTORE_CLIENT_ID, MSSTORE_CLIENT_SECRET) and are never printed.

    python3 -I scripts/release/msstore.py --version X.Y.Z --dist dist [--notes-file notes.md]
"""

import argparse
import json
import os
import re
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import msix  # noqa: E402

API = "https://manage.devcenter.microsoft.com/v1.0/my/applications"
ARCHES = ("x64", "arm64")
# A pending submission in one of these states is a draft or a dead end: it is replaced.
REPLACEABLE = {"None", "Canceled", "PendingCommit", "CommitFailed", "PreProcessingFailed",
               "CertificationFailed", "ReleaseFailed", "PublishFailed"}
# Notes limit of the Store field.
NOTES_LIMIT = 1500


def package_files(version):
    """Release asset names of the Store packages, by architecture."""
    return {arch: msix.msix_name(version, arch) for arch in ARCHES}


def release_notes(body):
    """The changelog the owner put above the workflow's download text, or '' when there is none."""
    head = re.split(r"^Ascension \S+ Rise of Man \d", body or "", maxsplit=1, flags=re.M)[0]
    head = re.sub(r"!\[[^\]]*\]\([^)]*\)", "", head)  # pictures
    head = re.sub(r"\[([^\]]+)\]\([^)]*\)", r"\1", head)  # links keep their text
    head = re.sub(r"^#+\s*", "", head, flags=re.M)
    head = re.sub(r"^\s*(\|.*|-{3,}|\*{3,})\s*$", "", head, flags=re.M)  # tables, rules
    head = head.replace("**", "").replace("__", "")  # bold
    text = re.sub(r"\n{3,}", "\n\n", head).strip()
    if len(text) > NOTES_LIMIT:
        text = text[: NOTES_LIMIT - 1].rstrip() + "…"
    return text


def plan_pending(status):
    """'none' (no pending submission), 'replace' or 'skip' for a pending submission in this state."""
    if status is None:
        return "none"
    return "replace" if status in REPLACEABLE else "skip"


def edit_submission(submission, names, notes):
    """The create response with the old packages marked for deletion, the new ones added, notes set."""
    sub = dict(submission)
    packages = [dict(p, fileStatus="PendingDelete") for p in sub.get("applicationPackages") or []]
    for name in names:
        packages.append({"fileName": name, "fileStatus": "PendingUpload",
                         "minimumDirectXVersion": "None", "minimumSystemRam": "None"})
    sub["applicationPackages"] = packages
    if notes:
        listings = {}
        for lang, listing in (sub.get("listings") or {}).items():
            listing = dict(listing)
            base = dict(listing.get("baseListing") or {})
            base["releaseNotes"] = notes
            listing["baseListing"] = base
            listings[lang] = listing
        sub["listings"] = listings
    return sub


class Api:
    def __init__(self, token):
        self.token = token

    def call(self, method, url, body=None):
        data = None if body is None else json.dumps(body).encode()
        req = urllib.request.Request(url, data=data, method=method)
        req.add_header("Authorization", "Bearer " + self.token)
        if data is not None:
            req.add_header("Content-Type", "application/json; charset=utf-8")
        try:
            with urllib.request.urlopen(req, timeout=300) as resp:
                raw = resp.read()
        except urllib.error.HTTPError as err:
            raise SystemExit(f"Store API {method} {url.split('/applications/')[-1]} failed: "
                             f"HTTP {err.code} {err.read()[:500].decode(errors='replace')}")
        return json.loads(raw) if raw.strip() else {}


def get_token(tenant, client, secret):
    body = urllib.parse.urlencode({"grant_type": "client_credentials", "client_id": client,
                                   "client_secret": secret,
                                   "resource": "https://manage.devcenter.microsoft.com"}).encode()
    url = f"https://login.microsoftonline.com/{urllib.parse.quote(tenant)}/oauth2/token"
    try:
        with urllib.request.urlopen(urllib.request.Request(url, data=body), timeout=60) as resp:
            token = json.load(resp)["access_token"]
    except urllib.error.HTTPError as err:
        raise SystemExit(f"Entra ID token request failed: HTTP {err.code} (check the three MSSTORE_ secrets)")
    print(f"::add-mask::{token}")
    return token


def upload(url, path):
    data = Path(path).read_bytes()
    req = urllib.request.Request(url, data=data, method="PUT")
    req.add_header("x-ms-blob-type", "BlockBlob")
    req.add_header("Content-Type", "application/zip")
    try:
        urllib.request.urlopen(req, timeout=1800).read()
    except urllib.error.HTTPError as err:
        raise SystemExit(f"Package upload failed: HTTP {err.code}")


def summary(text):
    print(text)
    target = os.environ.get("GITHUB_STEP_SUMMARY")
    if target:
        with open(target, "a", encoding="utf-8") as handle:
            handle.write(text + "\n")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--version", required=True)
    ap.add_argument("--dist", type=Path, required=True, help="folder with the release's MSIX files")
    ap.add_argument("--notes-file", type=Path)
    ap.add_argument("--poll-seconds", type=int, default=900)
    args = ap.parse_args()

    store_id = msix.identity()["storeId"]
    names = package_files(args.version)
    paths = {arch: args.dist / name for arch, name in names.items()}
    missing = [str(p) for p in paths.values() if not p.is_file()]
    if missing:
        raise SystemExit("missing packages: " + ", ".join(missing))
    notes = release_notes(args.notes_file.read_text(encoding="utf-8")) if args.notes_file else ""
    package_version = msix.package_version(args.version)

    api = Api(get_token(os.environ["MSSTORE_TENANT_ID"], os.environ["MSSTORE_CLIENT_ID"],
                        os.environ["MSSTORE_CLIENT_SECRET"]))
    app_url = f"{API}/{store_id}"
    app = api.call("GET", app_url)
    pending = (app.get("pendingApplicationSubmission") or {}).get("id")
    status = api.call("GET", f"{app_url}/submissions/{pending}/status")["status"] if pending else None
    action = plan_pending(status)
    if action == "skip":
        print(f"::warning::Microsoft Store: version {args.version} not submitted; submission {pending} "
              f"is in state {status}. The next release will submit.")
        summary(f"### Microsoft Store\nVersion {args.version} skipped: submission `{pending}` is `{status}`.")
        return 0
    if action == "replace":
        print(f"Deleting the draft submission {pending} (state {status})")
        api.call("DELETE", f"{app_url}/submissions/{pending}")

    created = api.call("POST", f"{app_url}/submissions")
    sid = created["id"]
    with tempfile.TemporaryDirectory() as tmp:
        bundle = Path(tmp) / "packages.zip"
        with zipfile.ZipFile(bundle, "w", zipfile.ZIP_STORED) as zf:
            for arch in ARCHES:
                zf.write(paths[arch], names[arch])
        upload(created["fileUploadUrl"], bundle)
    edited = edit_submission(created, list(names.values()), notes)
    api.call("PUT", f"{app_url}/submissions/{sid}", edited)
    api.call("POST", f"{app_url}/submissions/{sid}/commit")

    deadline = time.time() + args.poll_seconds
    while True:
        state = api.call("GET", f"{app_url}/submissions/{sid}/status")
        status = state["status"]
        if status not in ("PendingCommit", "CommitStarted") or time.time() > deadline:
            break
        time.sleep(15)
    details = state.get("statusDetails") or {}
    for error in details.get("errors") or []:
        print(f"::error::Microsoft Store: {error.get('code')} {error.get('details')}")
    summary(f"### Microsoft Store\nVersion {args.version} (package {package_version}): submission `{sid}`, "
            f"status `{status}`; release notes {'set' if notes else 'left as they were'}.")
    return 1 if status in ("CommitFailed", "PreProcessingFailed", "PendingCommit") else 0


if __name__ == "__main__":
    sys.exit(main())

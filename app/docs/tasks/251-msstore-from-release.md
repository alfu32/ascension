# Task 251: Submit to the Microsoft Store from the Release workflow

Owner, chat 2026-12-21: "it would be very helpful to be able to release to msstore from the release
workflow." Issue #250.

Today every release builds the Store-associated MSIX for x64 and arm64 (job `desktop`,
`packaging/windows/package.ps1`), and the owner uploads it to Partner Center by hand.

**Goal:** after a release is published, the workflow creates a Microsoft Store submission with the
new packages and commits it, so it goes to certification on its own.

## Read first

- `.github/workflows/release.yaml`: jobs `tag`, `validate`, `linux`, `desktop`, `publish`.
- `packaging/windows/package.ps1` and `packaging/windows/store-identity.json`. The identity is
  `K3D0.Ascension-CE`, Store ID `9NMRFVFPS745`, publisher `CN=7F0CBC95-…`. Check what the MSIX
  is signed with and whether the Store package needs a different signature from the sideload one.
- `packaging/microsoft-store-kit/README.md` and `documentation/SUBMISSION.md`.
- Microsoft's documentation for the Microsoft Store Developer CLI (`msstore`, action
  `microsoft/setup-msstore-cli`) and for the Store submission API (Partner Center), including:
  - the Entra ID app setup;
  - pending submissions;
  - packages for several architectures (an `.msixbundle` or several packages in one submission).

## Change

1. **A new job `msstore`** in `release.yaml`:
   - It needs `publish`, so the GitHub release is out first; a Store failure never blocks or
     undoes it.
   - It runs on push of a version tag and on `workflow_dispatch`. A manual run takes a version
     input, so a past release can be resubmitted.
   - **Gate:** it runs only when the four secrets below exist **and** the repository variable
     `MSSTORE_PUBLISH` is `true`. Otherwise it is skipped with one notice line, so releases work
     as today until the owner turns it on.
2. **Package:**
   - Download the release's x64 and arm64 Store MSIX from the job artifacts or the release assets.
   - Submit both architectures, as an `.msixbundle` or as two packages in one submission,
     whichever the CLI or API supports cleanly.
   - The package identity, publisher and version must match Partner Center. The Store version is
     `X.Y.Z.0`; check how `package.ps1` maps it.
3. **Submission:**
   - Update the packages only. The listing text, pictures, prices and age rating stay as they are
     in Partner Center; the kit stays manual.
   - Set "What's new in this version" from the release's changelog when the API allows it,
     otherwise leave it.
   - Commit the submission.
4. **A pending submission** (the cadence is often daily, and certification takes hours to days):
   - If the existing submission is still a draft, replace it.
   - If it is in certification or publishing, do not cancel it. Skip this version with a
     `::warning::` that names the version and the state. The next release will submit.
   - Report the submission id and its status in the job summary.
5. **Secrets and variable** (names fixed here; the owner creates them):
   - `MSSTORE_TENANT_ID`, `MSSTORE_CLIENT_ID`, `MSSTORE_CLIENT_SECRET`, `MSSTORE_SELLER_ID`;
   - the variable `MSSTORE_PUBLISH`;
   - the Store ID comes from `store-identity.json`, not from a secret.

   Never print them. Mask anything derived from them.
6. **Docs.** A "Release to the Microsoft Store" section in
   `packaging/microsoft-store-kit/README.md` (and `SUBMISSION.md` if it covers uploads):
   - the owner's one-time setup:
     - an Entra ID app associated in Partner Center (Account settings → User management →
       Microsoft Entra applications) with the Manager role;
     - where to find the tenant ID, client ID and seller ID;
     - creating a client secret and when it expires;
     - the GitHub secrets and the variable;
   - the requirement that the app already has one submission made by hand in Partner Center
     (the API needs it);
   - what the job does with a pending submission;
   - how to run it by hand for an older version.

## Testing and limits

- No Store credentials exist in this environment and none may be requested.
- Validate the workflow with `actionlint` if it is available (fetch it into the scratchpad if
  not), and check YAML syntax.
- Dry-run any script logic that needs no credentials:
  - the version mapping;
  - the bundle creation, which can only run on Windows: describe it, do not fake it;
  - the gate expressions.
- Say plainly what could not be run. The first real run happens when the owner adds the secrets
  and sets the variable.
- Keep to `.github/workflows/release.yaml`, small helper scripts under `packaging/windows/` or
  `scripts/release/`, and the docs. No crate changes, so the cargo gate only needs to stay green
  (nothing in `app/` changes).
- New files start with the copyright notice (`python3 -I scripts/release/check_headers.py --fix`).
  Run `python3 -I scripts/release/third_party_notices.py --check`. The GitHub actions used are
  not shipped, but name them in the report.

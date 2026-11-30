// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The fleet console (task 190): plain script, no framework, nothing fetched from elsewhere.
// It speaks only to the master's API (`api/v1/`), with its session cookie. Every text from the
// server goes into the page as text, never as markup. Secrets (a new instance's password and
// token, a rotation's result) live only in this page's memory until hidden, never in storage.
"use strict";

(() => {
  const app = document.getElementById("app");

  const TABS = [
    ["instances", "Instances", "cities"],
    ["create", "New instance", "flag"],
    ["versions", "Versions", "research"],
    ["presets", "Presets", "pic_scroll"],
    ["audit", "Audit", "pic_shield"],
  ];
  const DAY_NAMES = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const DROP = [
    ["pause-then-computer", "Pause, then computer"],
    ["idle", "Units stand idle"],
    ["computer", "Computer at once"],
  ];
  const PLACEMENT = [["separate", "Own home worlds"], ["together", "Together on one planet"]];
  const NAME_RULE = /^[a-z0-9-]{1,24}$/;
  const SPARK_HOURS = 24;
  const SPARK_BUCKET = 900;

  // The options a new instance's match starts from: the game's own defaults (rom serve's
  // admin page uses the same).
  const defaultOptions = () => ({
    style: "map.many_worlds", seed: 7, humans: 2, computers: [{ profile: "balanced", difficulty: "easiest" }],
    age: 0, speed: 100, start_placement: "separate", on_disconnect: "pause-then-computer",
    wait_seconds: 120, autosave_minutes: 5, countdown_seconds: 5, curfew: "", city_area: "on",
    gather_rate: 100, research_speed: 100, home_size: "",
  });

  const state = {
    signedIn: null,
    auth: "token",
    loginPage: null,
    who: "",
    loginError: "",
    tab: "instances",
    instances: [],
    host: null,
    versions: null,
    presets: [],
    audit: [],
    selected: null,
    log: null,
    secrets: null,
    link: null,
    draft: null,
    upgrade: { version: "", force: false },
    busy: false,
    error: "",
    notice: "",
    create: null,
    choices: null,
    choicesFor: null,
    choicesError: "",
    rows: [],
    checked: null,
    curfewPending: false,
    buildTag: "",
  };

  function freshCreate() {
    return { name: "", title: "", version: "", memoryMiB: 2048, cpu: 100, public: false, match: "page", preset: "", options: defaultOptions(), presetName: "" };
  }
  state.create = freshCreate();

  // ---- helpers

  function el(tag, props, ...children) {
    const node = document.createElement(tag);
    for (const [key, value] of Object.entries(props || {})) {
      if (value === undefined || value === null || value === false) continue;
      if (key === "class") node.className = value;
      else if (key === "text") node.textContent = value;
      else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
      else if (key === "value" || key === "checked" || key === "disabled" || key === "selected") node[key] = value;
      else node.setAttribute(key, value === true ? "" : String(value));
    }
    append(node, children);
    return node;
  }

  function append(node, children) {
    for (const child of children.flat(Infinity)) {
      if (child === null || child === undefined || child === false) continue;
      node.append(child instanceof Node ? child : document.createTextNode(String(child)));
    }
  }

  const SVG_NS = "http://www.w3.org/2000/svg";
  function svg(tag, attrs, ...children) {
    const node = document.createElementNS(SVG_NS, tag);
    for (const [key, value] of Object.entries(attrs || {})) {
      if (key === "text") node.textContent = value;
      else node.setAttribute(key, String(value));
    }
    append(node, children);
    return node;
  }

  const copy = (value) => JSON.parse(JSON.stringify(value));
  function stable(value) {
    if (Array.isArray(value)) return `[${value.map(stable).join(",")}]`;
    if (value && typeof value === "object") return `{${Object.keys(value).sort().map((k) => `${JSON.stringify(k)}:${stable(value[k])}`).join(",")}}`;
    return JSON.stringify(value === undefined ? null : value);
  }
  const same = (a, b) => stable(a) === stable(b);
  const icon = (name) => el("img", { src: `art/icons/${name}.svg`, alt: "", "aria-hidden": "true" });
  const heading = (iconName, text, level = "h2") => el(level, { class: "asc-heading" }, iconName ? icon(iconName) : null, text);
  const enc = encodeURIComponent;

  function gameTime(tick) {
    if (tick == null) return "—";
    const s = Math.floor(tick / 20), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    return `${h ? `${h}:` : ""}${String(m).padStart(h ? 2 : 1, "0")}:${String(r).padStart(2, "0")}`;
  }

  function bytes(value) {
    if (value == null || value === "" || Number.isNaN(Number(value))) return "—";
    const units = ["B", "KiB", "MiB", "GiB", "TiB"];
    let number = Number(value), index = 0;
    while (number >= 1024 && index < units.length - 1) { number /= 1024; index += 1; }
    return `${number.toFixed(index ? 1 : 0)} ${units[index]}`;
  }

  const percent = (value) => (value == null ? "—" : `${value} %`);

  class Unauthorized extends Error {}

  async function api(path, body, method) {
    const options = { method: method || (body === undefined ? "GET" : "POST"), credentials: "same-origin", headers: { Accept: "application/json" } };
    if (body !== undefined) {
      options.headers["Content-Type"] = "application/json";
      options.body = JSON.stringify(body);
    }
    const response = await fetch(`api/v1/${path}`, options);
    const data = await response.json().catch(() => ({}));
    if (response.status === 401 && path !== "login") {
      signedOut(data);
      throw new Unauthorized(data.error || "sign in first");
    }
    if (!response.ok) throw new Error(data.error || `${response.status} ${response.statusText}`);
    return data;
  }

  function signedOut(data) {
    state.signedIn = false;
    if (data && data.auth) state.auth = data.auth;
    if (data && data.login !== undefined) state.loginPage = data.login;
    state.secrets = null;
    state.link = null;
  }

  function failed(failure) {
    state.busy = false;
    if (!(failure instanceof Unauthorized)) state.error = failure.message;
    render();
  }

  // ---- loading

  async function refresh() {
    const calls = [["Instances", "instances"], ["Host", "host?history=none"]];
    const want = (name) => state.tab === name || state.versions === null;
    if (want("versions") || state.tab === "create" || state.selected) calls.push(["Versions", "versions"]);
    if (want("presets") || state.tab === "create") calls.push(["Presets", "presets"]);
    if (state.tab === "audit") calls.push(["Audit", "audit"]);
    const results = await Promise.allSettled(calls.map(([, path]) => api(path)));
    const failures = [];
    results.forEach((result, index) => {
      const [label] = calls[index];
      if (result.status !== "fulfilled") {
        if (!(result.reason instanceof Unauthorized)) failures.push(`${label}: ${result.reason.message}`);
        return;
      }
      const value = result.value;
      if (label === "Instances") state.instances = value.instances || [];
      if (label === "Host") state.host = value;
      if (label === "Versions") state.versions = value;
      if (label === "Presets") state.presets = value.presets || [];
      if (label === "Audit") state.audit = value.audit || [];
    });
    if (failures.length) state.error = failures.join(" · ");
    if (state.selected && !state.instances.some((i) => i.name === state.selected)) state.selected = null;
    render();
    if (state.versions?.build?.running) scheduleBuildPoll();
  }

  let buildTimer = null;
  function scheduleBuildPoll() {
    if (buildTimer) return;
    buildTimer = window.setTimeout(async () => {
      buildTimer = null;
      if (!state.signedIn) return;
      try {
        state.versions = await api("versions");
        const build = state.versions.build || {};
        if (build.running) scheduleBuildPoll();
        else if (build.last) state.notice = `Version ${build.last.tag}: ${build.last.outcome}.`;
        render();
      } catch (failure) { if (failure instanceof Unauthorized) render(); }
    }, 2000);
  }

  async function poll() {
    if (!state.signedIn || state.busy) return;
    try {
      await refresh();
      if (state.log && state.selected === state.log.name) {
        state.log.lines = (await api(`instances/${enc(state.log.name)}/log?lines=200`)).lines || [];
        render();
      }
    } catch (failure) { if (failure instanceof Unauthorized) render(); }
  }

  // ---- actions

  async function action(path, body, done, method) {
    state.busy = true; state.error = ""; state.notice = ""; render();
    try {
      const data = await api(path, body, method);
      if (done) done(data);
      state.busy = false;
      await refresh();
    } catch (failure) { failed(failure); }
  }

  function instanceAction(i, verb, question, notice, body = {}) {
    if (question && !window.confirm(question)) return;
    action(`instances/${enc(i.name)}/${verb}`, body, (data) => {
      state.notice = typeof notice === "function" ? notice(data) : notice;
    });
  }

  // A new page password or access token, shown once.
  function rotate(i, verb, what) {
    if (!window.confirm(`Make a new ${what} for ${i.name}? The old one stops working at once; nothing restarts.`)) return;
    action(`instances/${enc(i.name)}/${verb}`, {}, (data) => {
      showSecrets(`${i.name}: the new ${what}. Keep it now: it is shown this once.`, [[what[0].toUpperCase() + what.slice(1), data[verb]]]);
    });
  }

  // A secret is shown once: it stays in this page's memory until hidden or signed out.
  function showSecrets(title, items) {
    state.secrets = { title, items };
  }

  async function copyText(text) {
    try {
      await navigator.clipboard.writeText(text);
      state.notice = "Copied.";
    } catch (_) {
      state.notice = "The browser refused the clipboard: select the text and copy it.";
    }
    render();
  }

  // "Open admin": the window opens with the click (so no popup blocker stops it), then goes to
  // the ticket link, which is valid 60 s and works once.
  async function openAdmin(i) {
    const tab = window.open("", "_blank");
    state.error = ""; state.notice = "";
    try {
      const data = await api(`instances/${enc(i.name)}/ticket`, {});
      if (tab) {
        tab.opener = null;
        tab.location.href = data.link;
        state.link = null;
      } else {
        state.link = { name: i.name, href: data.link };
      }
      render();
    } catch (failure) {
      if (tab) tab.close();
      failed(failure);
    }
  }

  async function showLog(i) {
    try {
      const data = await api(`instances/${enc(i.name)}/log?lines=200`);
      state.log = { name: i.name, lines: data.lines || [] };
      render();
    } catch (failure) { failed(failure); }
  }

  function purge(i) {
    if (!window.confirm(`Purge ${i.name}? Its archived files, saves and matches are deleted for good.`)) return;
    const typed = window.prompt(`To purge it for good, type the instance's name: ${i.name}`);
    if (typed === null) return;
    if (typed.trim() !== i.name) { state.error = "The name did not match; nothing was purged."; render(); return; }
    action(`instances/${enc(i.name)}/purge`, { confirm: i.name }, () => {
      state.notice = `${i.name} purged.`;
      state.selected = null;
    });
  }

  // ---- the create form's choices and curfew rows

  async function loadChoices() {
    const version = state.create.version;
    if (state.choicesFor === version && (state.choices || state.choicesError)) return;
    state.choicesFor = version;
    try {
      const data = await api(`choices${version ? `?version=${enc(version)}` : ""}`);
      if (state.choicesFor !== version) return;
      state.choices = data;
      state.choicesError = "";
      const styles = data.choices?.styles || [];
      const o = state.create.options;
      if (styles.length && !styles.some((s) => s.key === o.style)) o.style = styles[0].key;
    } catch (failure) {
      if (failure instanceof Unauthorized) return render();
      state.choices = null;
      state.choicesError = failure.message;
    }
    render();
  }

  let curfewTimer = null;
  function rowsChanged() {
    state.curfewPending = true;
    render();
    window.clearTimeout(curfewTimer);
    curfewTimer = window.setTimeout(checkRows, 150);
  }

  async function checkRows() {
    const rows = copy(state.rows);
    try {
      const checked = await api("curfew", { rows });
      if (!same(rows, state.rows)) return;
      state.checked = checked;
      state.curfewPending = false;
      if (!checked.error && checked.errors.every((e) => !e)) state.create.options.curfew = checked.roster;
      render();
    } catch (failure) { failed(failure); }
  }

  async function loadRoster(text) {
    state.rows = [];
    state.checked = null;
    state.create.options.curfew = text || "";
    if (!text) return;
    try {
      const checked = await api("curfew", { text });
      state.rows = checked.rows || [];
      state.checked = checked;
      render();
    } catch (failure) { failed(failure); }
  }

  const curfewWrong = () => state.curfewPending || (state.checked && (state.checked.error || state.checked.errors.some(Boolean)) && same(state.checked.rows, state.rows));

  const minutesOf = (text) => {
    const [h, m] = String(text).split(":").map(Number);
    return h * 60 + m;
  };
  function timeOptions(withEnd, value) {
    const list = [];
    for (let m = 0; m <= (withEnd ? 1440 : 1425); m += 15) list.push(`${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`);
    if (value && !list.includes(value)) list.push(value);
    return list.map((t) => el("option", { value: t, text: t, selected: t === value }));
  }

  function rowNote(row) {
    const days = row.days.map((on, i) => (on ? DAY_NAMES[i] : null)).filter(Boolean);
    if (!days.length) return "";
    const from = minutesOf(row.from), to = minutesOf(row.to);
    if (to > from) return `${days.join(", ")} · ${row.from}–${row.to} UTC`;
    if (days.length === 1) {
      const next = DAY_NAMES[(row.days.indexOf(true) + 1) % 7];
      return `${days[0]} ${row.from} until ${next} ${row.to} UTC (runs past midnight)`;
    }
    return `${days.join(", ")} · ${row.from} until ${row.to} the next day, UTC (runs past midnight)`;
  }

  // The admin page's curfew editor (task 187): one row per interval, then the week strip.
  function curfewEditor() {
    const rows = state.rows;
    const checked = state.checked;
    const current = checked && same(checked.rows, rows);
    const setRow = (i, change) => { state.rows = state.rows.map((r, j) => (j === i ? { ...r, ...change } : r)); rowsChanged(); };
    const toggle = (i, k) => setRow(i, { days: state.rows[i].days.map((on, j) => (j === k ? !on : on)) });
    const items = rows.map((row, i) => {
      const error = current ? checked.errors[i] : null;
      const dayButtons = DAY_NAMES.map((d, k) => el("button", {
        type: "button", class: `asc-segment day ${row.days[k] ? "active" : ""}`, "aria-pressed": row.days[k] ? "true" : "false",
        onclick: () => toggle(i, k),
      }, d));
      const quick = [
        ["Every day", [true, true, true, true, true, true, true]],
        ["Weekdays", [true, true, true, true, true, false, false]],
        ["Weekend", [false, false, false, false, false, true, true]],
      ].map(([label, days]) => el("button", { type: "button", class: "asc-segment pick", onclick: () => setRow(i, { days }) }, label));
      return el("div", { class: `asc-interval ${error ? "wrong" : ""}`, role: "group", "aria-label": `Interval ${i + 1}` },
        el("div", { class: "asc-interval-line" },
          el("div", { class: "asc-segments", role: "group", "aria-label": "Days" }, dayButtons),
          el("div", { class: "asc-segments", role: "group", "aria-label": "Quick picks" }, quick)),
        el("div", { class: "asc-interval-line" },
          el("div", { class: "asc-interval-times" },
            el("label", {}, "From", el("select", { id: `curfew-from-${i}`, class: "asc-input time", "aria-label": `Interval ${i + 1}: from (UTC)`, onchange: (e) => setRow(i, { from: e.target.value }) }, timeOptions(false, row.from))),
            el("label", {}, "To", el("select", { id: `curfew-to-${i}`, class: "asc-input time", "aria-label": `Interval ${i + 1}: to (UTC)`, onchange: (e) => setRow(i, { to: e.target.value }) }, timeOptions(true, row.to)))),
          el("button", { type: "button", class: "asc-button danger", "aria-label": `Delete interval ${i + 1}`, onclick: () => { state.rows = state.rows.filter((_, j) => j !== i); rowsChanged(); } }, "Delete")),
        error ? el("div", { class: "asc-interval-note wrong", role: "alert" }, error) : el("div", { class: "asc-interval-note" }, rowNote(row)));
    });
    return el("div", { class: "asc-curfew" },
      items.length ? items : el("p", { class: "asc-muted" }, "No curfew: players may fight at any hour."),
      el("div", { class: "asc-actions" },
        el("button", { type: "button", class: "asc-button", onclick: () => { state.rows = [...state.rows, { days: [true, true, true, true, true, false, false], from: "22:00", to: "07:00" }]; rowsChanged(); } }, "Add interval"),
        rows.length ? el("button", { type: "button", class: "asc-button danger", onclick: () => { state.rows = []; rowsChanged(); } }, "No curfew") : null),
      current && checked.error ? el("div", { class: "asc-curfew-error", role: "alert" }, checked.error) : null,
      weekStrip(current ? checked.strip : null));
  }

  function weekStrip(strip) {
    const label = 30, cell = 5, rowH = 14, top = 14;
    const width = label + 96 * cell, height = top + 7 * (rowH + 2);
    const parts = [];
    for (const h of [0, 6, 12, 18, 24]) {
      parts.push(svg("text", { x: label + h * 4 * cell - (h === 24 ? 12 : h ? 5 : 0), y: 10, text: String(h).padStart(2, "0") }));
    }
    for (let d = 0; d < 7; d++) {
      const y = top + d * (rowH + 2);
      parts.push(svg("text", { x: 0, y: y + 10, text: DAY_NAMES[d] }));
      parts.push(svg("rect", { class: "day-back", x: label, y, width: 96 * cell, height: rowH }));
      if (strip) {
        let start = -1;
        for (let q = 0; q <= 96; q++) {
          const on = q < 96 && strip[d * 96 + q] === "1";
          if (on && start < 0) start = q;
          if (!on && start >= 0) {
            parts.push(svg("rect", { class: "on", x: label + start * cell, y, width: (q - start) * cell, height: rowH }));
            start = -1;
          }
        }
      }
    }
    for (const h of [6, 12, 18]) parts.push(svg("line", { class: "grid", x1: label + h * 4 * cell, x2: label + h * 4 * cell, y1: top, y2: height }));
    return svg("svg", { class: "asc-strip", viewBox: `0 0 ${width} ${height}`, role: "img", "aria-label": "The week's curfew hours, UTC" }, parts);
  }

  // ---- the create form

  // The options as the API takes them: numbers as numbers, blank optional values left out.
  function optionsToSend() {
    const o = state.create.options;
    const out = {};
    for (const [key, value] of Object.entries(o)) {
      if (value === "" || value === null || value === undefined) continue;
      out[key] = value;
    }
    if (!out.curfew) delete out.curfew;
    return out;
  }

  function summary(o) {
    if (!o) return "";
    const c = state.choices?.choices;
    const name = (list, key, field = "key") => (list || []).find((x) => x[field] === key)?.name;
    const comps = (o.computers || []).length;
    const parts = [
      name(c?.styles, o.style) || o.style || "default map",
      o.seed != null ? `seed ${o.seed}` : null,
      o.humans != null ? `${o.humans} ${o.humans === 1 ? "person" : "people"} + ${comps} ${comps === 1 ? "computer" : "computers"}` : null,
      o.age != null ? (name(c?.ages, o.age, "ordinal") || `age ${o.age + 1}`) : null,
      o.speed != null ? `${o.speed} %` : null,
    ];
    if (o.gather_rate != null && o.gather_rate !== 100) parts.push(`gathering ${o.gather_rate} %`);
    if (o.research_speed != null && o.research_speed !== 100) parts.push(`research ${o.research_speed} %`);
    if (o.curfew) parts.push(`curfew ${o.curfew} UTC`);
    return parts.filter(Boolean).join(" · ");
  }

  function createProblem() {
    const c = state.create;
    if (!NAME_RULE.test(c.name)) return "Name: 1 to 24 of a–z, 0–9 and -.";
    if (!c.version) return "Version: choose a built version.";
    if (!(Number(c.memoryMiB) >= 64)) return "Memory limit: at least 64 MiB.";
    if (!(Number(c.cpu) >= 1)) return "Processor limit: at least 1 %.";
    if (c.match === "preset" && !c.preset) return "Preset: choose one.";
    if (c.match === "options" && curfewWrong()) return "Curfew: fix the intervals first.";
    return "";
  }

  async function submitCreate() {
    const c = state.create;
    const problem = createProblem();
    if (problem) { state.error = problem; render(); return; }
    const body = {
      name: c.name, title: c.title.trim(), version: c.version, public: c.public,
      memory_max: Math.round(Number(c.memoryMiB) * 1024 * 1024), cpu_quota: Math.round(Number(c.cpu)),
    };
    if (c.match === "preset") body.preset = c.preset;
    if (c.match === "options") body.options = optionsToSend();
    state.busy = true; state.error = ""; state.notice = `Creating ${c.name}; it waits for the game to answer…`; render();
    try {
      const data = await api("instances", body);
      showSecrets(`${data.name} created${data.ready ? "" : " (its game did not answer yet: see its log)"}. Keep these now: they are shown this once.`, [
        ["Page password", data.password],
        ["Access token", data.token],
      ]);
      state.notice = "";
      state.selected = data.name;
      state.tab = "instances";
      state.create = freshCreate();
      state.rows = []; state.checked = null;
      state.busy = false;
      await refresh();
    } catch (failure) { failed(failure); }
  }

  async function savePreset() {
    const name = state.create.presetName.trim();
    if (!name) { state.error = "Name the preset first."; render(); return; }
    if (curfewWrong()) { state.error = "Curfew: fix the intervals first."; render(); return; }
    await action("presets", { name, options: optionsToSend() }, (data) => {
      state.presets = data.presets || [];
      state.notice = `Preset "${name}" saved.`;
    });
  }

  // ---- the views

  function login() {
    if (state.auth === "archisource") {
      return el("main", { class: "asc-login" },
        el("section", { class: "asc-panel" },
          el("img", { class: "asc-emblem", src: "art/chrome/emblem.svg", alt: "" }),
          el("h1", {}, "Ascension Fleet"),
          el("p", { class: "asc-muted" }, "This console uses your ArchiSource sign-in. Your account needs the ascension.fleet permission."),
          state.loginError ? el("div", { class: "asc-error", role: "alert" }, state.loginError) : null,
          el("div", { class: "asc-actions spread" },
            state.loginPage ? el("a", { class: "asc-button gold", href: state.loginPage, rel: "noopener" }, "Sign in on ArchiSource") : el("span", { class: "asc-muted" }, "Sign in on ArchiSource in this browser, then try again."),
            el("button", { class: "asc-button", type: "button", onclick: start }, "Try again"))));
    }
    let input;
    const submit = async (event) => {
      event.preventDefault();
      state.loginError = "";
      try {
        const data = await api("login", { token: input.value });
        input.value = "";
        state.signedIn = true;
        state.who = data.who || "";
        render();
        await refresh();
      } catch (failure) {
        state.loginError = failure.message;
        render();
      }
    };
    input = el("input", { id: "token", class: "asc-input", type: "password", name: "token", autocomplete: "current-password", spellcheck: "false", required: true, autofocus: true });
    return el("main", { class: "asc-login" },
      el("section", { class: "asc-panel" },
        el("img", { class: "asc-emblem", src: "art/chrome/emblem.svg", alt: "" }),
        el("h1", {}, "Ascension Fleet"),
        el("p", { class: "asc-muted" }, "Sign in with the fleet's login token (rom-fleet master init-token printed it once)."),
        state.loginError ? el("div", { class: "asc-error", role: "alert" }, state.loginError) : null,
        el("form", { onsubmit: submit },
          el("label", { class: "asc-field", for: "token" }, el("span", { class: "asc-label" }, "Login token"), input),
          el("button", { class: "asc-button gold", type: "submit" }, "Sign in"))));
  }

  function pill(kind, text) {
    return el("span", { class: `fleet-pill ${kind}` }, el("span", { class: "asc-dot" }), text);
  }

  function managerPill(i) {
    const map = { running: ["on", "Running"], stopped: ["", "Stopped"], failed: ["failed", "Failed"], archived: ["", "Archived"] };
    const [kind, text] = map[i.state] || ["", i.state];
    return pill(kind, i.adopted ? (i.state === "running" ? "Own service" : text) : text);
  }

  function gamePill(i) {
    if (i.state === "archived") return el("span", { class: "asc-muted" }, "—");
    if (i.adopted) return i.live ? pill("on", "Running") : pill("failed", "Not answering");
    if (i.state !== "running") return pill("", "Stopped");
    const map = { running: ["on", "Running"], starting: ["moving", "Starting"], stopping: ["moving", "Stopping"], stopped: ["", "Stopped"], crashed: ["failed", "Crashed"] };
    if (!i.game) return i.live ? pill("on", "Running") : pill("moving", "Unknown");
    const [kind, text] = map[i.game] || ["", i.game];
    return pill(kind, text);
  }

  function meter(used, limit, text) {
    const share = used != null && limit ? Math.min(1, Number(used) / Number(limit)) : 0;
    const fill = el("div", { class: `fleet-fill ${share >= 0.95 ? "full" : share >= 0.8 ? "high" : ""}` });
    fill.style.width = `${Math.round(share * 100)}%`;
    return el("div", { class: "fleet-meter" }, el("span", {}, text), el("div", { class: "fleet-track", role: "img", "aria-label": text }, fill));
  }

  // 24 hours of processor (cyan) and memory (gold), each against its own scale.
  function sparkline(points, memLimit, label) {
    const width = 132, height = 32, pad = 3;
    const end = Date.now() / 1000, begin = end - SPARK_HOURS * 3600;
    const x = (at) => pad + Math.max(0, Math.min(1, (at - begin) / (end - begin))) * (width - pad * 2);
    const cpuMax = Math.max(100, ...points.map((p) => Number(p.cpu || 0)));
    const memMax = Math.max(1, Number(memLimit || 0), ...points.map((p) => Number(p.mem || 0)));
    // Each bucket spans its 15 minutes, so a single bucket shows too.
    const line = (key, max) => points.filter((p) => p[key] != null).map((p) => {
      const y = (height - pad - (Number(p[key]) / max) * (height - pad * 2)).toFixed(1);
      return `${x(p.at).toFixed(1)},${y} ${x(p.at + SPARK_BUCKET).toFixed(1)},${y}`;
    }).join(" ");
    const parts = [];
    if (points.length) {
      parts.push(svg("polyline", { class: "mem", fill: "none", "stroke-width": 1.5, points: line("mem", memMax) }));
      parts.push(svg("polyline", { class: "cpu", fill: "none", "stroke-width": 1.5, points: line("cpu", cpuMax) }));
    }
    return svg("svg", { class: "fleet-spark", viewBox: `0 0 ${width} ${height}`, preserveAspectRatio: "none", role: "img", "aria-label": label },
      svg("title", { text: label }), parts);
  }

  function instanceRow(i) {
    const s = i.sample || {};
    const live = i.live || {};
    const players = i.live ? live.players : s.players;
    const select = () => {
      state.selected = state.selected === i.name ? null : i.name;
      state.draft = null; state.log = null; state.link = null;
      state.upgrade = { version: "", force: false };
      render();
    };
    return el("tr", { class: `instance ${state.selected === i.name ? "selected" : ""} ${i.state === "archived" ? "archived" : ""}`, onclick: select },
      el("td", { class: "fleet-inst wrap" },
        el("button", { type: "button", class: "asc-toggle", "aria-expanded": state.selected === i.name ? "true" : "false", onclick: (e) => { e.stopPropagation(); select(); } },
          el("strong", {}, i.name)),
        i.default ? el("span", { class: "fleet-badge default", title: "Answers the old /ws and /status links" }, "default") : null,
        i.public ? el("span", { class: "fleet-badge public", title: "Listed for the launcher" }, "public") : null,
        i.adopted ? el("span", { class: "fleet-badge adopted", title: "Still run by its own service" }, "adopted") : null,
        el("small", {}, i.title || "(no title)")),
      el("td", {}, i.version),
      el("td", {}, managerPill(i)),
      el("td", {}, gamePill(i)),
      el("td", { class: "num" }, players ?? "—"),
      el("td", {}, i.live?.phase || "—"),
      el("td", { class: "num", title: live.tick != null ? `tick ${live.tick}` : "" }, i.live ? gameTime(live.tick) : "—"),
      el("td", { class: "num" }, percent(s.cpuPct), el("small", { class: "asc-muted" }, ` / ${i.cpuQuota} %`)),
      el("td", {}, meter(s.rss, i.memoryMax, `${bytes(s.rss)} / ${bytes(i.memoryMax)}`)),
      el("td", { class: "num" }, bytes(s.disk)),
      el("td", {}, sparkline(i.spark || [], i.memoryMax, `${i.name}: processor and memory over 24 hours`)));
  }

  function totalRows() {
    const host = state.host;
    if (!host) return [];
    const sum = host.instances || {};
    const now = host.now || {};
    const rest = host.rest || {};
    const running = state.instances.filter((i) => i.state === "running");
    const limits = running.reduce((total, i) => total + Number(i.memoryMax || 0), 0);
    const cores = Number(host.cpus || 1) * 100;
    return [
      el("tr", { class: "total" },
        el("td", {}, "All instances", el("small", { class: "asc-muted" }, ` · ${running.length} of ${state.instances.filter((i) => i.state !== "archived").length} running`)),
        el("td", {}), el("td", {}), el("td", {}),
        el("td", { class: "num" }, sum.players ?? 0), el("td", {}), el("td", {}),
        el("td", { class: "num" }, percent(sum.cpuPct)),
        el("td", {}, meter(sum.rss, limits, `${bytes(sum.rss)} / ${bytes(limits)}`)),
        el("td", { class: "num" }, bytes(sum.disk)),
        el("td", {})),
      el("tr", { class: "total" },
        el("td", {}, "The host", el("small", { class: "asc-muted" }, ` · ${host.cpus} processors · load ${now.load1 != null ? (now.load1 / 100).toFixed(2) : "—"}`)),
        el("td", {}), el("td", {}), el("td", {}), el("td", {}), el("td", {}), el("td", {}),
        el("td", { class: "num" }, percent(now.cpuPct), el("small", { class: "asc-muted" }, ` / ${cores} %`)),
        el("td", {}, meter(now.memUsed, now.memTotal, `${bytes(now.memUsed)} / ${bytes(now.memTotal)}`)),
        el("td", {}, meter(now.diskUsed, now.diskTotal, `${bytes(now.diskUsed)} / ${bytes(now.diskTotal)}`)),
        el("td", {}, sparkline(host.spark || [], now.memTotal, "The host: processor and memory over 24 hours"))),
      el("tr", { class: "total" },
        el("td", {}, "The rest of the host", el("small", { class: "asc-muted" }, " · nginx, other sites")),
        el("td", {}), el("td", {}), el("td", {}), el("td", {}), el("td", {}), el("td", {}),
        el("td", { class: "num" }, percent(rest.cpuPct)),
        el("td", {}, bytes(rest.memUsed)),
        el("td", {}), el("td", {})),
    ];
  }

  function instancesView() {
    const list = state.instances;
    const selected = list.find((i) => i.name === state.selected);
    return el("div", { class: "asc-grid" },
      el("section", { class: "asc-panel asc-wide" }, heading("cities", "Instances"),
        list.length ? null : el("p", { class: "asc-muted" }, "No instances yet: make one on the New instance tab."),
        el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table fleet-table" },
          el("thead", {}, el("tr", {},
            [["Instance"], ["Version"], ["Manager"], ["Game"], ["Players", "num"], ["Phase"], ["Game time", "num"], ["CPU", "num"], ["RAM / limit"], ["Disk", "num"], ["Last 24 h"]]
              .map(([h, c]) => el("th", { class: c }, h)))),
          el("tbody", {}, list.map(instanceRow), totalRows()))),
        el("div", { class: "fleet-legend asc-muted" },
          el("span", {}, el("span", { class: "cpu" }, "● "), "processor (percent of one core)"),
          el("span", {}, el("span", { class: "mem" }, "● "), "memory, against the limit"),
          el("span", {}, `Sampled every ${state.host?.sampleSeconds || 10} s; select an instance to manage it.`))),
      selected ? detailView(selected) : null);
  }

  function detailView(i) {
    const busy = state.busy;
    const archived = i.state === "archived";
    const running = i.state === "running";
    const managed = !i.adopted;
    const gameUp = i.game === "running" || i.game === "starting";
    const versions = (state.versions?.versions || []).map((v) => v.version).filter((v) => v !== i.version);
    if (!state.upgrade.version || !versions.includes(state.upgrade.version)) state.upgrade.version = versions[versions.length - 1] || "";
    if (!state.draft || state.draft.name !== i.name) state.draft = { name: i.name, title: i.title, public: i.public };
    const draft = state.draft;
    const play = i.routes ? `${window.location.origin}${i.routes.play}` : null;
    const facts = [
      ["Title", i.title || "(none)"],
      ["Players join", play ? el("code", {}, play) : "— (archived)"],
      ["Ports", i.port != null ? `game ${i.port}${managed ? ` · page ${i.port + 100}` : ""}` : "— (freed)"],
      ["Limits", `${bytes(i.memoryMax)} memory · ${i.cpuQuota} % of one core`],
      ["Made", `${i.created} UTC · changed ${i.updated} UTC`],
    ];
    if (i.adopted) facts.push(["Adopted", "Still run by its own service: stop that service, then Move in here."]);
    const groups = [];
    if (!archived) {
      groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Instance (its manager)"),
        el("p", { class: "asc-muted" }, managed ? "The manager hosts the instance's page and runs its game; stopping it stops both." : "Under its own service until it moves in."),
        el("div", { class: "asc-actions" },
          !running ? el("button", { class: "asc-button go", type: "button", disabled: busy, onclick: () => instanceAction(i, "start", null, (d) => `${i.name} started${d.ready ? "" : "; its game did not answer yet"}.`) }, "Start") : null,
          // An adopted instance stays "running" in the registry while its own service runs it, so
          // Start never showed: "Move in" is offered instead (the master refuses, saying why, while
          // that service still answers).
          running && !managed ? el("button", { class: "asc-button go", type: "button", disabled: busy, onclick: () => instanceAction(i, "start", `Move ${i.name} in? Stop its own service first (systemctl --user disable --now ascension.service); its manager then runs the game on the same folder and port.`, (d) => `${i.name} moved in${d.ready ? "" : "; its game did not answer yet"}.`) }, "Move in") : null,
          running && managed ? el("button", { class: "asc-button caution", type: "button", disabled: busy, onclick: () => instanceAction(i, "restart", `Restart ${i.name}'s manager and game? The match is saved first; players reconnect.`, (d) => `${i.name} restarted${d.ready ? "" : "; its game did not answer yet"}.`) }, "Restart") : null,
          running && managed ? el("button", { class: "asc-button danger", type: "button", disabled: busy, onclick: () => instanceAction(i, "stop", `Stop ${i.name}? Its game saves and stops with it; players are disconnected.`, `${i.name} stopped.`) }, "Stop") : null)));
      if (managed) {
        groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Game server"),
          el("p", { class: "asc-muted" }, running ? "The game alone; the instance's page stays up." : "Start the instance first."),
          el("div", { class: "asc-actions" },
            el("button", { class: "asc-button go", type: "button", disabled: busy || !running || gameUp, onclick: () => instanceAction(i, "game/start", null, `${i.name}: the game server is starting.`) }, "Start game"),
            el("button", { class: "asc-button danger", type: "button", disabled: busy || !running || !gameUp, onclick: () => instanceAction(i, "game/stop", `Stop ${i.name}'s game server? It saves first; its page stays up.`, `${i.name}: the game server stopped.`) }, "Stop game"))));
        groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Its page"),
          el("p", { class: "asc-muted" }, "Open admin signs you in with a link valid 60 s, once. The password is for use without the console."),
          el("div", { class: "asc-actions" },
            el("button", { class: "asc-button gold", type: "button", disabled: busy || !running, onclick: () => openAdmin(i) }, "Open admin"),
            el("button", { class: "asc-button caution", type: "button", disabled: busy, onclick: () => rotate(i, "password", "page password") }, "New password")),
          state.link && state.link.name === i.name ? el("p", {}, "The browser kept the window closed: ", el("a", { class: "fleet-link", href: state.link.href, target: "_blank", rel: "noopener noreferrer" }, "open the admin page"), " (valid 60 s, once).") : null));
      }
      groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Access token"),
        el("p", { class: "asc-muted" }, "Lets the fleet call the game's admin API. Rotating restarts nothing."),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button caution", type: "button", disabled: busy || !managed, onclick: () => rotate(i, "token", "access token") }, "Rotate token"))));
      groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Listing"),
        el("label", { class: "asc-field" }, el("span", { class: "asc-label" }, "Title players see"),
          el("input", { id: `title-${i.name}`, class: "asc-input", maxlength: 80, value: draft.title, oninput: (e) => { draft.title = e.target.value; } })),
        el("label", { class: "fleet-check" }, el("input", { id: `public-${i.name}`, type: "checkbox", checked: draft.public, onchange: (e) => { draft.public = e.target.checked; } }), "Public: listed in the launcher while it runs"),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button", type: "button", disabled: busy, onclick: () => instanceAction(i, "listing", null, `${i.name}'s listing saved.`, { title: draft.title.trim(), public: draft.public }) }, "Save listing"),
          el("button", { class: "asc-button", type: "button", disabled: busy, title: "The default instance answers the old /ws and /status links", onclick: () => instanceAction(i, "default", i.default ? `Remove the default flag from ${i.name}? The old /ws and /status links then answer 404.` : `Make ${i.name} the default instance? It answers the old /ws and /status links.`, i.default ? "No default instance now." : `${i.name} is the default instance.`, { default: !i.default }) }, i.default ? "Remove default" : "Make default"))));
      if (managed) {
        groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Version"),
          el("p", { class: "asc-muted" }, `On ${i.version}. A move is refused during a match unless forced; when the match does not load on the new version the old one is started again.`),
          versions.length ? el("div", { class: "asc-actions" },
            el("select", { id: `upgrade-${i.name}`, class: "asc-input narrow", "aria-label": "Version", onchange: (e) => { state.upgrade.version = e.target.value; } },
              versions.map((v) => el("option", { value: v, text: v, selected: v === state.upgrade.version }))),
            el("label", { class: "fleet-check" }, el("input", { id: `force-${i.name}`, type: "checkbox", checked: state.upgrade.force, onchange: (e) => { state.upgrade.force = e.target.checked; } }), "even during a match"),
            el("button", { class: "asc-button", type: "button", disabled: busy || !state.upgrade.version, onclick: () => instanceAction(i, "upgrade", `Move ${i.name} to ${state.upgrade.version}? Its game restarts.`, `${i.name} moved to ${state.upgrade.version}.`, { version: state.upgrade.version, force: state.upgrade.force }) }, "Change version"))
            : el("p", { class: "asc-muted" }, "No other version is built: build one on the Versions tab.")));
        groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Archive"),
          el("p", { class: "asc-muted" }, "Stops it, keeps its files under archive/, frees its port and drops its route."),
          el("div", { class: "asc-actions" },
            el("button", { class: "asc-button danger", type: "button", disabled: busy, onclick: () => instanceAction(i, "archive", `Archive ${i.name}? It stops; its files are kept until purged.`, `${i.name} archived.`) }, "Archive"))));
      }
    } else {
      groups.push(el("div", { class: "fleet-group" }, el("h3", {}, "Archived"),
        el("p", { class: "asc-muted" }, "Restore brings it back under the same name, on a free port. Purge deletes its files for good."),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button go", type: "button", disabled: busy, onclick: () => instanceAction(i, "restore", null, (d) => `${i.name} restored${d.ready ? "" : "; its game did not answer yet"}.`) }, "Restore"),
          el("button", { class: "asc-button danger", type: "button", disabled: busy, onclick: () => purge(i) }, "Purge…"))));
    }
    const log = state.log && state.log.name === i.name ? state.log : null;
    return el("section", { class: "asc-panel asc-wide", "aria-label": `Instance ${i.name}` },
      heading("flag", `${i.name}`),
      el("dl", { class: "fleet-dl" }, facts.map(([k, v]) => [el("dt", {}, k), el("dd", {}, v)])),
      el("div", { class: "fleet-detail" }, groups),
      el("h3", { class: "asc-heading asc-spaced" }, icon("research"), "Log"),
      el("div", { class: "asc-actions" },
        el("button", { class: "asc-button", type: "button", disabled: busy, onclick: () => showLog(i) }, log ? "Refresh the log" : "Show the log"),
        log ? el("button", { class: "asc-button", type: "button", onclick: () => { state.log = null; render(); } }, "Hide") : null),
      log ? el("div", { id: "log", class: "asc-log asc-spaced", tabindex: 0 }, log.lines.length ? log.lines.join("\n") : "(no lines)") : null);
  }

  function secretsBox() {
    const s = state.secrets;
    if (!s) return null;
    return el("div", { class: "fleet-secret", role: "alert" },
      el("strong", {}, s.title),
      s.items.map(([label, value]) => el("div", { class: "fleet-secret-row" },
        el("span", { class: "fleet-secret-label" }, label),
        el("div", { class: "asc-keys" }, value),
        el("button", { class: "asc-button", type: "button", onclick: () => copyText(value) }, "Copy"))),
      el("div", { class: "asc-actions" },
        el("span", { class: "asc-muted" }, "The fleet keeps only a digest: this page forgets them when you hide them or sign out."),
        el("button", { class: "asc-button gold", type: "button", onclick: () => { state.secrets = null; state.notice = ""; render(); } }, "I have kept them: hide")));
  }

  function field(label, control, help, extra = "") {
    return el("label", { class: `asc-field ${extra}` }, el("span", { class: "asc-label" }, label), control, help ? el("small", {}, help) : null);
  }

  let groupId = 0;
  function group(label, control, help, extra = "") {
    const id = `fleet-group-${++groupId}`;
    return el("div", { class: `asc-field ${extra}`, role: "group", "aria-labelledby": id },
      el("span", { class: "asc-label", id }, label), control, help ? el("small", {}, help) : null);
  }

  function segments(label, items, value, pick) {
    return el("div", { class: "asc-segments", role: "radiogroup", "aria-label": label },
      items.map(([v, text]) => el("button", {
        type: "button", role: "radio", "aria-checked": value === v ? "true" : "false",
        class: `asc-segment ${value === v ? "active" : ""}`, onclick: () => pick(v),
      }, text)));
  }

  function setOption(name, value) { state.create.options = { ...state.create.options, [name]: value }; render(); }

  function numberInput(id, name, min, max, placeholder) {
    const o = state.create.options;
    return el("input", {
      id, class: "asc-input", type: "number", inputmode: "numeric", min, max, placeholder, value: o[name] ?? "",
      oninput: (e) => { state.create.options[name] = e.target.value === "" ? "" : Number(e.target.value); },
    });
  }

  function keySelect(id, list, value, change, label, field = "key") {
    if (!list?.length) {
      return el("input", { id, class: "asc-input", "aria-label": label, value, spellcheck: "false", oninput: (e) => change(e.target.value) });
    }
    const options = list.map((x) => el("option", { value: x[field], title: x.descr || "", selected: String(x[field]) === String(value) }, x.name));
    if (!list.some((x) => String(x[field]) === String(value))) options.unshift(el("option", { value, selected: true }, String(value)));
    return el("select", { id, class: "asc-input", "aria-label": label, onchange: (e) => change(e.target.value) }, options);
  }

  function optionsForm() {
    const o = state.create.options;
    const c = state.choices?.choices;
    const computers = o.computers || [];
    const setComputer = (index, change) => setOption("computers", computers.map((x, j) => (j === index ? { ...x, ...change } : x)));
    return el("div", { class: "asc-options" },
      c ? el("p", { class: "asc-muted" }, `Lists from the rules of ${state.choices.from} (version ${state.choices.version}).`)
        : el("div", { class: "asc-warn" }, `${state.choicesError || "Reading the rules' lists…"} Keys can still be typed (map.solar, balanced, easiest).`),
      el("div", { class: "asc-fields" },
        field("Map style", keySelect("opt-style", c?.styles, o.style, (v) => setOption("style", v), "Map style")),
        field("Seed", numberInput("opt-seed", "seed", 0, 2000000000)),
        field("Human seats", numberInput("opt-humans", "humans", 1, 8)),
        field("Starting age", c?.ages?.length
          ? keySelect("opt-age", c.ages, o.age, (v) => setOption("age", Number(v)), "Starting age", "ordinal")
          : numberInput("opt-age", "age", 0, 14), c?.ages?.length ? null : "0 is the first age."),
        field("Game speed (%)", numberInput("opt-speed", "speed", 10, 1000)),
        field("Gathering rate (%)", numberInput("opt-gather", "gather_rate", 1, 1000)),
        field("Research speed (%)", numberInput("opt-research", "research_speed", 1, 1000)),
        field("Home planet size", numberInput("opt-home", "home_size", 64, 512, "the map's own"), "Blank keeps the map style's size."),
        group("Start placement", segments("Start placement", PLACEMENT, o.start_placement, (v) => setOption("start_placement", v))),
        group("City area", segments("City area", [["on", "On"], ["off", "Off"]], o.city_area, (v) => setOption("city_area", v))),
        field("When someone drops", el("select", { id: "opt-drop", class: "asc-input", onchange: (e) => setOption("on_disconnect", e.target.value) },
          DROP.map(([k, t]) => el("option", { value: k, selected: k === o.on_disconnect }, t)))),
        field("Wait for a dropped person (s)", numberInput("opt-wait", "wait_seconds", 10, 3600)),
        field("Autosave every (min)", numberInput("opt-autosave", "autosave_minutes", 0, 120), "0 turns autosaves off."),
        field("Countdown (s)", numberInput("opt-countdown", "countdown_seconds", 0, 60))),
      group("Computer players", el("div", { class: "fleet-computers" },
        computers.map((x, index) => el("div", { class: "fleet-computer" },
          el("span", {}, `Computer ${index + 1}`),
          keySelect(`opt-c${index}-p`, c?.profiles, x.profile, (v) => setComputer(index, { profile: v }), `Computer ${index + 1}: profile`),
          keySelect(`opt-c${index}-d`, c?.difficulties, x.difficulty, (v) => setComputer(index, { difficulty: v }), `Computer ${index + 1}: difficulty`))),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button", type: "button", disabled: computers.length >= 7, onclick: () => setOption("computers", [...computers, computers[computers.length - 1] || { profile: "balanced", difficulty: "easiest" }]) }, "Add a computer"),
          el("button", { class: "asc-button danger", type: "button", disabled: !computers.length, onclick: () => setOption("computers", computers.slice(0, -1)) }, "Remove one"))),
        "At most 8 players in all."),
      el("fieldset", { class: "asc-group" }, el("legend", {}, el("span", { class: "asc-heading" }, icon("curfew"), "Curfew (UTC)")), curfewEditor()),
      el("p", { class: "asc-summary" }, summary(optionsToSend())),
      el("div", { class: "asc-actions" },
        el("input", { id: "preset-name", class: "asc-input narrow", placeholder: "Preset name", maxlength: 60, value: state.create.presetName, oninput: (e) => { state.create.presetName = e.target.value; } }),
        el("button", { class: "asc-button", type: "button", disabled: state.busy, onclick: savePreset }, "Save as preset")));
  }

  function createView() {
    const c = state.create;
    const versions = (state.versions?.versions || []).map((v) => v.version);
    if (!c.version || !versions.includes(c.version)) c.version = versions[versions.length - 1] || "";
    if (c.match === "options" && state.choicesFor !== c.version) loadChoices();
    const preset = state.presets.find((p) => p.name === c.preset);
    const problem = createProblem();
    return el("section", { class: "asc-panel" }, heading("flag", "New instance"),
      el("p", { class: "asc-muted" }, "An instance is one game server with its own match, folder, port, version, page and limits. It is reached at /s/<name>/."),
      el("div", { class: "asc-fields" },
        field("Name", el("input", { id: "new-name", class: "asc-input", maxlength: 24, spellcheck: "false", autocomplete: "off", placeholder: "weekend", value: c.name, oninput: (e) => { c.name = e.target.value.trim().toLowerCase(); } }), "a–z, 0–9 and -, at most 24; never reused while archived."),
        field("Title players see", el("input", { id: "new-title", class: "asc-input", maxlength: 80, value: c.title, oninput: (e) => { c.title = e.target.value; } })),
        field("Version", versions.length
          ? el("select", { id: "new-version", class: "asc-input", onchange: (e) => { c.version = e.target.value; render(); } }, versions.map((v) => el("option", { value: v, selected: v === c.version }, v)))
          : el("p", { class: "asc-muted" }, "No version is built yet: build one on the Versions tab.")),
        field("Memory limit (MiB)", el("input", { id: "new-memory", class: "asc-input", type: "number", min: 64, step: 64, value: c.memoryMiB, oninput: (e) => { c.memoryMiB = e.target.value; } }), "2048 by default; admission checks the host's free memory."),
        field("Processor limit (% of one core)", el("input", { id: "new-cpu", class: "asc-input", type: "number", min: 1, max: 10000, value: c.cpu, oninput: (e) => { c.cpu = e.target.value; } })),
        group("Listing", el("label", { class: "fleet-check" }, el("input", { id: "new-public", type: "checkbox", checked: c.public, onchange: (e) => { c.public = e.target.checked; } }), "Public: listed in the launcher while it runs"))),
      el("h3", { class: "asc-heading asc-spaced" }, "The match"),
      segments("The match", [["page", "Leave to its page"], ["preset", "A preset"], ["options", "Options"]], c.match, (v) => {
        c.match = v;
        if (v === "options") { state.choicesFor = null; loadChoices(); }
        render();
      }),
      c.match === "page" ? el("p", { class: "asc-muted asc-spaced" }, "The game starts with its own defaults; set up the match on the instance's page (Open admin).") : null,
      c.match === "preset" ? el("div", { class: "asc-fields spaced" },
        field("Preset", state.presets.length
          ? el("select", { id: "new-preset", class: "asc-input", onchange: (e) => { c.preset = e.target.value; render(); } },
            el("option", { value: "", selected: !c.preset }, "Choose…"),
            state.presets.map((p) => el("option", { value: p.name, selected: p.name === c.preset }, p.name)))
          : el("p", { class: "asc-muted" }, "No presets yet: save one from Options."),
        preset ? summary(preset.options) : null, "span")) : null,
      c.match === "options" ? el("div", { class: "asc-spaced" }, optionsForm()) : null,
      el("div", { class: "asc-actions spread asc-spaced" },
        el("span", { class: problem ? "asc-muted" : "fleet-link" }, problem || "Ready."),
        el("button", { class: "asc-button gold", type: "button", disabled: state.busy || Boolean(problem), onclick: submitCreate }, state.busy ? "Working…" : "Create instance")));
  }

  function versionsView() {
    const v = state.versions;
    const build = v?.build || {};
    const list = v?.versions || [];
    return el("div", { class: "asc-grid" },
      el("section", { class: "asc-panel asc-wide" }, heading("research", "Built versions"),
        el("p", { class: "asc-muted" }, "Instances may run different versions side by side; a release moves none. A version no instance uses can be removed."),
        el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table fleet-table" },
          el("thead", {}, el("tr", {}, ["Version", "Used by", ""].map((h) => el("th", {}, h)))),
          el("tbody", {}, list.slice().reverse().map((x) => el("tr", {},
            el("td", {}, el("code", {}, x.version)),
            el("td", { class: "wrap" }, x.instances.length ? x.instances.join(", ") : el("span", { class: "asc-muted" }, "no instance")),
            el("td", {}, el("button", {
              class: "asc-button danger", type: "button", disabled: state.busy || x.instances.length > 0,
              title: x.instances.length ? "In use" : "Remove this version's binary",
              onclick: () => { if (window.confirm(`Remove version ${x.version}? Its binary is deleted.`)) action(`versions/${enc(x.version)}`, undefined, () => { state.notice = `Version ${x.version} removed.`; }, "DELETE"); },
            }, "Remove"))))))),
        list.length ? null : el("p", { class: "asc-muted" }, "None built yet.")),
      el("section", { class: "asc-panel asc-wide" }, heading(null, "Build a version"),
        el("p", { class: "asc-muted" }, "Fetches the tag, builds the game on this host (one build at a time, a few minutes) and adds its binary."),
        el("div", { class: "asc-actions" },
          el("input", { id: "build-tag", class: "asc-input narrow", placeholder: "0.168.0", spellcheck: "false", value: state.buildTag, oninput: (e) => { state.buildTag = e.target.value.trim(); } }),
          el("button", { class: "asc-button gold", type: "button", disabled: state.busy || Boolean(build.running), onclick: () => {
            if (!/^\d+\.\d+\.\d+$/.test(state.buildTag)) { state.error = "A tag looks like 0.168.0."; render(); return; }
            action("versions/build", { tag: state.buildTag }, () => { state.notice = `Building ${state.buildTag}…`; });
          } }, "Build")),
        build.running ? el("div", { class: "asc-warn asc-spaced", role: "status" }, `Building ${build.running}…`) : null,
        !build.running && build.last ? el("div", { class: `${build.last.outcome === "built" ? "asc-notice" : "asc-error"} asc-spaced` }, `Last build: ${build.last.tag}: ${build.last.outcome}`) : null,
        (build.log || []).length ? el("div", { id: "build-log", class: "asc-log fleet-build-log asc-spaced", tabindex: 0 }, build.log.join("\n")) : null));
  }

  function presetsView() {
    return el("section", { class: "asc-panel" }, heading("pic_scroll", "Presets"),
      el("p", { class: "asc-muted" }, "Shared match presets: the console's New instance form and every instance's page offer them."),
      el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table fleet-table" },
        el("thead", {}, el("tr", {}, ["Name", "Match", "Saved (UTC)", ""].map((h) => el("th", {}, h)))),
        el("tbody", {}, state.presets.map((p) => el("tr", {},
          el("td", {}, el("strong", {}, p.name)),
          el("td", { class: "wrap" }, summary(p.options)),
          el("td", {}, p.saved || "—"),
          el("td", {}, el("div", { class: "asc-actions nowrap" },
            el("button", { class: "asc-button", type: "button", onclick: () => { state.create.match = "preset"; state.create.preset = p.name; state.tab = "create"; render(); } }, "Use"),
            el("button", { class: "asc-button", type: "button", onclick: () => {
              state.create.match = "options"; state.create.options = { ...defaultOptions(), ...copy(p.options) }; state.create.presetName = p.name;
              state.choicesFor = null; state.tab = "create"; loadRoster(p.options?.curfew || ""); loadChoices(); render();
            } }, "Edit"),
            el("button", { class: "asc-button danger", type: "button", disabled: state.busy, onclick: () => {
              if (window.confirm(`Delete the preset "${p.name}"? Instances already made from it keep their options.`)) action("presets", { name: p.name, delete: true }, (d) => { state.presets = d.presets || []; state.notice = `Preset "${p.name}" deleted.`; });
            } }, "Delete")))))))),
      state.presets.length ? null : el("p", { class: "asc-muted" }, "No presets yet: save one from New instance → Options."));
  }

  function auditView() {
    return el("section", { class: "asc-panel" }, heading("pic_shield", "Audit"),
      el("p", { class: "asc-muted" }, "The last 500 console actions, newest first, with who did them."),
      el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table fleet-table" },
        el("thead", {}, el("tr", {}, ["At (UTC)", "Who", "Action", "Target", "Outcome"].map((h) => el("th", {}, h)))),
        el("tbody", {}, state.audit.map((a) => el("tr", {},
          el("td", {}, a.at), el("td", {}, a.who), el("td", {}, a.action), el("td", {}, a.target || "—"),
          el("td", { class: `wrap fleet-outcome ${a.outcome === "ok" ? "" : "bad"}` }, a.outcome)))))),
      state.audit.length ? null : el("p", { class: "asc-muted" }, "Nothing yet."));
  }

  function mainView() {
    const count = state.instances.filter((i) => i.state !== "archived").length;
    return [
      el("header", { class: "asc-header" },
        el("img", { class: "asc-emblem", src: "art/chrome/emblem.svg", alt: "", "aria-hidden": "true" }),
        el("div", { class: "asc-title" },
          el("div", { class: "asc-kicker" }, "Fleet console"),
          el("h1", {}, "Ascension Fleet"),
          el("p", {}, `${count} ${count === 1 ? "instance" : "instances"} on ${window.location.host} · signed in as `, el("span", { class: "fleet-who" }, state.who || "—"))),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button", type: "button", disabled: state.busy, onclick: () => { state.error = ""; refresh(); } }, state.busy ? "Working…" : "Refresh"),
          state.auth === "token" ? el("button", { class: "asc-button", type: "button", onclick: () => api("logout", {}).catch(() => {}).finally(() => { signedOut(null); render(); }) }, "Sign out") : null)),
      secretsBox(),
      state.error ? el("div", { class: "asc-error", role: "alert" }, state.error) : null,
      state.notice ? el("div", { class: "asc-notice", role: "status" }, state.notice) : null,
      el("nav", { class: "asc-tabs", "aria-label": "Sections" }, TABS.map(([key, label, iconName]) => el("button", {
        type: "button", "aria-current": state.tab === key ? "page" : undefined, class: `asc-tab ${state.tab === key ? "active" : ""}`,
        onclick: () => { state.tab = key; state.error = ""; render(); refresh(); },
      }, icon(iconName), label))),
      state.tab === "instances" ? instancesView() : null,
      state.tab === "create" ? createView() : null,
      state.tab === "versions" ? versionsView() : null,
      state.tab === "presets" ? presetsView() : null,
      state.tab === "audit" ? auditView() : null,
    ];
  }

  // Rebuilds the page, keeping the focus, the caret and the logs' scroll where they were.
  function render() {
    const active = document.activeElement;
    const focusId = active && active.id ? active.id : null;
    let caret = null;
    try { caret = focusId ? [active.selectionStart, active.selectionEnd] : null; } catch (_) { caret = null; }
    const atEnd = {};
    for (const id of ["log", "build-log"]) {
      const box = document.getElementById(id);
      atEnd[id] = !box || box.scrollTop + box.clientHeight >= box.scrollHeight - 4;
    }
    groupId = 0;
    app.replaceChildren();
    if (state.signedIn === null) return;
    append(app, [state.signedIn ? mainView() : login()]);
    if (focusId) {
      const again = document.getElementById(focusId);
      if (again) {
        again.focus({ preventScroll: true });
        try { if (caret && caret[0] != null) again.setSelectionRange(caret[0], caret[1]); } catch (_) { /* not a text field */ }
      }
    }
    for (const id of ["log", "build-log"]) {
      const box = document.getElementById(id);
      if (box && atEnd[id]) box.scrollTop = box.scrollHeight;
    }
  }

  async function start() {
    try {
      const response = await fetch("api/v1/session", { credentials: "same-origin", headers: { Accept: "application/json" } });
      const data = await response.json().catch(() => ({}));
      if (data.auth) state.auth = data.auth;
      if (response.ok) {
        state.signedIn = true;
        state.who = data.who || "";
        state.loginError = "";
        render();
        await refresh();
      } else {
        signedOut(data);
        if (state.auth === "archisource" && state.signedIn === false && start.tried) state.loginError = "No ArchiSource session with the ascension.fleet permission in this browser yet.";
        start.tried = true;
        render();
      }
    } catch (failure) {
      state.signedIn = false;
      state.loginError = `The fleet does not answer: ${failure.message}`;
      render();
    }
  }

  start();
  window.setInterval(poll, 10000);
})();

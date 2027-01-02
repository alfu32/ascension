// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The admin page of `rom serve` (task 187): plain script, no framework, nothing fetched from
// elsewhere. Every text from the server goes into the page as text, never as markup.
"use strict";

(() => {
  const app = document.getElementById("app");
  // Under a fleet manager (task 190) the game server is the manager's child: its bar above
  // starts, stops and restarts it.
  const managed = app.dataset.managed === "fleet";

  const DROP = {
    "pause-then-computer": ["Pause, then computer", "The match pauses for them, then a computer plays their side."],
    idle: ["Units stand idle", "The match goes on; their units stand idle until they return."],
    computer: ["Computer at once", "A computer plays their side at once."],
  };
  const PLACEMENT = { separate: "Own home worlds", together: "Together on one planet" };
  // How people without a key come in (task 263).
  const ADMISSION = {
    "": ["Match default", "Open for an open world, keys otherwise."],
    key: ["Keys", "Only people with a key you hand out (or a seat token) come in."],
    open: ["Open", "Anyone may take a free slot from the launcher's server list; the seat token on their computer brings them back."],
    password: ["Password", "Like open, with the password you set on the Keys tab."],
  };
  const TABS = [
    ["overview", "Overview", "cities"],
    ["setup", "New match", "flag"],
    ["match", "Match & seats", "population"],
    ["keys", "Keys", "pic_person"],
    ["saves", "Saves", "pic_scroll"],
    ["log", "Log", "research"],
  ];

  const state = {
    signedIn: null,
    loginError: "",
    tab: "overview",
    server: null,
    history: [],
    options: null,
    form: null,
    selected: null,
    keys: null,
    newKeys: [],
    keyCount: 1,
    bans: null,
    suspensions: null,
    joinPassword: "",
    saves: null,
    log: [],
    busy: false,
    error: "",
    notice: "",
  };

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
  const nameOf = (list, key, field = "key") => (list || []).find((x) => x[field] === key)?.name;
  const icon = (name) => el("img", { src: `art/icons/${name}.svg`, alt: "", "aria-hidden": "true" });
  function heading(iconName, text, level = "h2") {
    return el(level, { class: "asc-heading" }, iconName ? icon(iconName) : null, text);
  }

  function gameTime(tick) {
    if (tick == null) return "—";
    const s = Math.floor(tick / 20), h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), r = s % 60;
    return `${h ? `${h}:` : ""}${String(m).padStart(h ? 2 : 1, "0")}:${String(r).padStart(2, "0")}`;
  }

  function bytes(value) {
    if (!value) return "—";
    const units = ["B", "KiB", "MiB", "GiB"];
    let number = Number(value), index = 0;
    while (number >= 1024 && index < units.length - 1) { number /= 1024; index += 1; }
    return `${number.toFixed(index ? 1 : 0)} ${units[index]}`;
  }

  class Unauthorized extends Error {}

  async function api(path, body) {
    const options = { credentials: "same-origin", headers: { Accept: "application/json" } };
    if (body !== undefined) {
      options.method = "POST";
      options.headers["Content-Type"] = "application/json";
      options.body = JSON.stringify(body);
    }
    const response = await fetch(`api/${path}`, options);
    const data = await response.json().catch(() => ({}));
    if (response.status === 401 && path !== "login") {
      state.signedIn = false;
      throw new Unauthorized(data.error || "sign in first");
    }
    if (!response.ok) throw new Error(data.error || `${response.status} ${response.statusText}`);
    return data;
  }

  function failed(failure) {
    if (failure instanceof Unauthorized) { render(); return; }
    state.error = failure.message;
    render();
  }

  // ---- length of a game (tasks 159, 166, 183)

  // How long a match lasts at a pace, from the measured runs (docs/database.md, task 183: one
  // moderate computer alone from the first age to the last). Income sets most of it: hours by
  // gathering rate, on a log scale between the measured points; research adds about 0.2 h for
  // every 100 % of research time. A later starting age shortens it in proportion to the ages
  // left. Real time divides by the game speed.
  function gameHours(o) {
    const pts = [[100, 1.8], [50, 3.3], [25, 7.0], [10, 13.4], [2, 67.8], [1, 133]];
    const g = Math.min(100, Math.max(1, Number(o.gather_rate) || 100));
    let base = pts[pts.length - 1][1];
    for (let i = 0; i + 1 < pts.length; i++) {
      const [g0, h0] = pts[i], [g1, h1] = pts[i + 1];
      if (g <= g0 && g >= g1) {
        const f = Math.log(g0 / g) / Math.log(g0 / g1);
        base = h0 * Math.pow(h1 / h0, f);
        break;
      }
    }
    const research = 0.2 * (100 / (Number(o.research_speed) || 100));
    const ages = state.options?.choices?.ages?.length || 15;
    const left = Math.max(1, ages - 1 - (Number(o.age) || 0)) / Math.max(1, ages - 1);
    return (base + research) * left * (100 / (Number(o.speed) || 100));
  }

  function lengthText(o) {
    const h = gameHours(o);
    const span = h < 1.5 ? `about ${Math.max(1, Math.round(h * 60 / 10) * 10)} minutes`
      : h < 48 ? `about ${h < 10 ? Math.round(h * 2) / 2 : Math.round(h)} hours`
        : `about ${Math.round(h / 24 * 2) / 2} days`;
    const lean = Number(o.research_speed) > 2 * Number(o.gather_rate) ? " Research runs ahead of income: research will often wait for resources."
      : Number(o.research_speed) * 2 < Number(o.gather_rate) ? " Research is much slower than income: resources will pile up while research runs." : "";
    return [span, `${span} of real time for a computer player to reach the last age at this pace and speed.${lean}`];
  }

  // One line that says what a set of options plays; options at their defaults are left out.
  function summary(o) {
    if (!o || !state.options) return "";
    const c = state.options.choices;
    const comps = (o.computers || []).length;
    const parts = [
      nameOf(c.styles, o.style) || o.style,
      `seed ${o.seed}`,
      `${o.humans} ${o.humans === 1 ? "person" : "people"} + ${comps} ${comps === 1 ? "computer" : "computers"}`,
      nameOf(c.ages, o.age, "ordinal") || `age ${o.age}`,
      `${o.speed} %`,
      PLACEMENT[o.start_placement] || o.start_placement,
    ];
    if (o.home_size != null && o.home_size !== "") parts.push(`home planet ${o.home_size}`);
    if (o.city_area === "off") parts.push("city area off");
    if (o.curfew) parts.push(`curfew ${o.curfew} UTC`);
    if (o.gather_rate != null && o.gather_rate !== 100) parts.push(`gathering ${o.gather_rate} %`);
    if (o.research_speed != null && o.research_speed !== 100) parts.push(`research speed ${o.research_speed} %`);
    const chosen = (o.factions || []).map((f, i) => (f ? `seat ${i + 1} ${nameOf(c.factions, f) || f}` : null)).filter(Boolean);
    if (chosen.length) parts.push(`factions: ${chosen.join(", ")}`);
    const teams = (o.teams || []).map((t, i) => (t ? `seat ${i + 1} team ${t}` : null)).filter(Boolean);
    if (teams.length) parts.push(`teams: ${teams.join(", ")}`);
    if (o.team_switching === "forbidden") parts.push("no team switching");
    if (o.open_world) parts.push("open world: free slots hold nothing until someone takes one; it never ends");
    else if (o.drop_in) parts.push(`drop-in, seats freed after ${o.seat_free_after} game min away`);
    const admission = o.admission || (o.open_world ? "open" : "key");
    if (admission !== "key") parts.push(admission === "open" ? "open to anyone, listed" : "joining with a password");
    const t = o.takeover;
    if (t && (t.profile !== "balanced" || t.difficulty !== "moderate")) {
      parts.push(`takeover: ${nameOf(c.profiles, t.profile) || t.profile} ${(nameOf(c.difficulties, t.difficulty) || t.difficulty).toLowerCase()}`);
    }
    return parts.join(" · ");
  }

  // ---- loading

  async function refresh() {
    state.busy = true; state.error = ""; render();
    const calls = [["Server", "status"], ["Keys", "keys"], ["Saves", "saves"], ["Log", "log"], ["Metrics", "metrics"], ["Bans", "bans"], ["Suspensions", "suspensions"]];
    const results = await Promise.allSettled(calls.map(([, path]) => api(path)));
    const failures = [];
    results.forEach((result, index) => {
      if (result.status !== "fulfilled") {
        if (!(result.reason instanceof Unauthorized)) failures.push(`${calls[index][0]}: ${result.reason.message}`);
        return;
      }
      const value = result.value;
      if (index === 0) state.server = value;
      if (index === 1) state.keys = value;
      if (index === 2) state.saves = value;
      if (index === 3) state.log = value.lines || [];
      if (index === 4) state.history = value.points || [];
      if (index === 5) state.bans = value.bans || [];
      if (index === 6) state.suspensions = value.suspensions || [];
    });
    if (failures.length) state.error = failures.join(" · ");
    state.busy = false;
    render();
  }

  async function loadOptions() {
    try {
      const data = await api("match/options");
      state.options = data;
      showOptions(copy(data.running?.options || data.current));
      state.selected = data.running?.name && data.presets?.some((p) => p.name === data.running.name) ? data.running.name : null;
      render();
    } catch (failure) { failed(failure); }
  }

  async function poll() {
    if (!state.signedIn) return;
    try {
      const [server, metrics] = await Promise.all([api("status"), api("metrics")]);
      state.server = server;
      state.history = metrics.points || [];
      if (state.tab === "log") state.log = (await api("log")).lines || [];
      if (state.tab === "keys") state.keys = await api("keys");
      if (state.tab === "keys" || state.tab === "match") state.bans = (await api("bans")).bans || [];
      if (state.tab === "match") state.suspensions = (await api("suspensions")).suspensions || [];
      render();
    } catch (failure) {
      if (failure instanceof Unauthorized) render();
    }
  }

  // ---- the curfew editor (the launcher's model, task 186; shared with the fleet console in
  // curfew.js, its strip an editor too, task 194)

  const curfew = AscCurfew.editor({
    el,
    svg,
    check: (body) => api("curfew", body),
    render: () => render(),
    failed: (failure) => failed(failure),
    roster: (text) => { if (state.form) state.form.curfew = text; },
  });

  // Puts a set of options into the form and its roster into rows.
  function showOptions(options) {
    state.form = options;
    curfew.load(options.curfew || "");
  }

  // ---- actions

  async function action(path, body, done) {
    state.busy = true; state.error = ""; state.notice = ""; render();
    try {
      const data = await api(path, body);
      if (done) done(data);
      await refresh();
    } catch (failure) { state.busy = false; failed(failure); }
  }

  function presetOptions(name) { return state.options?.presets?.find((p) => p.name === name)?.options; }
  function matchName() { return state.selected && same(state.form, presetOptions(state.selected)) ? state.selected : "Custom"; }

  async function savePreset(name) {
    state.busy = true; state.error = ""; state.notice = ""; render();
    try {
      const data = await api("presets", { name, options: state.form });
      state.options.presets = data.presets;
      state.selected = name;
      state.notice = `Preset "${name}" saved.`;
    } catch (failure) { if (failure instanceof Unauthorized) return render(); state.error = failure.message; }
    state.busy = false; render();
  }

  async function deletePreset(name) {
    if (!window.confirm(`Delete the preset "${name}"? Matches already set up from it are not affected.`)) return;
    state.busy = true; state.error = ""; state.notice = ""; render();
    try {
      const data = await api("presets/delete", { name });
      state.options.presets = data.presets;
      state.selected = null;
    } catch (failure) { if (failure instanceof Unauthorized) return render(); state.error = failure.message; }
    state.busy = false; render();
  }

  async function startNewMatch() {
    const name = matchName();
    const running = state.options?.running?.name || "the current match";
    if (!window.confirm(`Start a new match "${name}"?\n${summary(state.form)}\n\n"${running}" is saved and kept on the server; players are disconnected; the new match needs new join keys.`)) return;
    state.busy = true; state.error = ""; state.notice = ""; render();
    try {
      const data = await api("match/new", { confirm: true, name, options: state.form });
      state.notice = `New match "${name}" set up${data.kept ? `; the previous one is kept on the server as ${data.kept}` : ""}. Create join keys on the Keys tab.`;
      state.newKeys = [];
      await loadOptions();
      await refresh();
    } catch (failure) { state.busy = false; failed(failure); }
  }

  // Task 188: the editor's roster put in force in the running match, nothing else.
  async function applyCurfew() {
    const roster = state.form.curfew || "";
    const shown = roster ? `${roster} UTC` : "no curfew";
    if (!window.confirm(`Put this curfew in force in the running match now?\n${shown}\n\nThe other options take effect only with Start new match.`)) return;
    await action("curfew", { roster }, (data) => {
      state.notice = `The running match's curfew is now ${data.roster ? `${data.roster} UTC` : "none"}${data.curfewOn ? ": in force now" : ""}.`;
    });
  }

  async function addKeys() {
    state.busy = true; state.error = ""; render();
    try {
      const data = await api("keys", { count: Number(state.keyCount) });
      state.newKeys = data.keys || [];
      state.keys = data.counts || null;
    } catch (failure) { if (failure instanceof Unauthorized) return render(); state.error = failure.message; }
    state.busy = false; render();
  }

  async function withdrawUnused() {
    if (!window.confirm(`Withdraw all ${state.keys?.unused ?? ""} unused keys? They stop working at once.`)) return;
    await action("keys/withdraw-unused", { confirm: true }, (data) => {
      state.newKeys = [];
      state.notice = `${data.withdrawn} unused key(s) withdrawn.`;
    });
  }

  // Task 263: kick (the seat stays theirs) and ban (token and address refused, the seat freed).
  function kick(seat) {
    if (!window.confirm(`End ${seat.name}'s session? The seat stays theirs and is played as away; they may come back with their seat token.`)) return;
    action("match/kick", { seat: seat.seat }, (data) => { state.notice = data.text; });
  }

  function ban(seat) {
    const hours = window.prompt(`Ban ${seat.name}: their seat token and network address are refused and the seat is freed.\nHow many hours? Leave blank or 0 to ban for good.`, "");
    if (hours === null) return;
    const count = hours.trim() === "" ? 0 : Number(hours);
    if (!Number.isInteger(count) || count < 0 || count > 8784) { state.error = "Hours: a whole number from 0 (for good) to 8784."; render(); return; }
    const reason = window.prompt("A reason they are told (may be blank):", "");
    if (reason === null) return;
    action("match/ban", { seat: seat.seat, hours: count, reason }, (data) => { state.notice = data.text; });
  }

  function unban(ban) {
    if (!window.confirm(`Lift the ban on ${ban.name || "this player"}?`)) return;
    action("bans/remove", { id: ban.id }, () => { state.notice = `The ban on ${ban.name || "this player"} is lifted.`; });
  }

  // Task 264: suspend (the domain frozen and protected, the person may watch) and lift.
  function suspend(seat) {
    const hours = window.prompt(`Suspend ${seat.name}: their domain is frozen and cannot harm or be harmed; they keep the seat and may watch.\nHow many hours? Leave blank or 0 to suspend until lifted.`, "24");
    if (hours === null) return;
    const count = hours.trim() === "" ? 0 : Number(hours);
    if (!Number.isInteger(count) || count < 0 || count > 8784) { state.error = "Hours: a whole number from 0 (until lifted) to 8784."; render(); return; }
    const reason = window.prompt("A reason they are told (may be blank; the others see only the name):", "");
    if (reason === null) return;
    action("match/suspend", { seat: seat.seat, hours: count, reason }, (data) => { state.notice = data.text; });
  }

  function unsuspend(suspension) {
    if (!window.confirm(`Lift the suspension of ${suspension.name || "this player"}? Their domain goes on at the next tick.`)) return;
    action("suspensions/remove", { id: suspension.id }, (data) => { state.notice = data.text; });
  }

  async function setJoinPassword() {
    const password = state.joinPassword;
    state.busy = true; state.error = ""; state.notice = ""; render();
    try {
      await api("admission/password", { password });
      state.joinPassword = "";
      state.notice = "The join password is set. It takes effect at once; the server keeps only a salted hash.";
    } catch (failure) { if (failure instanceof Unauthorized) return render(); state.error = failure.message; }
    state.busy = false; render();
  }

  async function downloadReport() {
    try {
      const report = await api("match/report");
      const blob = new Blob([JSON.stringify(report, null, 2)], { type: "application/json" });
      const link = el("a", { href: URL.createObjectURL(blob), download: `${(state.server?.match?.name || "match").replace(/[^A-Za-z0-9_-]+/g, "-")}-report.json` });
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(link.href), 1000);
    } catch (failure) { if (failure instanceof Unauthorized) return render(); state.notice = `Report: ${failure.message}`; render(); }
  }

  // ---- the views

  function login() {
    let input;
    const submit = async (event) => {
      event.preventDefault();
      state.loginError = "";
      try {
        await api("login", { password: input.value });
        input.value = "";
        state.signedIn = true;
        render();
        await Promise.all([refresh(), loadOptions()]);
      } catch (failure) {
        state.loginError = failure.message;
        render();
      }
    };
    input = el("input", { id: "password", class: "asc-input", type: "password", name: "password", autocomplete: "current-password", required: true, autofocus: true });
    return el("main", { class: "asc-login" },
      el("section", { class: "asc-panel" },
        el("img", { class: "asc-emblem", src: "art/chrome/emblem.svg", alt: "" }),
        el("h1", {}, "Ascension Server"),
        el("p", { class: "asc-muted" }, "Sign in to manage this game server."),
        state.loginError ? el("div", { class: "asc-error", role: "alert" }, state.loginError) : null,
        el("form", { onsubmit: submit },
          el("label", { class: "asc-field", for: "password" }, el("span", { class: "asc-label" }, "Password"), input),
          el("button", { class: "asc-button gold", type: "submit" }, "Sign in"))));
  }

  function field(label, control, help, extra = "") {
    return el("label", { class: `asc-field ${extra}` }, el("span", { class: "asc-label" }, label), control, help ? el("small", {}, help) : null);
  }

  let groupId = 0;
  function group(label, control, help, extra = "") {
    const id = `asc-group-${++groupId}`;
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

  function setField(name, value) { state.form = { ...state.form, [name]: value }; render(); }

  function number(id, name, min, max, extra = "") {
    return el("input", {
      id, class: `asc-input ${extra}`, type: "number", inputmode: "numeric", min, max, value: state.form[name] ?? "",
      oninput: (e) => setField(name, e.target.value === "" ? "" : Number(e.target.value)),
    });
  }

  function specSelects(spec, change, who, id) {
    const c = state.options.choices;
    return [
      el("select", { id: `${id}-p`, class: "asc-input", "aria-label": `${who}: profile`, onchange: (e) => change({ ...spec, profile: e.target.value }) },
        c.profiles.map((p) => el("option", { value: p.key, title: p.descr, selected: p.key === spec.profile }, p.name))),
      el("select", { id: `${id}-d`, class: "asc-input", "aria-label": `${who}: difficulty`, onchange: (e) => change({ ...spec, difficulty: e.target.value }) },
        c.difficulties.map((d) => el("option", { value: d.key, selected: d.key === spec.difficulty }, d.name))),
    ];
  }

  function setupView() {
    const form = state.form, data = state.options;
    if (!form || !data) return el("section", { class: "asc-panel asc-wide" }, el("p", { class: "asc-muted" }, "Loading the start options…"));
    const c = data.choices;
    const computers = form.computers || [];
    const seats = form.humans + computers.length;
    const factions = form.factions || [];
    const teams = form.teams || [];
    const runningOptions = data.running?.options || data.current;
    const changed = !same(form, runningOptions);
    const presetList = data.presets || [];
    const presetChanged = state.selected && !same(form, presetOptions(state.selected));
    const style = c.styles.find((s) => s.key === form.style);
    const takeover = form.takeover || { profile: "balanced", difficulty: "moderate" };
    const wrongCurfew = curfew.wrong();
    const pendingCurfew = curfew.pending();

    const setFactions = (list) => { const l = [...list]; while (l.length && !l[l.length - 1]) l.pop(); state.form.factions = l; };
    const setSeatFaction = (seat, key) => { const l = [...factions]; while (l.length <= seat) l.push(""); l[seat] = key; setFactions(l); render(); };
    // Teams (task 195): 0 for none, by seat, without trailing nones.
    const setTeams = (list) => { const l = [...list]; while (l.length && !l[l.length - 1]) l.pop(); state.form.teams = l; };
    const setSeatTeam = (seat, team) => { const l = [...teams]; while (l.length <= seat) l.push(0); l[seat] = team; setTeams(l); render(); };
    const setHumans = (n) => {
      const l = [...factions]; while (l.length < seats) l.push("");
      const t = [...teams]; while (t.length < seats) t.push(0);
      if (n > form.humans) { l.splice(form.humans, 0, ""); t.splice(form.humans, 0, 0); } else { l.splice(n, form.humans - n); t.splice(n, form.humans - n); }
      state.form = { ...form, humans: n }; setFactions(l); setTeams(t); render();
    };
    const addComputer = () => setField("computers", [...computers, { profile: c.profiles.find((p) => p.key === "balanced")?.key || c.profiles[0]?.key, difficulty: c.difficulties.find((d) => d.key === "easiest")?.key || c.difficulties[0]?.key }]);
    const removeComputer = (i) => {
      const l = [...factions]; l.splice(form.humans + i, 1);
      const t = [...teams]; t.splice(form.humans + i, 1);
      state.form = { ...form, computers: computers.filter((_, j) => j !== i) }; setFactions(l); setTeams(t); render();
    };
    const setComputer = (i, spec) => setField("computers", computers.map((x, j) => (j === i ? spec : x)));
    const races = [];
    for (const f of c.factions || []) {
      let race = races.find((r) => r.key === f.race);
      if (!race) { race = { key: f.race, name: f.race_name || "Other", factions: [] }; races.push(race); }
      race.factions.push(f);
    }
    const factionSelect = (seat, who) => {
      const fallback = nameOf(c.factions, c.default_factions?.[seat]);
      return el("select", { id: `faction-${seat}`, class: "asc-input asc-seat-faction", "aria-label": `${who}: faction`, onchange: (e) => setSeatFaction(seat, e.target.value) },
        el("option", { value: "", selected: !factions[seat] }, fallback ? `Default · ${fallback}` : "Default"),
        races.map((r) => el("optgroup", { label: r.name }, r.factions.map((f) => el("option", { value: f.key, selected: factions[seat] === f.key }, f.name)))));
    };
    const teamSelect = (seat, who) => el("select", { id: `team-${seat}`, class: "asc-input asc-seat-team", "aria-label": `${who}: team`, onchange: (e) => setSeatTeam(seat, Number(e.target.value)) },
      el("option", { value: 0, selected: !teams[seat] }, "No team"),
      Array.from({ length: c.teams || 4 }, (_, k) => el("option", { value: k + 1, selected: teams[seat] === k + 1 }, `Team ${k + 1}`)));
    const [lengthShort, lengthLong] = lengthText(form);
    const blocked = state.busy || wrongCurfew || pendingCurfew;

    const presetsAside = el("aside", { class: "asc-presets", "aria-label": "Presets" },
      el("div", { class: "asc-actions spread" }, el("h3", {}, "Presets"),
        el("button", { class: "asc-button", type: "button", disabled: blocked, onclick: () => { const name = window.prompt("Name of the new preset (saves the options shown):", ""); if (name) savePreset(name.trim()); } }, "New")),
      presetList.length ? presetList.map((p) => el("button", {
        type: "button", "aria-pressed": state.selected === p.name ? "true" : "false", class: `asc-preset ${state.selected === p.name ? "active" : ""}`,
        onclick: () => { state.selected = p.name; showOptions(copy(p.options)); render(); },
      }, el("span", { class: "asc-preset-name" }, `${p.name}${data.running?.name === p.name ? " · running" : ""}`), el("small", {}, summary(p.options))))
        : el("p", { class: "asc-muted" }, "No presets yet. Set the options and press New."),
      state.selected ? el("div", { class: "asc-actions" },
        el("button", { class: "asc-button", type: "button", disabled: blocked || !presetChanged, title: "Overwrite the selected preset with the options shown", onclick: () => savePreset(state.selected) }, `Save to "${state.selected}"`),
        el("button", { class: "asc-button danger", type: "button", disabled: state.busy, onclick: () => deletePreset(state.selected) }, "Delete")) : null,
      presetChanged ? el("small", { class: "asc-muted" }, `Options changed since "${state.selected}" was loaded.`) : null,
      el("button", { class: "asc-button", type: "button", disabled: state.busy || !changed, onclick: () => { showOptions(copy(runningOptions)); state.selected = null; render(); } }, "Show the running match"),
      el("h3", { class: "later" }, "Earlier matches"),
      data.archived?.length ? el("ul", { class: "asc-list" }, data.archived.slice(0, 8).map((a) => el("li", {}, a.name)), data.archived.length > 8 ? el("li", {}, `and ${data.archived.length - 8} more`) : null)
        : el("p", { class: "asc-muted" }, "None kept yet."),
      el("small", { class: "asc-muted" }, "Kept on the server when a new match starts."));

    const seatRows = Array.from({ length: seats }, (_, seat) => {
      const human = seat < form.humans;
      const who = `Seat ${seat + 1}`;
      const i = seat - form.humans;
      return el("div", { class: "asc-seat" },
        el("span", { class: "asc-seat-name" }, who, el("small", {}, human ? "person" : "computer")),
        human ? el("span", { class: "asc-span2" }, "Joins with a key; may pick another nation and team in the lobby.") : specSelects(computers[i], (spec) => setComputer(i, spec), who, `computer-${i}`),
        factionSelect(seat, who),
        teamSelect(seat, who),
        human ? el("span", {}) : el("button", { class: "asc-button", type: "button", "aria-label": `Remove the computer in seat ${seat + 1}`, onclick: () => removeComputer(i) }, "Remove"));
    });

    const options = el("div", { class: "asc-options" },
      el("fieldset", { class: "asc-group" }, el("legend", {}, heading("flag", "The map", "h3")),
        el("div", { class: "asc-maps", role: "radiogroup", "aria-label": "Map" }, c.styles.map((s) => el("button", {
          type: "button", role: "radio", "aria-checked": form.style === s.key ? "true" : "false", title: s.descr || s.name,
          class: `asc-map ${form.style === s.key ? "active" : ""}`, onclick: () => setField("style", s.key),
        }, el("img", { src: `art/maps/${s.key}.jpg`, alt: "", loading: "lazy", onerror: (e) => e.currentTarget.classList.add("missing") }), el("span", {}, s.name)))),
        el("div", { class: "asc-fields spaced" },
          group("Placement", segments("Placement", c.placements.map((p) => [p, PLACEMENT[p] || p]), form.start_placement, (v) => setField("start_placement", v)), style?.shared_home ? "This map puts every player on one home planet." : "Races start on their own worlds, or together."),
          field("Seed", el("div", { class: "asc-actions nowrap" }, number("seed", "seed", 0, 2000000000),
            el("button", { class: "asc-button", type: "button", onclick: () => setField("seed", Math.floor(Math.random() * 1000000000)) }, "Random")), "The same seed gives the same map."),
          field("Home planet size", el("input", {
            id: "home-size", class: "asc-input", type: "number", inputmode: "numeric", min: c.home_size.min, max: c.home_size.max,
            placeholder: `${style?.home_size ?? ""} (the map's own)`, value: form.home_size ?? "",
            oninput: (e) => setField("home_size", e.target.value === "" ? null : Number(e.target.value)),
          }), `Tiles along a cube face, ${c.home_size.min}–${c.home_size.max}. Blank keeps the map's own.`))),
      el("fieldset", { class: "asc-group" }, el("legend", {}, heading("population", "Players", "h3")),
        el("div", { class: "asc-fields" },
          group("People", el("div", { class: "asc-stepper" },
            el("button", { class: "asc-button small", type: "button", "aria-label": "One person fewer", disabled: form.humans <= 1, onclick: () => setHumans(form.humans - 1) }, "−"),
            el("output", { "aria-live": "polite" }, String(form.humans)),
            el("button", { class: "asc-button small", type: "button", "aria-label": "One person more", disabled: seats >= c.seats, onclick: () => setHumans(form.humans + 1) }, "+")), "Seats for players who join with a key."),
          group("Computer opponents", el("div", { class: "asc-actions" },
            el("button", { class: "asc-button", type: "button", disabled: seats >= c.seats, onclick: addComputer }, "Add a computer"),
            el("span", { class: "asc-muted" }, `${seats} of ${c.seats} seats`)), "With none, the people play alone. Teammates share vision, do not harm each other and win together.")),
        el("div", { class: "asc-seats" }, seatRows)),
      el("fieldset", { class: "asc-group" }, el("legend", {}, heading("clock", "Pace", "h3")),
        el("div", { class: "asc-fields" },
          field("Starting age", el("select", { id: "age", class: "asc-input", onchange: (e) => setField("age", Number(e.target.value)) },
            c.ages.map((a) => el("option", { value: a.ordinal, selected: a.ordinal === form.age }, `${a.ordinal + 1}. ${a.name}`))), "Every player starts in it."),
          field("Speed %", number("speed", "speed", 10, 1000, "narrow"), "100 is normal; the operator may change it in play."),
          group("Gathering rate", segments("Gathering rate", c.gather_rates.map((g) => [g, `${g} %`]), form.gather_rate, (v) => setField("gather_rate", v)), "Of every income from the world. Units and building keep their speed.", "span"),
          group("Research speed", segments("Research speed", c.research_speeds.map((s) => [s, `${s} %`]), form.research_speed, (v) => setField("research_speed", v)), "Lower is slower. Every research, age advances included; prices stay.", "span"),
          group("Length of a game", el("strong", {}, lengthShort), lengthLong, "span"))),
      el("fieldset", { class: "asc-group" }, el("legend", {}, heading("curfew", "Curfew, UTC", "h3")),
        el("p", { class: "asc-muted" }, "Weekly hours when players cannot attack each other; building, gathering and research go on. Any number of intervals, several on the same day if need be."),
        curfew.view(),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button", type: "button", disabled: state.busy || wrongCurfew || pendingCurfew, title: "Put this curfew in force in the running match now; nothing else changes", onclick: applyCurfew }, "Apply to the running match"))),
      el("fieldset", { class: "asc-group" }, el("legend", {}, heading("pic_scroll", "Rules", "h3")),
        el("div", { class: "asc-fields" },
          group("City area", el("button", {
            type: "button", role: "switch", "aria-checked": form.city_area !== "off" ? "true" : "false", class: "asc-toggle",
            onclick: () => setField("city_area", form.city_area === "off" ? "on" : "off"),
          }, el("img", { src: `art/chrome/${form.city_area === "off" ? "toggle_off" : "toggle_on"}.svg`, alt: "" }), form.city_area === "off" ? "Anywhere in the borders" : "Limits building"),
          form.city_area === "off" ? "Buildings may stand anywhere in your borders; the city area still grows." : "Buildings of a city stand inside its area, the ring that grows with them.", "span"),
          group("Team switching", el("button", {
            type: "button", role: "switch", "aria-checked": form.team_switching !== "forbidden" ? "true" : "false", class: "asc-toggle",
            onclick: () => setField("team_switching", form.team_switching === "forbidden" ? "allowed" : "forbidden"),
          }, el("img", { src: `art/chrome/${form.team_switching === "forbidden" ? "toggle_off" : "toggle_on"}.svg`, alt: "" }), form.team_switching === "forbidden" ? "Teams fixed" : "Allowed"),
          form.team_switching === "forbidden" ? "Players keep the team they start in for the whole match." : "During the match a player may ask to join another team, and leave its own.", "span"))),
      el("fieldset", { class: "asc-group" }, el("legend", {}, heading("pic_shield", "Server behaviour", "h3")),
        el("div", { class: "asc-fields" },
          group("When a player drops", segments("When a player drops", c.disconnect.map((d) => [d, DROP[d]?.[0] || d]), form.on_disconnect, (v) => setField("on_disconnect", v)), DROP[form.on_disconnect]?.[1], "span"),
          field("Wait for them (s)", number("wait", "wait_seconds", 10, 3600, "narrow"), "10–3600; then the takeover."),
          group("Who takes over", el("div", { class: "asc-actions nowrap" }, specSelects(takeover, (spec) => setField("takeover", spec), "Takeover", "takeover")), "The computer that plays a dropped person's side.", "span"),
          field("Autosave every (min)", number("autosave", "autosave_minutes", 0, 120, "narrow"), "Game minutes; 0 saves only on stop."),
          field("Countdown (s)", number("countdown", "countdown_seconds", 0, 60, "narrow"), "Before the match starts, once all are ready."),
          group("Drop-in", el("button", {
            type: "button", role: "switch", "aria-checked": form.drop_in ? "true" : "false", class: "asc-toggle",
            onclick: () => setField("drop_in", !form.drop_in),
          }, el("img", { src: `art/chrome/${form.drop_in ? "toggle_on" : "toggle_off"}.svg`, alt: "" }), form.drop_in ? "No lobby" : "Lobby"),
          form.drop_in ? "The match starts at once; computers play the free seats and people take them at any moment. A taken seat stays taken." : "People gather in the lobby; the match starts when all are ready.", "span"),
          field("Free a seat after (game min)", number("seat-free", "seat_free_after", 1, 10080, "narrow"), "Drop-in: how long a person must be away before you may free their seat."),
          group("Open world", el("button", {
            type: "button", role: "switch", "aria-checked": form.open_world ? "true" : "false", class: "asc-toggle",
            onclick: () => setField("open_world", !form.open_world),
          }, el("img", { src: `art/chrome/${form.open_world ? "toggle_on" : "toggle_off"}.svg`, alt: "" }), form.open_world ? "Open world" : "Off"),
          form.open_world ? "Drop-in too: a free slot holds nothing until someone takes it; nothing plays an away person's side; a defeated person is sent away and the slot offered again; the match never ends." : "An ordinary match.", "span"),
          group("Admission", segments("Admission", (c.admission || Object.keys(ADMISSION)).map((a) => [a, ADMISSION[a]?.[0] || a]), form.admission || "", (v) => setField("admission", v)), ADMISSION[form.admission || ""]?.[1], "span"))));

    return el("section", { class: "asc-panel asc-wide", "aria-labelledby": "asc-setup-title" },
      el("div", { class: "asc-editor-head" },
        el("h2", { class: "asc-editor-title", id: "asc-setup-title" }, state.selected || "Custom",
          el("small", {}, `${state.selected ? (presetChanged ? "edited, not saved" : "preset") : "not a saved preset"}${data.running?.name === (state.selected || "Custom") && !changed ? " · running" : ""}`)),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button gold", type: "button", disabled: blocked, title: wrongCurfew ? "Correct the curfew first" : "Start a new match with these options (the running match is saved and kept)", onclick: startNewMatch }, "Start new match"),
          el("button", {
            class: "asc-button", type: "button", disabled: blocked, title: "Save these options as a preset",
            onclick: () => {
              const name = window.prompt("Save these options as the preset named:", state.selected || "");
              if (!name) return;
              const exists = presetList.some((p) => p.name === name.trim());
              if (exists && name.trim() !== state.selected && !window.confirm(`Overwrite the preset "${name.trim()}"?`)) return;
              savePreset(name.trim());
            },
          }, "Save as preset"))),
      el("p", { class: "asc-summary" }, summary(form)),
      changed ? el("div", { class: "asc-warn", role: "status" }, `These options differ from the running match (${data.running?.name || "current"}). They take effect only with Start new match (the running match is saved and kept).`) : null,
      wrongCurfew ? el("div", { class: "asc-warn", role: "status" }, "The curfew has a mistake: correct it before starting a match or saving a preset.") : null,
      el("div", { class: "asc-split" }, presetsAside, options));
  }

  function phasePill(status) {
    if (!status) return ["off", "Loading…"];
    if (status.phase === "playing") return status.paused_by ? ["moving", "Paused"] : status.waiting_for?.length ? ["moving", "Waiting"] : ["on", "Playing"];
    if (status.phase === "finished") return ["off", "Finished"];
    if (status.phase === "stopped") return ["failed", "Stopped"];
    if (status.phase === "countdown") return ["moving", "Countdown"];
    return ["moving", "Lobby"];
  }

  function metricTile(title, metric, formatter) {
    const history = state.history;
    const game = history.map((p) => Number(p[metric[0]] || 0));
    const system = history.map((p) => Number(p[metric[1]] || 0));
    const max = Math.max(1, ...game, ...system);
    const width = 480, height = 150, pad = 10;
    const path = (values) => values.map((v, i) => `${pad + (i * (width - pad * 2)) / Math.max(values.length - 1, 1)},${height - pad - (Math.min(v, max) / max) * (height - pad * 2)}`).join(" ");
    const latest = history[history.length - 1];
    const chart = svg("svg", { class: "asc-chart", viewBox: `0 0 ${width} ${height}`, preserveAspectRatio: "none", role: "img", "aria-label": title },
      svg("line", { x1: 10, y1: 140, x2: 470, y2: 140, stroke: "#2a3340" }),
      history.length > 1 ? [
        svg("polyline", { fill: "none", stroke: "#3fd0ff", "stroke-width": 3, points: path(game) }),
        svg("polyline", { fill: "none", stroke: "#e8c98a", "stroke-width": 3, points: path(system) }),
      ] : []);
    return el("section", { class: "asc-panel" }, heading(null, title), chart,
      el("div", { class: "asc-actions spread asc-spaced" },
        el("span", { class: "asc-muted" }, el("span", { class: "asc-dot-game" }, "● "), `Game server: ${latest ? formatter(Number(latest[metric[0]] || 0)) : "collecting…"}`),
        el("span", { class: "asc-muted" }, el("span", { class: "asc-dot-system" }, "● "), `System: ${latest ? formatter(Number(latest[metric[1]] || 0)) : "collecting…"}`)),
      el("p", { class: "asc-muted" }, `Last hour · ${history.length} samples, one every ${15} s`));
  }

  function overviewView() {
    const server = state.server, status = server?.status;
    const name = server?.match?.name || "the current match";
    const [pillClass, pillText] = phasePill(status);
    const playing = status?.phase === "playing";
    const paused = Boolean(status?.paused_by);
    const options = state.options?.running?.options || state.options?.current;
    const curfew = status?.curfew ? `${status.curfew} UTC · ${status.curfew_on ? "in force now" : "not in force now"}` : "none";
    return el("div", { class: "asc-grid" },
      el("section", { class: "asc-panel asc-wide" }, heading("cities", "Server"),
        el("div", { class: "asc-value" }, status ? `${pillText}: ${name}` : "Loading…"),
        el("p", { class: "asc-muted" }, summary(options), server?.match?.created ? ` · set up ${server.match.created} UTC` : ""),
        el("p", { class: "asc-muted" }, status ? `${status.phase}${playing ? `, tick ${status.tick}, game time ${gameTime(status.tick)}` : ""} · speed ${status.speed} % · ${status.connections} connected${status.paused_by ? ` · paused by ${status.paused_by}` : ""}${status.waiting_for?.length ? ` · waiting for ${status.waiting_for.join(", ")}` : ""}` : ""),
        el("div", { class: "asc-actions asc-server-buttons" },
          el("span", { class: `asc-state ${pillClass}`, role: "status" }, el("span", { class: "asc-dot" }), pillText),
          el("button", { class: "asc-button caution", type: "button", disabled: state.busy || !playing || paused, onclick: () => action("match/pause", {}) }, "Pause"),
          el("button", { class: "asc-button go", type: "button", disabled: state.busy || !paused, onclick: () => action("match/resume", {}) }, "Resume"),
          el("button", { class: "asc-button", type: "button", disabled: state.busy || !(playing || status?.phase === "finished"), title: "Save the match now; the save appears on the Saves tab", onclick: () => action("match/save", {}, (data) => { state.notice = `Saving as ${data.name}.`; }) }, "Save now"),
          el("button", { class: "asc-button gold", type: "button", onclick: () => { state.tab = "setup"; render(); } }, "New match…")),
        el("p", { class: "asc-muted" }, managed
          ? "Starting, stopping and restarting the game server are on the manager's bar above; this page stays up meanwhile. A stop saves the match and a start resumes it."
          : "Starting, stopping and restarting the server process stay with the system's service manager; a stop saves the match and a restart resumes it.")),
      el("div", { class: "asc-row" },
        el("section", { class: "asc-panel" }, heading(null, "Match"),
          el("div", { class: "asc-value" }, status?.phase || "—"),
          el("p", { class: "asc-muted" }, status ? `${status.phase === "finished" ? `ended at ${gameTime(status.end_tick)} · ` : ""}tick ${status.tick} · speed ${status.speed} % · ${status.seats.length} seats · ${status.connections} connected · ${status.desyncs} desyncs` : "")),
        el("section", { class: "asc-panel" }, heading(null, "Game server memory"),
          el("div", { class: "asc-value" }, bytes(server?.process?.memoryBytes)),
          el("p", { class: "asc-muted" }, `Host used: ${bytes(server?.host?.memoryUsedBytes)} / ${bytes(server?.host?.memoryTotalBytes)}`)),
        el("section", { class: "asc-panel" }, heading(null, "CPU"),
          el("div", { class: "asc-value" }, server?.process?.cpuPercent != null ? `${server.process.cpuPercent.toFixed(1)} %` : "—"),
          el("p", { class: "asc-muted" }, `This server, of one processor · load ${server?.host?.load1 != null ? server.host.load1.toFixed(2) : "—"} · ${server?.host?.cpus || "—"} processors`)),
        el("section", { class: "asc-panel" }, heading("curfew", "Curfew"),
          el("div", { class: "asc-value" }, status?.curfew_on ? "In force" : status?.curfew ? "Not now" : "None"),
          el("p", { class: "asc-muted" }, curfew))),
      el("div", { class: "asc-row charts" },
        metricTile("Game server RAM vs system RAM", ["memoryBytes", "systemMemoryBytes"], bytes),
        metricTile("Game server CPU vs system CPU", ["cpuPercent", "systemCpuPercent"], (v) => `${v.toFixed(1)} %`)));
  }

  function matchView() {
    const status = state.server?.status;
    const factions = state.options?.choices?.factions;
    if (!status) return el("section", { class: "asc-panel" }, heading("population", "Seats"), el("p", { class: "asc-muted" }, "Loading…"));
    const ranking = [...(status.ranking || [])].sort((a, b) => a.rank - b.rank);
    return el("section", { class: "asc-panel" }, heading("population", "Seats"),
      el("p", { class: "asc-muted" }, `Phase ${status.phase} · tick ${status.tick} · speed ${status.speed} % · when someone drops: ${DROP[status.on_disconnect]?.[0] || status.on_disconnect} · hash checks ${status.hash_checks} · snapshots sent ${status.snapshots_sent}${status.last_save ? ` · last save ${status.last_save}` : ""}`),
      el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table" },
        el("thead", {}, el("tr", {}, ["Seat", "Name", "Faction", "Team", "Kind", "State", status.drop_in ? "Away" : "Ready", status.drop_in ? "" : null, "Player"].filter((h) => h !== null).map((h) => el("th", {}, h)))),
        el("tbody", {}, status.seats.map((seat) => el("tr", {},
          el("td", {}, `${seat.seat}${seat.host ? " (host)" : ""}`), el("td", {}, seat.free ? "free to take" : seat.name), el("td", {}, nameOf(factions, seat.faction) || seat.faction),
          el("td", {}, seat.team ? `Team ${seat.team}` : "—"),
          el("td", {}, seat.kind), el("td", {}, el("span", { class: `asc-pill ${seat.suspended ? "suspended" : seat.state}`, title: seat.suspended ? "Suspended: the domain is frozen and protected; its person may watch" : seat.away_label === "away · adviser" ? "Away: the server's adviser keeps the domain running" : "" }, seat.suspended ? "suspended" : seat.away_label || seat.state)),
          status.drop_in ? [
            el("td", {}, seat.away_ticks != null ? `${gameTime(seat.away_ticks)} game time` : "—"),
            el("td", {}, seat.away_ticks != null ? el("button", {
              class: "asc-button small", type: "button", disabled: state.busy,
              title: seat.away_ticks >= status.seat_free_after ? `Free ${seat.name}'s seat: a computer plays it and anyone may take it` : `${seat.name} may lose the seat after ${gameTime(status.seat_free_after)} away`,
              onclick: () => { if (window.confirm(`Free ${seat.name}'s seat? A computer plays it and anyone with a key may take it; ${seat.name} takes it back only while it is still free.`)) action("match/free-seat", { seat: seat.seat }, (data) => { state.notice = data.text; }); },
            }, "Free seat") : null),
          ] : el("td", {}, seat.ready ? "yes" : "—"),
          el("td", {}, seat.held ? el("div", { class: "asc-actions nowrap" },
            el("button", { class: "asc-button small", type: "button", disabled: state.busy || !seat.connected, title: seat.connected ? `End ${seat.name}'s session; the seat stays theirs` : `${seat.name} is not connected`, onclick: () => kick(seat) }, "Kick"),
            el("button", { class: "asc-button small", type: "button", disabled: state.busy || seat.suspended, title: seat.suspended ? `${seat.name} is suspended; lift it in the list below` : `Suspend ${seat.name}: the domain is frozen and protected; they may watch`, onclick: () => suspend(seat) }, "Suspend"),
            el("button", { class: "asc-button small danger", type: "button", disabled: state.busy, title: `Ban ${seat.name}: their seat token and address are refused and the seat is freed`, onclick: () => ban(seat) }, "Ban")) : "—")))))),
      suspensionsList(),
      bansList(),
      status.open_world ? el("p", { class: "asc-muted" }, `Open world: ${status.free_seats} free ${status.free_seats === 1 ? "slot" : "slots"}, ${status.active_players} active ${status.active_players === 1 ? "player" : "players"}. It never ends.`) : null,
      status.drop_in ? el("p", { class: "asc-muted" }, `Drop-in: ${status.free_seats} free ${status.free_seats === 1 ? "seat" : "seats"}. A taken seat stays taken; you may free it once its person has been away for ${gameTime(status.seat_free_after)} of game time.`) : null,
      status.waiting_for?.length ? el("p", { class: "asc-muted" }, `Waiting for: ${status.waiting_for.join(", ")}`) : null,
      status.phase === "finished" ? [
        el("h3", { class: "asc-heading asc-spaced" }, "Match finished"),
        el("p", { class: "asc-muted" }, `${status.end_reason === "last_standing" ? "Only human players are left; they may keep playing." : "No human player is left."} Ended at game time ${gameTime(status.end_tick)} (tick ${status.end_tick}). Start a new match on the New match tab; this one is kept with its report.`),
        el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table" },
          el("thead", {}, el("tr", {}, ["Rank", "Player", "Nation", "Team", "Played by", "Standing", "Score"].map((h) => el("th", {}, h)))),
          el("tbody", {}, ranking.map((p) => el("tr", {}, el("td", {}, p.rank), el("td", {}, p.name), el("td", {}, p.nation), el("td", {}, p.shared_team ? `Team ${p.shared_team}` : "—"), el("td", {}, p.human ? "human" : "computer"), el("td", {}, p.standing), el("td", {}, p.score)))))),
      ] : null,
      el("div", { class: "asc-actions asc-spaced" }, el("button", { class: "asc-button", type: "button", disabled: state.busy, onclick: downloadReport }, "Download the match report (JSON)")),
      el("p", { class: "asc-muted" }, "A new match with other settings is started on the New match tab."));
  }

  function suspensionsList() {
    const suspensions = state.suspensions || [];
    return [
      el("h3", { class: "asc-heading asc-spaced" }, `Suspensions (${suspensions.length})`),
      suspensions.length ? el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table" },
        el("thead", {}, el("tr", {}, ["Suspension", "Player", "Reason", "Made (UTC)", "Ends", ""].map((h) => el("th", {}, h)))),
        el("tbody", {}, suspensions.map((s) => el("tr", {},
          el("td", {}, String(s.id)), el("td", {}, s.name || "—"), el("td", {}, s.reason || "—"), el("td", {}, s.created),
          el("td", {}, s.until ? `${s.until} UTC (${s.hoursLeft} h left)` : "when lifted"),
          el("td", {}, el("button", { class: "asc-button small", type: "button", disabled: state.busy, onclick: () => unsuspend(s) }, "Lift"))))))) :
        el("p", { class: "asc-muted" }, "Nobody is suspended. A suspension freezes the person's domain (no orders, no gathering, nothing harms it and it harms nothing); they keep the seat and may watch."),
    ];
  }

  function bansList() {
    const bans = state.bans || [];
    return [
      el("h3", { class: "asc-heading asc-spaced" }, `Bans (${bans.length})`),
      bans.length ? el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table" },
        el("thead", {}, el("tr", {}, ["Ban", "Player", "Reason", "Made (UTC)", "Ends", ""].map((h) => el("th", {}, h)))),
        el("tbody", {}, bans.map((b) => el("tr", {},
          el("td", {}, String(b.id)), el("td", {}, b.name || "—"), el("td", {}, b.reason || "—"), el("td", {}, b.created),
          el("td", {}, b.until ? `${b.until} UTC (${b.hoursLeft} h left)` : "never"),
          el("td", {}, el("button", { class: "asc-button small", type: "button", disabled: state.busy, onclick: () => unban(b) }, "Lift"))))))) :
        el("p", { class: "asc-muted" }, "Nobody is banned. A ban refuses the person's seat token and network address (the server keeps only salted hashes of them) and frees their seat."),
    ];
  }

  function admissionPanel() {
    const status = state.server?.status;
    const mode = status?.admission || "key";
    return el("section", { class: "asc-panel" }, heading("pic_shield", "Admission"),
      el("p", {}, "This match: ", el("strong", {}, ADMISSION[mode]?.[0] || mode), ` · at most ${status?.slots_per_address || "any number of"} slot${status?.slots_per_address === 1 ? "" : "s"} per network address for people without a key · ${status?.bans ?? 0} ban(s)`),
      el("p", { class: "asc-muted" }, ADMISSION[mode]?.[1] || ""),
      el("div", { class: "asc-actions" },
        el("label", { class: "asc-actions" }, el("span", {}, "Join password"), el("input", { id: "join-password", class: "asc-input", type: "password", autocomplete: "new-password", minlength: 6, value: state.joinPassword, oninput: (e) => { state.joinPassword = e.target.value; } })),
        el("button", { class: "asc-button", type: "button", disabled: state.busy || state.joinPassword.length < 6, onclick: setJoinPassword }, "Set password")),
      el("p", { class: "asc-muted" }, "Used when the admission is Password: 6 characters or more, told to your players however you like. The server keeps only a salted hash; wrong passwords are limited per address as sign-ins here are. Keys and seat tokens work in every mode."));
  }

  function keysView() {
    const keys = state.keys;
    return el("div", { class: "asc-grid" }, admissionPanel(), el("section", { class: "asc-panel" }, heading("pic_person", "Join keys"),
      el("p", { class: "asc-muted" }, "One key admits one person once; it does not reserve a seat. The server keeps only a hash: a new key is shown here once, so copy it now and hand it on privately."),
      el("p", {}, "Unused: ", el("strong", {}, String(keys?.unused ?? "—")), " · used: ", el("strong", {}, String(keys?.used ?? "—"))),
      el("div", { class: "asc-actions" },
        el("label", { class: "asc-actions" }, el("span", {}, "How many"), el("input", { id: "key-count", class: "asc-input count", type: "number", min: 1, max: state.options?.choices?.seats || 64, value: state.keyCount, oninput: (e) => { state.keyCount = e.target.value; } })),
        el("button", { class: "asc-button gold", type: "button", disabled: state.busy, onclick: addKeys }, "Create keys"),
        el("button", { class: "asc-button danger", type: "button", disabled: state.busy || !keys?.unused, onclick: withdrawUnused }, "Withdraw all unused keys")),
      el("p", { class: "asc-muted" }, "Withdrawing makes every key not yet used stop working at once (for lost or exposed keys). People already seated keep their seats; they rejoin with their seat token, not a key. A new match starts with no keys."),
      state.newKeys.length ? el("div", { class: "asc-spaced" },
        el("p", { class: "asc-muted" }, "New keys (shown once):"),
        el("div", { class: "asc-keys" }, state.newKeys.map((k) => el("div", {}, k))),
        el("div", { class: "asc-actions asc-spaced" },
          el("button", { class: "asc-button", type: "button", onclick: () => navigator.clipboard?.writeText(state.newKeys.join("\n")) }, "Copy"),
          el("button", { class: "asc-button", type: "button", onclick: () => { state.newKeys = []; render(); } }, "Hide"))) : null));
  }

  function savesView() {
    const saves = state.saves?.saves || [];
    const archived = state.saves?.archived || [];
    return el("div", { class: "asc-grid" },
      el("section", { class: "asc-panel asc-wide" }, heading("pic_scroll", "Saves"),
        el("p", { class: "asc-muted" }, "Autosaves at the interval the match was set up with, on Save now, and on every stop or restart."),
        el("div", { class: "asc-table-wrap" }, el("table", { class: "asc-table" },
          el("thead", {}, el("tr", {}, ["Name", "Saved (UTC)", "Size"].map((h) => el("th", {}, h)))),
          el("tbody", {}, saves.map((s) => el("tr", {}, el("td", {}, el("code", {}, s.name)), el("td", {}, s.modified), el("td", {}, bytes(s.sizeBytes))))))),
        saves.length ? null : el("p", { class: "asc-muted" }, "No saves yet.")),
      el("section", { class: "asc-panel asc-wide" }, heading(null, "Earlier matches"),
        el("p", { class: "asc-muted" }, "Each new match keeps the one before it on the server, with its saves and report, under the date and time (UTC) it was set aside."),
        archived.length ? el("ul", { class: "asc-list" }, archived.map((a) => el("li", {}, a.name))) : el("p", { class: "asc-muted" }, "None kept yet.")));
  }

  function logView() {
    return el("section", { class: "asc-panel" }, heading("research", `Server log (last ${state.log.length} lines, UTC)`),
      el("div", { id: "log", class: "asc-log", tabindex: 0 }, state.log.length ? state.log.join("\n") : "—"));
  }

  function mainView() {
    const status = state.server?.status;
    return [
      el("header", { class: "asc-header" },
        el("img", { class: "asc-emblem", src: "art/chrome/emblem.svg", alt: "", "aria-hidden": "true" }),
        el("div", { class: "asc-title" },
          el("div", { class: "asc-kicker" }, "Server administration"),
          el("h1", {}, "Ascension Server"),
          el("p", {}, `Release ${status?.version || "—"} · rules ${status?.rules || "—"} · players join `, el("code", {}, `${window.location.origin}${window.location.pathname.replace(/admin\/.*$/, "")}`))),
        el("div", { class: "asc-actions" },
          el("button", { class: "asc-button", type: "button", disabled: state.busy, onclick: () => { refresh(); loadOptions(); } }, state.busy ? "Working…" : "Refresh"),
          el("button", { class: "asc-button", type: "button", onclick: () => api("logout", {}).catch(() => {}).finally(() => { state.signedIn = false; render(); }) }, "Sign out"))),
      state.error ? el("div", { class: "asc-error", role: "alert" }, state.error) : null,
      state.notice ? el("div", { class: "asc-notice", role: "status" }, state.notice) : null,
      el("nav", { class: "asc-tabs", "aria-label": "Sections" }, TABS.map(([key, label, iconName]) => el("button", {
        type: "button", "aria-current": state.tab === key ? "page" : undefined, class: `asc-tab ${state.tab === key ? "active" : ""}`,
        onclick: () => { state.tab = key; render(); if (key === "log" || key === "saves" || key === "keys") refresh(); },
      }, icon(iconName), label))),
      state.tab === "overview" ? overviewView() : null,
      state.tab === "setup" ? el("div", { class: "asc-grid" }, setupView()) : null,
      state.tab === "match" ? matchView() : null,
      state.tab === "keys" ? keysView() : null,
      state.tab === "saves" ? savesView() : null,
      state.tab === "log" ? logView() : null,
    ];
  }

  // Rebuilds the page, keeping the focus, the caret and the log's scroll where they were.
  function render() {
    const active = document.activeElement;
    const focusId = active && active.id ? active.id : null;
    let caret = null;
    try { caret = focusId ? [active.selectionStart, active.selectionEnd] : null; } catch (_) { caret = null; }
    const logBox = document.getElementById("log");
    const logAtEnd = !logBox || logBox.scrollTop + logBox.clientHeight >= logBox.scrollHeight - 4;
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
    const newLog = document.getElementById("log");
    if (newLog && logAtEnd) newLog.scrollTop = newLog.scrollHeight;
  }

  async function start() {
    try {
      await api("session");
      state.signedIn = true;
      render();
      await Promise.all([refresh(), loadOptions()]);
    } catch (_) {
      state.signedIn = false;
      render();
    }
    window.setInterval(poll, 10000);
  }

  // The manager's bar says when its game server is back (task 190): load everything again.
  window.addEventListener("asc-game-up", () => {
    if (!state.signedIn) return;
    state.error = "";
    Promise.all([refresh(), loadOptions()]);
  });

  start();
})();

// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The fleet manager's bar (task 189), above the admin page of `rom serve`: the game server's
// state, start, stop, restart, upgrade and a new match in a fresh process; while the game is
// down, its last log lines. Every text from the server goes into the page as text.
// Task 190: while the game is not running, the admin page underneath (whose every call would
// fail) is hidden and the bar is the page's one clear state; when the game is back, the admin
// page is told to load again (the `asc-game-up` event).
"use strict";

(() => {
  const bar = document.createElement("div");
  bar.className = "asc-manager fleet-bar";
  bar.hidden = true;
  document.body.prepend(bar);
  // Until the first state arrives, nothing of the admin page shows.
  document.body.classList.add("fleet-pending");

  const ui = { data: null, busy: false, message: "", error: "", version: "", force: false, gameUp: null };

  // Hides the admin page while the game is not running; tells it when the game is back.
  function showGame(data) {
    document.body.classList.remove("fleet-pending");
    const up = !data || data.game.state === "running";
    document.body.classList.toggle("fleet-game-down", !up);
    if (data && up && ui.gameUp === false) window.dispatchEvent(new Event("asc-game-up"));
    ui.gameUp = data ? up : null;
  }

  async function signOut() {
    try {
      await fetch("api/logout", { method: "POST", credentials: "same-origin", headers: { Accept: "application/json", "Content-Type": "application/json" }, body: "{}" });
    } catch (_) { /* the page reloads either way */ }
    window.location.reload();
  }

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
    for (const child of children.flat(Infinity)) {
      if (child === null || child === undefined || child === false) continue;
      node.append(child instanceof Node ? child : document.createTextNode(String(child)));
    }
    return node;
  }

  async function call(path, body) {
    const options = { credentials: "same-origin", headers: { Accept: "application/json" } };
    if (body !== undefined) {
      options.method = "POST";
      options.headers["Content-Type"] = "application/json";
      options.body = JSON.stringify(body);
    }
    const response = await fetch(`api/manager/${path}`, options);
    const data = await response.json().catch(() => ({}));
    if (response.status === 401) { ui.data = null; throw new Error(""); }
    if (data.state) ui.data = data.state;
    if (!response.ok) throw new Error(data.error || `${response.status} ${response.statusText}`);
    return data;
  }

  const LABEL = { running: "Running", starting: "Starting", stopping: "Stopping", stopped: "Stopped", crashed: "Crashed" };
  const CLASS = { running: "on", starting: "moving", stopping: "moving", stopped: "off", crashed: "failed" };

  function duration(seconds) {
    if (seconds < 60) return `${seconds} s`;
    if (seconds < 3600) return `${Math.floor(seconds / 60)} min`;
    return `${Math.floor(seconds / 3600)} h ${Math.floor((seconds % 3600) / 60)} min`;
  }

  async function act(path, body, question) {
    if (question && !window.confirm(question)) return;
    ui.busy = true; ui.error = ""; ui.message = "";
    render();
    try {
      const data = await call(path, body);
      ui.data = data;
      ui.message = "Done.";
    } catch (failure) {
      ui.error = failure.message;
    }
    ui.busy = false;
    render();
  }

  function render() {
    const data = ui.data;
    bar.hidden = !data;
    bar.replaceChildren();
    showGame(data);
    if (!data) return;
    const game = data.game;
    const state = game.state;
    const running = state === "running" || state === "starting";
    const others = (data.versions || []).filter((v) => v !== game.version);
    if (!ui.version || !others.includes(ui.version)) ui.version = others[others.length - 1] || "";
    const facts = [
      game.version ? `version ${game.version}` : null,
      `${state === "running" ? "up" : "for"} ${duration(game.seconds)}`,
      game.restarts ? `${game.restarts} restart${game.restarts === 1 ? "" : "s"} after a crash` : null,
      !running && game.lastExit ? `last exit: ${game.lastExit}` : null,
    ].filter(Boolean).join(" · ");
    const parts = [
      el("div", { class: "fleet-row" },
        el("span", { class: "fleet-name", text: data.instance }),
        el("span", { class: `asc-state ${CLASS[state] || "off"}`, role: "status" }, el("span", { class: "asc-dot" }), `Game server: ${LABEL[state] || state}`),
        el("span", { class: "fleet-facts", text: facts }),
        el("div", { class: "asc-actions" },
          !running ? el("button", { class: "asc-button go", type: "button", disabled: ui.busy, onclick: () => act("game/start", {}) }, state === "crashed" ? "Start after the crash" : "Start") : null,
          running ? el("button", { class: "asc-button caution", type: "button", disabled: ui.busy, onclick: () => act("game/restart", {}, "Restart the game server? It saves first; players reconnect.") }, "Restart") : null,
          running ? el("button", { class: "asc-button danger", type: "button", disabled: ui.busy, onclick: () => act("game/stop", {}, "Stop the game server? It saves first.") }, "Stop") : null,
          others.length ? el("select", { class: "fleet-select", "aria-label": "Version", onchange: (e) => { ui.version = e.target.value; } },
            others.map((v) => el("option", { value: v, selected: v === ui.version, text: v }))) : null,
          others.length ? el("label", { class: "fleet-check" },
            el("input", { type: "checkbox", checked: ui.force, onchange: (e) => { ui.force = e.target.checked; } }), "even during a match") : null,
          others.length ? el("button", { class: "asc-button", type: "button", disabled: ui.busy || !ui.version, onclick: () => act("upgrade", { version: ui.version, force: ui.force }, `Move this instance to version ${ui.version}? The game server restarts.`) }, "Change version") : null,
          el("button", { class: "asc-button", type: "button", disabled: ui.busy, onclick: () => act("fresh", { confirm: true }, "Start a new match in a fresh process? The current match is saved and kept; the game server restarts with the instance's match options.") }, "New match, fresh process"))),
      ui.error ? el("div", { class: "asc-error fleet-message", role: "alert", text: ui.error }) : null,
      ui.message && !ui.error ? el("div", { class: "asc-notice fleet-message", text: ui.message }) : null,
      !running || state === "starting" ? el("div", { class: "fleet-down" },
        el("div", { class: "asc-warn", text: state === "starting"
          ? "The game server is starting; the match's page comes back when it answers."
          : `The game server is ${LABEL[state] ? LABEL[state].toLowerCase() : state}. This page stays up: press Start to run it again. The match's settings, seats and keys come back with it. Its last log lines:` }),
        el("div", { class: "asc-log", text: (data.log || []).join("\n") || "(no lines yet)" }),
        el("div", { class: "asc-actions fleet-down-actions" },
          el("button", { class: "asc-button", type: "button", onclick: signOut }, "Sign out"))) : null,
    ];
    bar.append(...parts.filter(Boolean));
  }

  async function poll() {
    try {
      const response = await fetch("api/manager/state", { credentials: "same-origin", headers: { Accept: "application/json" } });
      ui.data = response.ok ? await response.json() : null;
    } catch (_) {
      ui.data = null;
    }
    if (!ui.busy) render();
  }

  poll();
  window.setInterval(poll, 3000);
})();

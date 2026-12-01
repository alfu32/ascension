// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The curfew editor shared by the admin page and the fleet console: the interval rows and the
// week strip, which is an editor too (task 194). The strip's grid and its compaction follow
// the same rules as the launcher's `compact` (rom-app launcher/curfew.rs) and are checked
// against the same table (rom-app launcher/curfew_cases.txt) by rom-net's tests. A grid is the
// week's 672 quarter hours, Monday 00:00 first, 1 under curfew; the server's `strip` reads
// into one.
"use strict";

const AscCurfew = (() => {
  const QUARTERS = 96;
  const WEEK = 7 * QUARTERS;
  // rom_match::curfew's reason for a roster that leaves no time to fight.
  const WHOLE_WEEK = "it covers the whole week: there would be no time left to fight";

  const clock = (q) => `${String(Math.floor(q / 4)).padStart(2, "0")}:${String((q % 4) * 15).padStart(2, "0")}`;

  // The grid of a strip text ("0"/"1" per quarter hour), or an empty grid.
  function gridOf(strip) {
    const grid = new Array(WEEK).fill(0);
    if (strip) for (let i = 0; i < WEEK; i++) grid[i] = strip[i] === "1" ? 1 : 0;
    return grid;
  }

  // How much of an hour is under curfew: 0 none, 1 part (a quarter-hour edge cuts it), 2 all.
  function hourOf(grid, day, hour) {
    let on = 0;
    for (let k = 0; k < 4; k++) on += grid[day * QUARTERS + hour * 4 + k];
    return on === 0 ? 0 : on === 4 ? 2 : 1;
  }

  // A new grid with each [day, hour] of `hours` wholly under curfew (`on`) or free.
  function paint(grid, hours, on) {
    const next = grid.slice();
    for (const [day, hour] of hours) for (let k = 0; k < 4; k++) next[day * QUARTERS + hour * 4 + k] = on ? 1 : 0;
    return next;
  }

  // The hours a drag crosses from one [day, hour] to the next, both included: a straight line,
  // the nearest cell at each step, halves rounded up.
  function crossed(from, to) {
    const dd = to[0] - from[0], dh = to[1] - from[1];
    const steps = Math.max(Math.abs(dd), Math.abs(dh));
    if (!steps) return [from];
    const at = (delta, k) => Math.floor((2 * delta * k + steps) / (2 * steps));
    const out = [];
    for (let k = 0; k <= steps; k++) out.push([from[0] + at(dd, k), from[1] + at(dh, k)]);
    return out;
  }

  // The first day a row names, as the roster spells its days (a run through Sunday into
  // Monday starts on its first day).
  function firstDay(days) {
    if (days.every(Boolean)) return 0;
    for (let d = 0; d < 7; d++) if (days[d] && !days[(d + 6) % 7]) return d;
    return 0;
  }

  // The rows of a grid in their simplest form, { rows } or { error }:
  // 1. each day's adjacent quarter hours make one interval;
  // 2. an interval that reaches midnight continues into the next day's interval that starts at
  //    00:00 (Sunday into Monday too), as one interval ending that day, when together they
  //    last less than a day; otherwise it ends at 24:00;
  // 3. intervals with the same From and To on several days share one row with those days;
  // 4. the rows are ordered by the first day they name, then From.
  // A grid under curfew from end to end is refused.
  function compact(grid) {
    if (grid.every(Boolean)) return { error: WHOLE_WEEK };
    const runs = [];
    for (let d = 0; d < 7; d++) {
      const list = [];
      let start = -1;
      for (let q = 0; q <= QUARTERS; q++) {
        const on = q < QUARTERS && grid[d * QUARTERS + q];
        if (on && start < 0) start = q;
        if (!on && start >= 0) { list.push([start, q]); start = -1; }
      }
      runs.push(list);
    }
    const joins = (list, until) => {
      const last = list[list.length - 1];
      return Boolean(last) && last[1] === QUARTERS && until < last[0];
    };
    const groups = [];
    for (let d = 0; d < 7; d++) {
      const next = runs[(d + 1) % 7];
      runs[d].forEach(([from, to], index) => {
        // This is the next day's part of the previous day's interval.
        if (index === 0 && from === 0 && joins(runs[(d + 6) % 7], to)) return;
        const end = next.length && next[0][0] === 0 && to === QUARTERS && next[0][1] < from ? next[0][1] : to;
        let group = groups.find((g) => g.from === from && g.to === end);
        if (!group) { group = { from, to: end, days: [false, false, false, false, false, false, false] }; groups.push(group); }
        group.days[d] = true;
      });
    }
    const keyed = groups.map((g) => ({ first: firstDay(g.days), from: g.from, row: { days: g.days, from: clock(g.from), to: clock(g.to) } }));
    keyed.sort((a, b) => a.first - b.first || a.from - b.from);
    return { rows: keyed.map((k) => k.row) };
  }

  // ---- the curfew editor (tasks 187, 190, 194): the rows, then the week strip as an editor.
  // One editor for the admin page and the fleet console.

  const DAY_NAMES = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
  const copy = (value) => JSON.parse(JSON.stringify(value));
  function stable(value) {
    if (Array.isArray(value)) return `[${value.map(stable).join(",")}]`;
    if (value && typeof value === "object") return `{${Object.keys(value).sort().map((k) => `${JSON.stringify(k)}:${stable(value[k])}`).join(",")}}`;
    return JSON.stringify(value === undefined ? null : value);
  }
  const same = (a, b) => stable(a) === stable(b);
  const minutesOf = (text) => {
    const [h, m] = String(text).split(":").map(Number);
    return h * 60 + m;
  };

  function timeOptions(el, withEnd, value) {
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

  // An editor bound to its page. `host` gives the page's `el` and `svg` builders, `check(body)`
  // (the server's curfew check: `{rows}` or `{text}`), `render()`, `failed(error)` and
  // `roster(text)`, told the roster each time the rows make a valid one.
  function editor(host) {
    const { el, svg } = host;
    const s = { rows: [], checked: null, pending: false, strip: null, refused: "", token: 0 };
    let timer = null;
    let drag = null;

    // Loads a roster text into rows (empty: no curfew).
    function load(text) {
      const token = ++s.token;
      s.rows = []; s.checked = null; s.pending = false; s.strip = null; s.refused = "";
      window.clearTimeout(timer);
      if (!text) return;
      host.check({ text }).then((checked) => {
        if (s.token !== token) return;
        s.rows = checked.rows || [];
        s.checked = checked;
        host.render();
      }).catch(host.failed);
    }

    function changed() {
      s.pending = true;
      if (!s.strip || !same(s.strip.rows, s.rows)) s.refused = "";
      host.render();
      window.clearTimeout(timer);
      timer = window.setTimeout(checkRows, 150);
    }

    async function checkRows() {
      const rows = copy(s.rows);
      const token = s.token;
      try {
        const checked = await host.check({ rows });
        if (s.token !== token || !same(rows, s.rows)) return;
        s.checked = checked;
        s.pending = false;
        if (!checked.error && checked.errors.every((e) => !e)) host.roster(checked.roster);
        host.render();
      } catch (failure) { host.failed(failure); }
    }

    const setRows = (rows) => { s.rows = rows; changed(); };
    // The rows have a mistake the server named.
    const wrong = () => Boolean(s.checked && (s.checked.error || s.checked.errors.some(Boolean)) && same(s.checked.rows, s.rows));

    // What the strip shows and edits: the grid, the rows with a problem a toggle keeps, and what
    // is wrong with the roster as a whole; null while the rows are being checked.
    function stripBase() {
      if (s.strip && same(s.strip.rows, s.rows)) return s.strip;
      const checked = s.checked;
      if (checked && same(checked.rows, s.rows)) {
        return { rows: s.rows, grid: gridOf(checked.strip), keep: s.rows.filter((_, i) => checked.errors[i]), error: checked.error };
      }
      if (!s.rows.length && !s.pending) return { rows: [], grid: gridOf(""), keep: [], error: null };
      return null;
    }

    // Sets `hours` under curfew (`on`) or free and rebuilds the rows in their simplest form; a
    // change that would cover the whole week is refused with the reason.
    function paintHours(hours, on) {
      const base = stripBase();
      if (!base) return;
      if (base.error) { s.refused = `correct the intervals first (${base.error})`; host.render(); return; }
      const grid = paint(base.grid, hours, on);
      if (same(grid, base.grid)) return;
      const out = compact(grid);
      if (out.error) { s.refused = out.error; host.render(); return; }
      s.rows = [...out.rows, ...copy(base.keep)];
      s.strip = { rows: copy(s.rows), grid, keep: base.keep, error: null };
      s.refused = "";
      changed();
    }

    // The [day, hour] of the strip's cell under the pointer, or null.
    function cellAt(event) {
      const node = document.elementFromPoint(event.clientX, event.clientY);
      if (!node || !node.classList || !node.classList.contains("cell")) return null;
      return [Number(node.dataset.day), Number(node.dataset.hour)];
    }

    function stripMove(event) {
      if (!drag) return;
      const at = cellAt(event);
      if (!at || (at[0] === drag.last[0] && at[1] === drag.last[1])) return;
      const hours = crossed(drag.last, at);
      drag.last = at;
      paintHours(hours, drag.on);
    }

    function stripEnd() {
      drag = null;
      window.removeEventListener("pointermove", stripMove);
      window.removeEventListener("pointerup", stripEnd);
      window.removeEventListener("pointercancel", stripEnd);
    }

    // A press toggles its hour and starts a drag that sets every hour it crosses the same way:
    // the opposite of this hour (an hour cut by a quarter-hour edge goes under curfew). The
    // page is drawn again at each change, so the drag listens on the window.
    function stripPress(event) {
      if (event.button !== 0) return;
      const at = cellAt(event);
      const base = stripBase();
      if (!at || !base) return;
      event.preventDefault();
      stripEnd();
      drag = { on: hourOf(base.grid, at[0], at[1]) !== 2, last: at };
      window.addEventListener("pointermove", stripMove);
      window.addEventListener("pointerup", stripEnd);
      window.addEventListener("pointercancel", stripEnd);
      paintHours([at], drag.on);
    }

    // 7 days × 24 hours, the curfew's quarter hours shaded, as the game will play them; an hour
    // a quarter-hour edge cuts is half shaded. Each hour is a cell to click or drag across.
    function weekStrip(grid) {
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
        if (grid) {
          for (let h = 0; h < 24; h++) {
            if (hourOf(grid, d, h) === 1) parts.push(svg("rect", { class: "part", x: label + h * 4 * cell, y, width: 4 * cell, height: rowH }));
          }
          let start = -1;
          for (let q = 0; q <= QUARTERS; q++) {
            const on = q < QUARTERS && grid[d * QUARTERS + q];
            if (on && start < 0) start = q;
            if (!on && start >= 0) {
              parts.push(svg("rect", { class: "on", x: label + start * cell, y, width: (q - start) * cell, height: rowH }));
              start = -1;
            }
          }
        }
      }
      for (const h of [6, 12, 18]) parts.push(svg("line", { class: "grid", x1: label + h * 4 * cell, x2: label + h * 4 * cell, y1: top, y2: height }));
      for (let d = 0; d < 7; d++) {
        for (let h = 0; h < 24; h++) {
          parts.push(svg("rect", { class: "cell", "data-day": d, "data-hour": h, x: label + h * 4 * cell, y: top + d * (rowH + 2), width: 4 * cell, height: rowH }));
        }
      }
      const strip = svg("svg", { class: `asc-strip ${grid ? "editable" : ""}`, viewBox: `0 0 ${width} ${height}`, role: "img", "aria-label": "The week's curfew hours, UTC: click or drag across the hours to change them" }, parts);
      strip.addEventListener("pointerdown", stripPress);
      return strip;
    }

    // The editor: one row per interval, then the week strip. Handlers read the rows as they are
    // when they run, not as they were when the page was drawn.
    function view() {
      const rows = s.rows;
      const checked = s.checked;
      const current = checked && same(checked.rows, rows);
      const setRow = (i, change) => setRows(s.rows.map((r, j) => (j === i ? { ...r, ...change } : r)));
      const toggle = (i, k) => setRow(i, { days: s.rows[i].days.map((on, j) => (j === k ? !on : on)) });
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
              el("label", {}, "From", el("select", { id: `curfew-from-${i}`, class: "asc-input time", "aria-label": `Interval ${i + 1}: from (UTC)`, onchange: (e) => setRow(i, { from: e.target.value }) }, timeOptions(el, false, row.from))),
              el("label", {}, "To", el("select", { id: `curfew-to-${i}`, class: "asc-input time", "aria-label": `Interval ${i + 1}: to (UTC)`, onchange: (e) => setRow(i, { to: e.target.value }) }, timeOptions(el, true, row.to)))),
            el("button", { type: "button", class: "asc-button danger", "aria-label": `Delete interval ${i + 1}`, onclick: () => setRows(s.rows.filter((_, j) => j !== i)) }, "Delete")),
          error ? el("div", { class: "asc-interval-note wrong", role: "alert" }, error) : el("div", { class: "asc-interval-note" }, rowNote(row)));
      });
      return el("div", { class: "asc-curfew" },
        items.length ? items : el("p", { class: "asc-muted" }, "No curfew: players may fight at any hour."),
        el("div", { class: "asc-actions" },
          el("button", { type: "button", class: "asc-button", onclick: () => setRows([...s.rows, { days: [true, true, true, true, true, false, false], from: "22:00", to: "07:00" }]) }, "Add interval"),
          rows.length ? el("button", { type: "button", class: "asc-button danger", onclick: () => setRows([]) }, "No curfew") : null),
        current && checked.error ? el("div", { class: "asc-curfew-error", role: "alert" }, checked.error) : null,
        weekStrip(stripBase()?.grid || null),
        el("p", { class: "asc-muted asc-strip-help" }, "Click an hour on the strip to toggle it, or drag across hours to set them all; the intervals above are rebuilt in their simplest form."),
        s.refused ? el("div", { class: "asc-curfew-error", role: "alert" }, `Not changed: ${s.refused}.`) : null);
    }

    return { load, view, wrong, pending: () => s.pending };
  }

  return { QUARTERS, WEEK, WHOLE_WEEK, gridOf, hourOf, paint, crossed, compact, editor };
})();

if (typeof module !== "undefined" && module.exports) module.exports = AscCurfew;

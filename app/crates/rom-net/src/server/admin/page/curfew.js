// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
// The curfew strip's grid and its compaction (task 194), the same rules as the launcher's
// `compact` (rom-app launcher/curfew.rs) and checked against the same table
// (rom-app launcher/curfew_cases.txt) by rom-net's tests. A grid is the week's 672 quarter
// hours, Monday 00:00 first, 1 under curfew; the server's `strip` reads into one.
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

  return { QUARTERS, WEEK, WHOLE_WEEK, gridOf, hourOf, paint, crossed, compact };
})();

if (typeof module !== "undefined" && module.exports) module.exports = AscCurfew;

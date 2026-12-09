# Task 236: Computer players play the ascended game

Owner, chat 2026-12-09 (the ascended design, `app/docs/ascended-play.md`); computer players must
play it: choose a side and an avatar, guard the avatar, use their powers toward their win, use
stellarators. Design: section 5.

Crate: `rom-ai` only (orders through the one way in).

## Read first

`AGENTS.md`; `app/docs/ascended-play.md`; `app/docs/computer-player.md`;
`rom-ai/src/ascension.rs`; tasks 232–235's merged code.

## Change

As in section 5 of the design: side (evil when facing defeat, good when nothing is left to
gain), the strongest land unit as avatar, the avatar guarded near its spawn, powers used as
cooldowns allow on the targets nearest the win, stellarators used when the ground path is long;
the descent rule only while no power is usable.

## Done when

Gate green; `ai-match` runs where computers ascend on each side, twice with equal hashes; the
duel and the fight matrix unchanged unless explained; a report of how fast each side wins on a
universe map.

Owner, chat 2026-12-09; issue #236. After task 235.

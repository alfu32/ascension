# Task 263: Open admission and listing for open worlds (no keys needed)

Owner, chat 2026-12-30 (issue #260): "access needs to be different though, i have no way of communicating
access keys to potential players. we need to think about that."

Owner's choice (2026-12-31): **open, listed**. There is no key. The world appears in the
launcher's server list and anyone may take a free slot. The seat token saved on the player's
computer identifies them when they come back. The admin can kick and ban, there are limits per
network address, and an optional password keeps a world private.

Runs after task 260 (shares `rom-net` and `rom-app`).

## Read first

- `app/docs/network.md`: "Keys and seats", the protocol table (`Hello`, `Refused` reasons), the
  admin page (task 187), and "Open worlds (task 260)".
- `app/docs/server-fleet.md`: the public server list (`GET /s/`) and the launcher's Join list
  (task 190).
- `crates/rom-net/src/server/` (admission, rate limits, `server.db`), `crates/rom-net/src/server/
  admin/`, `crates/rom-app/src/launcher/` (Join form, server list), `crates/rom-fleet`.

## Change

1. **Admission modes.** A server option `--admission key|open|password`. The default is `key`
   for every match except open worlds, where it is `open`. The admin page, the "Run a server"
   form, the integrated host and the fleet's new-match options offer it, and it is saved with the
   match.
   - `key`: as today (one-time keys).
   - `open`: a `Hello` with no key and no token may take a free slot (the seat pick, as in
     drop-in). It gets a seat token as today, and the token rejoins or reclaims.
   - `password`: like `open`, but `Hello` carries a password the operator set
     (`--password-file`, or `ROM_JOIN_PASSWORD`). The server stores only a digest, compares it in
     constant time, and rate-limits as for the admin page.
2. **Abuse limits** (all server options with defaults, shown on the admin page):
   - at most **2 active slots per network address** (`--slots-per-address 2`). The address is
     taken from the proxy's `X-Forwarded-For` only when the request comes from a trusted proxy:
     `--trust-proxy` or loopback;
   - the existing `Hello` rate limit per address;
   - names: 1–24 characters, printable, trimmed. A name equal to another active player's name, or
     to "server", "admin" or "host" (case ignored), is refused with a reason;
   - **kick** (end the session; the slot stays theirs and is played as away) and **ban**
     (withdraw the seat token, eject, and refuse the address and the token from then on, with an
     optional reason and duration) from the admin page, the server console (`kick N`, `ban N
     [hours] [reason]`, `bans`, `unban …`), the server window and the fleet's instance page. Bans
     are kept in `server.db`. A banned player's slot is freed as if vacated (task 260's rule: the
     domain stays idle until someone takes it).
3. **Listing.** `/status` shows `admission`, `open_world`, free slots and active players. The
   fleet's `/s/` list and the launcher's Join list show open worlds first, with a **Join**
   button that needs no key: the seat pick follows, and with `password`, a password box. The
   Join form still takes an address typed by hand. No key field appears for `open` servers.
4. **Privacy.** Store addresses only for bans and the per-address count, as digests with a salt
   kept in `server.db` (a lookup works; the address is not readable). Add a line to the site's
   privacy text (`site/`) saying an open server keeps a salted digest of a player's network
   address while they play, and for as long as a ban lasts.
5. **The network document.** Replace "Keys keep strangers out; this is for games among people who
   invite each other" with the three modes, and add the protocol changes (`Hello.password`,
   refusal reasons: `banned`, `too many slots from your address`, `name taken`, `name not
   allowed`, `wrong password`).

## Crates

`rom-net` (admission, limits, bans, `/status`, admin page), `rom-cli` (`rom serve` options and
console commands), `rom-app` (Join list, keyless join, password box, server window, host form),
`rom-fleet` (options, listing, instance page), and `site/` (one privacy line).

## Done when

The gate is green. In-process tests: an open server admits a client without a key, which
then rejoins with its token. A third connection from one address is refused with the reason. A
banned token and address are refused, and the ban survives a server restart (`--resume`). A
password server refuses a wrong password and admits the right one. A `key` server still refuses a
keyless `Hello`. Screenshots (launcher window only): the Join list with an open world, and the
password box.

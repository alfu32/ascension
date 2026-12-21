# Launcher

## The game's look, presets and scripts (task 112)

The launcher, the lobby and the server window draw everything through one module,
`rom-app/src/style.rs`: the HUD's palette and bundled bold face (`docs/hud.md`, "Style"), and
its vector chrome rasterised with resvg as the HUD atlas does, cut into nine slices so corners
keep their shape and edges stretch. Panels are the HUD's gold bevel round navy, the main
button a gold plate, other buttons dark slots, a chosen option glows cyan (the HUD's active
tab), yes/no settings are switches, counts are steppers (− value +). The launcher's own frame
pieces are built with the HUD generator's helpers by `assets/launcher/generate.py`
(`--check` verifies them). The window opens at 1280 × 800 and can be resized; screens scroll
when the window is smaller than their content.

**Home.** The emblem, one large **Play** button and the chosen match under it (**Change …**
opens it in the Play form; **Continue** loads the newest save), then the match tiles: a capture
of the game, an icon, a name and one line each. Click a tile to choose it, double-click to play
it at once. **Host a game**, **Join a game**, **Run a server**, **Advanced …** and **Quit** sit
on one plain row beneath. **Import …** and **Export …** read and write a presets file.

**Presets.** The bundled tiles are `assets/launcher/presets.json`: Quick match (Planet, one
opponent), Classic (Cluster, three), Galactic war (Quadrant, seven), Start in space (Cluster,
the Spacefaring Age, with that age's rich-start script), Sandbox (the last age, everything
researched, plenty of all, no opponents), Peaceful build (no opponents), Big battle (the
200-against-200 script, one opponent) and Watch the computers (four computers on one planet,
you watch). Every bundled preset's computers play at **easiest** (owner, task 183), and so do
the forms' unless the person chooses another difficulty, and those of the advanced launcher's
Play and Play on one planet workflows; a person's own saved presets keep theirs. The command
line's default stays `balanced:moderate`.

**Slow games (task 183, owner 2026-11-29).** Five more tiles host a match (`"mode": "host"`:
Play on the home screen starts **Host a game**, Change … opens that form): two people (you and
one remote player) and two balanced computers at easiest on a Cluster, the first age, game
speed 100; a dropped person pauses the match for 300 s, then a computer holds the seat; autosave
every 5 minutes. Each is named with its estimated length, as the server's presets are, and its
line repeats it:

| Tile | Gathering | Research speed |
| --- | --- | --- |
| Long evening - about 3.5 h | 50 % | 50 % |
| All day - about 8 h | 25 % | 25 % |
| Weekend - about 15 h | 10 % | 10 % |
| Three days - about 3 days | 2 % | 5 % |
| Week - about 6 days | 1 % | 1 % |

The length is the game time one `balanced:moderate` computer alone takes to reach the last age
at that pace (`docs/database.md`, the calibration table; measured in task 183, which named the
tiles from it). 1 % gathering at 5 % research speed takes about as long as at 1 %, gathering
being the brake, so it has no tile of its own. Play keeps the person's own race
and name. A preset sets only the forms' match fields; the Play form's **Save as preset** adds
the person's own tile (kept in `launcher.json` under `play_presets`; × removes it). The file
format, for export, import and the bundled set alike:

```json
{ "format": "rise-of-man presets 1",
  "presets": [
    { "name": "Classic", "line": "A cluster of stars, three opponents.",
      "icon": "tab_political", "picture": "tiles/classic",
      "fields": { "style": "map.many_worlds", "opponents": "3", "difficulty": "easiest" } } ] }
```

`fields` may hold `style`, `opponents`, `difficulty`, `placement`, `city_area` (`on` or `off`,
task 158), `gather_rate` and `research_speed` (percent, tasks 159, 166 and 183), `seed`, `speed`,
`age` (an ordinal), `script` (a bundled script's name, or a file) and `watch`, and for a hosted
or served match `remote`, `humans`, `computers`, `drop`, `wait` (seconds) and `autosave`
(minutes); anything else is refused. `mode` is optional: `play` (the default), `host` or
`serve`, the form the tile starts.
`icon` names a HUD icon (`assets/hud/icons/`), `picture` a launcher capture (`tiles/<name>`,
`maps/<style key>`); an imported preset without one shows a generic picture. Import skips a
preset whose name is already a tile.

**Scripts.** `--script <file>` is public: a setup script (`rom-app/src/script.rs`; its setup
lines such as `grant-age`, `research-all`, `grant` are read by `rom_match::ScriptSetup`). The
Play, Host and Run a server forms and the advanced Game group offer **Start script**: none, a
bundled script, or **Open file …**; the launcher shows the script's title and line (its first
two comment lines). The bundled scripts are `assets/scripts/*.txt`, embedded in the game; the
launcher writes them to `scripts/` beside `launcher.json` and passes that path. Bundled: Rich
start (resources only), Rich start in each age 0–13 (that age, its research done, plenty of
every resource), All research of your age, Big battle (task 95's 200 against 200; needs a
second player) and Fleet clash (task 69's forty starships; needs a second player). In a network
match the host's or server's script text travels in the match setup (`MatchSetup.script`) and
every machine applies its setup lines (they favour player one, the first seat); its timed
lines (camera, clicks) run on the host's game only.

**Forms.** One header, the side (race cards, then the nation: a row of choices, or a dropdown
for a race with many), opponents (stepper) and difficulty (choices), **Teams** (task 195: a row
per seat, You, the remote players and the computers, in player order, each *None*, the default,
or *Team 1* to *Team 4*, with the team's colour band; in Run a server the seats; `--teams
1,2,-,2`, the advanced Game group's field of the same name; `docs/network.md`, "Teams"), for Host
the network
(remote players stepper, port, what happens when a player drops, how many seconds the match
waits for them and the autosave minutes; task 183), and the map: picture cards
of the six map styles with a line each from the rules (systems, share of the galaxy), start
placement, seed, speed, **City area** (task 158: *Limits building*, the default, or *Anywhere in
the borders*; `--city-area on|off`, the advanced Game group's switch of the same name),
**Cooperative building** (task 192: *Off*, the default, or *In allies' territory*;
`--cooperative-building on|off`, the advanced Game group's field of the same name; every edition
since the owner made the gameplay features free, `docs/editions.md`; `docs/network.md`,
"Cooperative building"),
**Team switching** (task 196: *Allowed*, the default, or *Teams fixed*; `--team-switching
on|off`, the advanced Game group's field of the same name; `docs/network.md`, "Switching teams
during a match"),
**Gathering rate** and **Research speed** (task 159: 100, 50, 25, 10, 5 or 2 % of every income
from the world; task 166: 1000, 500, 200, 100, 50, 25, 20, 10 or 5 % of the normal research
speed, lower being slower; task 183 added 1 % to both; `--gather-rate`, `--research-speed`, the advanced Game group's fields
of the same names), **Game speed %** (task 186: 25, 50, 100, 150, 200 or 300 % of the normal
20 ticks a second, a row of choices in Play, Host and Run a server alike; a speed set in the
advanced launcher, which takes 1 to 10 000, shows after them, chosen),
starting age and start script. Under the side (the shorter column), **Curfew, UTC** (task 184: hours without
attacks between players; `--curfew "<roster>"`; `docs/network.md`, "Curfew") is an editor of
intervals (task 186), one row each: seven day toggles with the quick picks *Every day*,
*Weekdays* and *Weekend*, **From** and **To** in UTC (typed as `HH:MM`, or moved a quarter hour
by − and +; a To not later than From runs past midnight and the row says until when, "until Tue
07:00"), and **Delete**. **Add interval** adds a row; any number of rows may share a day. A week
strip under the rows (seven days of 24 hours) shades the curfew as the parsed roster plays it,
intervals joined and crossing midnight; the heading line gives the hours a week. The strip is an
editor too (task 194): a click on an hour toggles it, and a drag sets every hour it crosses to the
opposite of the hour where it began; an hour that a quarter-hour edge cuts is half shaded and
toggles as a whole hour (it goes under curfew), while the rows keep the quarter hours. After each
toggle the rows are rebuilt in their simplest form from the week's quarter hours
(`launcher/curfew.rs`, `compact`): adjacent hours join, an interval reaching midnight runs on into
the next day's interval from 00:00 when together they last less than a day (Sunday into Monday
too), intervals with the same From and To share one row with their days, and the rows go by the
first day they name, then From; rows with a problem stay after them as they were. A toggle that
would put the whole week under curfew is refused with the game's reason. The admin page and the
fleet console share one editor that follows the same rules (`curfew.js`, served by both), checked against one table of cases
(`launcher/curfew_cases.txt`). A row that
cannot be valid (no day, From equal to To, a time that is not `HH:MM`) says why under it, and a
roster that covers the whole week is refused; either keeps the final button off with its reason.
The rows are kept as the roster text, one entry per row (`mon 08:00-10:00; mon
20:00-23:00; sat,sun 22:00-07:00`), so presets and saved forms keep working and an old roster
reads back into rows; an entry that cannot be read as a row stays in the text, shown with its
reason and a Delete. The advanced Game group keeps the plain text field. Back is plain, the
final button gold; the reason it is off stays beside it.

**Advanced.** The workflows are a carousel of picture cards (Play, Play on one planet, Demo,
Model gallery, One model, Bench). "Play (single planet)" became Play on the Planet style: one
planet in a universe; `--single-planet` (an isolated sphere with no space) still parses for
scripts and tests but the launcher no longer starts it. The launcher always starts a universe
match with the chosen style (or reviews models): `--sphere`, `--single-planet` and
`--universe` are gone from the form; the style row is the map picture cards. `--map-size` stays;
it sizes flat maps only, which a universe match does not use. The option groups are tabs with
HUD icons; **…** at the end of the tab row opens the menu of the person's saved forms (name,
Save, Reset to defaults). Short lists are rows of choices, on/off options switches.

**Pictures.** `assets/launcher/capture.sh` remakes every picture with the game's screenshot
mode (`--no-hud`, self-ending runs, one at a time under a 6 GB cap) and ImageMagick crops:
the backdrop, a card per map style (`maps/<style key>.jpg`) and the tiles (`tiles/*.jpg`),
about 270 KB in all.

Test hooks (environment): `ROM_LAUNCHER_TOUR=<file>` plays a tour of visible steps (task 198, `docs/demo-movie.md`), `ROM_WINDOW_AT=x,y` and `ROM_WINDOW_SIZE=WxH` place the windows;
`ROM_LAUNCHER_SCREEN=simple|play|host|join|server|advanced`;
`ROM_LAUNCHER_START=1` presses the form's final button after two seconds, or Play on the home
screen; `ROM_LAUNCHER_PRESET=<name>` chooses a tile and puts it in the forms;
`ROM_LAUNCHER_MENU=1` opens the advanced menu; `ROM_LAUNCHER_GROUP=<n>` opens a group;
`ROM_LAUNCHER_SIZE=1920x1080` opens the window at that size.

## Buy me a coffee (task 249)

Every launcher page shows a yellow "Buy me a coffee" pill (cup icon, dark text, the launcher's
own font) at the top right, as close as the window allows to the desktop's own title-bar
buttons (a program cannot draw inside that bar). A click opens a dialog with the owner's QR
picture (`assets/launcher/coffee-qr.png`, 300 px), the caption and the link
`https://buymeacoffee.com/alfu32`, which opens in the default browser. Escape, Close or a click
outside shut it. The button is not in the match HUD or the server window. When the program runs
with a Windows package identity (the Microsoft Store MSIX; policy 10.8.2 on donations;
`launcher/coffee.rs`, `packaged()` asks `GetCurrentPackageFullName`), the same button opens the
Store tips instead (task 250), or is hidden while no tip has a Store ID (`coffee::offer`).

**Store tips (task 250).** The tip add-ons are listed in `assets/launcher/store-tips.json`
(format `ascension store tips 1`; per tip its Partner Center Store ID `storeId`, its `label` and
its `icon`, a launcher picture from `assets/launcher/tips/`). A tip with an empty `storeId` is
not shown. The pop-up shows one tile per tip with the price the Store gives for the player's
market (`GetStoreProductsAsync`; no price is written in the file). A click opens Microsoft's own
purchase dialog (`StoreContext.RequestPurchaseAsync`, owned by the launcher window through
`IInitializeWithWindow`); afterwards the pop-up says thank you, or in plain words that the
purchase was cancelled, the Store could not be reached or the purchase did not go through. A
bought tip is reported fulfilled at once (`ReportConsumableFulfillmentAsync`: quantity 1 for a
developer-managed consumable, the remaining balance for a Store-managed one), so it can be
bought again; a purchase the Store still holds open is fulfilled on the next try. The tips
unlock nothing. The Store calls are in `launcher/store.rs` (Windows only); the file, the
decision and the messages in `launcher/tips.rs`. Every other build keeps Buy Me a Coffee.

## Music and the mixer (task 133)

The launcher plays the main score, quietly: the main title, then each age's main theme and its
whole interlude in age order, and back to the title, without end (the owner's choice;
`docs/music.md`, "In the game"); it fades out while a game it started runs and begins again from
the title afterwards. The **Music** switch on the home row (and **Launcher music** at the end of
the advanced Sound group) turns it off; it is kept in `launcher.json` as `launcher_music`. The
Sound group's volumes are sliders, one per category of the mixer (Master, Music, Units, Buildings,
Environment, Announcements; `docs/sound.md`), applied to the launcher's own sounds at once and
given to every game. A game's menu changes them too and writes them back to `launcher.json`; the
open launcher takes them when that game ends. A `launcher.json` from before task 133 keeps its
old effects, voice and ambience values as the categories they stand for.

## The simple launcher (task 87)

(Task 112 replaced the four large choices with the Play button and match tiles above; the
forms below are unchanged in what they start.) The window opened on four large choices and
**Advanced …**:

| Choice | Starts | Form |
| --- | --- | --- |
| Play | a standalone game | your race or nation, computer opponents (0–7) and their difficulty, map style (Planet, Solar, Cluster, Sector, Quadrant, Galaxy), seed (blank = random), speed (task 186) |
| Host a game | standalone with a server: you play, others join | the Play fields, remote players (1–7), port (7400), when a player drops, speed, Joining: Lobby or Drop-in (task 238) |
| Join a game | a client | server address (`http://` or `https://`), key, your name; **Rejoin** when a seat token is remembered for that address |
| Run a server | a server, no game window | listen address, port, human seats, computer seats, difficulty, map style, seed, speed, when a player drops, autosave minutes, Joining: Lobby or Drop-in (task 238) |

Every form has **Back** (Escape), a final button that Enter presses, and **Open in
Advanced …**, which loads the options the form stands for into the advanced launcher.
The final button stays off until every field is valid (a URL that is not http or https, a port
outside 1–65535, an empty key, more than eight players). All four start their game (Host,
Join and Run a server since task 88: `app/docs/network.md`, "Playing over the network"). The
simple forms start universe matches; flat and single-planet options live in Advanced only.

Each form fills the advanced `Form` (and so the same `Options` as the command line, one
source of truth); `simple.rs` has the mapping and its tests. The forms' values are remembered
in `launcher.json` under `simple`; seat tokens under `tokens`, by server address as typed: the
game writes one when it joins with a key, and the open launcher picks it up for **Rejoin**. A blank seed becomes a random one when the game starts, so the command line shows it.

| Form | Options it gives (besides `--universe --style --seed --speed`) |
| --- | --- |
| Play | `--players N+1 --ai p:d,… [--factions race,…]` |
| Host | `--players 1+R+N --ai … --host PORT --remote-players R --bind 0.0.0.0 --on-disconnect P [--drop-in]` |
| Join | `--connect URL --key K [--name N]`; Rejoin: `--connect URL --token T [--name N]` |
| Run a server | `--serve --players H+C --ai … --host PORT --bind ADDR --remote-players H --on-disconnect P --autosave-minutes M [--drop-in]` |

The network options (task 87) are `--host <port>` (with `--serve`: the server's port),
`--remote-players N` (1–8), `--connect <url>`, `--key`, `--token`, `--name`, `--serve`,
`--bind <address>` (default 127.0.0.1), `--on-disconnect pause-then-computer|idle|computer`,
`--wait-seconds` (default 120) and `--autosave-minutes` (same as `--autosave`). They parse and
round-trip through the settings file and the advanced launcher's **Network** group. With
`--host` the game opens a lobby and hosts; with `--connect` it opens a lobby and joins; with
`--serve` it opens the server window instead of a game (task 88).

Screenshot and scripted-run hooks (environment, for tests): `ROM_LAUNCHER_SCREEN=simple|play|
host|join|server|advanced` opens that screen; `ROM_LAUNCHER_START=1` presses the form's final
button after two seconds; `ROM_LAUNCHER_APPEND="--bench 6"` adds arguments to that start.

# Advanced launcher

From `app/`, `env -u WAYLAND_DISPLAY cargo run -p rom-app` opens the launcher.
The release binary opens it with no arguments or with `--launcher`. All existing
argument-based game, gallery, screenshot, manifest and benchmark invocations
continue to run directly. `--run` explicitly starts a game with default options;
the launcher emits this routing marker when every setting is at its default.

The six workflows at the top (since task 112 a carousel) fill the form for a
universe, the Planet style, a demo, a model gallery, one model, or a ten-second
benchmark. Every field remains
editable. Reset to defaults restores the command-line defaults (including a flat
map), while retaining named presets. Save up to twelve custom presets by name;
saving an existing name replaces it, and its adjacent × button removes it.

The tabs expose all 55 game options, including the script path. Each row
shows its flag, help and default. Blank optional fields leave the option unset.
Dropdowns offer rules-derived styles, age names, factions, terrain names, entities
and composed model ids. The adjacent text fields also allow custom values; for
window size, choose a preset or enter `widthxheight`. Choose factions selects a
mix in click order; the comma-separated field can reorder or repeat factions.
A faction list sets the player count, as it does on the command line. The
terrain selectors and distance field compose `--look-at`; its text field also
accepts the complete terrain expression. Random changes only the map seed.

The fixed bottom panel shows both the same-executable command and the Cargo
release command, with separate Copy buttons. Only options differing from the
form defaults are emitted, with shell quoting for paths and other values that
need it. `env -u WAYLAND_DISPLAY` keeps both commands on the validated X11 path.
The existing parser validates every edit; an error appears beside Launch game,
which stays disabled until the form is valid. Content keys and paths are resolved
by the child game just as in a direct command-line invocation.

Launch game uses `std::env::current_exe()` with separate arguments, without
passing the command through a shell. Games run independently and inherit the
launcher's terminal for output and its working directory for relative paths.
The launcher stays open, displays each process id and polls for its exit code.
Closing the launcher leaves running games open. Game options such as screenshot,
bench and manifest retain their existing exit behavior and precedence.

Every form edit and preset change saves JSON to
`$XDG_CONFIG_HOME/rise-of-man/launcher.json`, or
`~/.config/rise-of-man/launcher.json` when XDG_CONFIG_HOME is unset, empty or
relative. Unknown fields are ignored; missing fields use defaults. Read or write
errors appear in the launcher. Writes use a temporary file and rename. The JSON
contains `form` and `presets` objects, with flag names (without `--`) as keys and
strings as values, including `"true"` / `"false"` for toggles.

## Saved games

The **Saved games** tab lists every save in the save folder (`docs/database.md`, "The
save menus"), newest first: name, kind, age, game time, map and seed, date. **Load** starts a
game process with `--load <file>`, paused, keeping the form's window options (size, scale,
HUD). A save made with other rules shows the reason and its Load button is off. **Continue**
beside Launch loads the newest save this game can read.

## Visual verification

Build before opening a window:

```sh
cargo build --release --locked -p rom-app
env -u WAYLAND_DISPLAY target/release/rise-of-man --launcher --after 20
```

In launcher mode only, `--after` ends the launcher after that many seconds; the
form's screenshot delay remains separate. While it is open, capture the display
with `import -window root target/launcher.png`.

An opt-in smoke mode fills the One model preset from the rules, adds
`--screenshot target/from-launcher.png --after 3`, then invokes the same Launch
handler as the button after two seconds. Use an isolated configuration directory:

```sh
env -u WAYLAND_DISPLAY XDG_CONFIG_HOME=/tmp/rom-launcher-smoke \
  ROM_LAUNCHER_SMOKE=1 target/release/rise-of-man --launcher --after 20
```

The child command, pid and exit status are logged to the terminal. No window
manipulation tools are used. The launcher creates no raylib objects; all game
rendering remains in the spawned game's render thread.

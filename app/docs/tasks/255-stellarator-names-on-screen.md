# Task 255: stellarator names above the gate and in the address book

Owner, issue #252 (2026-12-21): "The stellarator addresses have to have readable names (solar
system - planet code). That name will also be clearly displayed above the gate the same way we
display city names."

Task 254 (merged in 0.214.0) gave every stellarator a name in rom-sim. This task shows it.
Owner, 2026-12-21: go ahead without waiting for approvals.

## Read first

- `AGENTS.md`: hard rules. No window tools; captures only through the game's own window.
- `app/docs/ascended-play.md`, section 4: the stellarator, its addresses, the dial pad and the
  address book.
- rom-sim, `stellarator.rs`, the reads from task 254:
  - `World::stellarator_name(ring) -> Option<String>`: for example "Asellus Australis I", or
    "Asellus Australis I 2";
  - `World::stellarator_names_at(address) -> Vec<(EntityId, String)>`;
  - `World::stellarator_book(player)`, the address book as `(address, system id)` pairs;
  - `World::stellarator_address(ring)`.
- How city names are drawn above cities: the label's look, the zoom range it shows at, and its
  fading. Find it in rom-render and rom-app (search the city label code).
- The dial pad and the address book pages in rom-app (`selection.rs`, `ascension_view.rs`).

## Change (rom-app and rom-render)

1. **The label.**
   - Every stellarator shows its name above the gate, with its address after it:
     "Asellus Australis I · 7T9".
   - Use the same style, zoom range and fading as a city name. It belongs to no one, so it
     takes the neutral colour.
   - Every player sees every label (stellarators belong to nobody), except where fog hides
     the gate, as fog hides cities.
2. **The address book.**
   - Each entry's button keeps "Dial XYZ", and its second line or tooltip shows the names of
     the stellarators at that address, for example "Asellus Australis I, Asellus Australis I 2".
     This replaces the system's name alone.
   - The page label and the dial pad stay as they are.
3. **Messages.**
   - The event lines about stellarators name the stellarator, not only the address:
     "Stellarator placed: Asellus Australis I (7T9)", and the same for "dialed", "link open",
     "no answer" and "closed".
   - Use the name of the ring involved.
4. **Docs.** `app/docs/ascended-play.md`, section 4 ("What players see"), and `app/docs/hud.md`
   if labels are listed there.

## Tests and pictures

- Unit tests for the label text and for the book entry text.
- Pictures through the game's own window, saved in `app/docs/img/255-*.png`:
  - a placed stellarator with its label, close up and at a city-label zoom;
  - two on one planet ("… I" and "… I 2");
  - the address book page with names.
  The task 235 scripts `app/docs/tasks/235-*-script.txt` reach a stellarator state.
- The full release gate from `app/`. No other build runs at the same time on the shared build
  folder.

## Scope

rom-app and rom-render, their tests and the docs. No rom-sim change. If a read is missing, stop
and report it.

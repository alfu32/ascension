# Task 192: Cooperative building in an ally's territory (the rule; HD switches it on)

The owner, GitHub issue #195 ("Cooperative", 2026-11-30, verbatim): "Another feature is to let
citizens build in foreign territory from own player's funds, but with the twist that the
buildings that they build belong to the player that owns the territory or the city. This will
help players. Well, this would support players helping each other. These features are premium
and should only be active in the premium version."

Owner's answers, 2026-11-30:
- **(a):** the rule is in every build, but only an HD host can switch it on for a match, and free
  players can join such matches.
- "computers dont cooperate, no need to change their behaviour".

See `app/docs/editions.md`.

## The rule

- **The setup option** `cooperative_building`, off by default. It travels in the match setup,
  the lobby, saves and the report like the other options. Check the save table's CHECK
  constraints and the save format.
- **Where.** While it is on, a player's builders may place and build constructions in the
  territory of an **ally**: a player in the same team or allied by diplomacy. They may not build
  in an enemy's or a neutral player's territory, where walls or useless buildings could be
  forced on someone. If the game has no alliances beyond teams, use teams and say so.
- **Who pays and who owns.**
  - The builder's player pays the price from their own stock.
  - The construction and the finished building belong to the territory's owner (the player
    owning the city whose area or territory holds the site).
  - Both players' builders may work on it.
- **Limits.** Every ordinary placement rule applies as if the territory's owner had placed the
  building: the city area, terrain, footprint, spacing, the age and research they have, and
  their limits per city. A building the territory's owner cannot have is refused, with the
  reason.
- **Population, upkeep and score** count for the owner.
- **Computer players** do not use it. Their behaviour is unchanged, and they are not assumed to
  accept it.
- **Determinism (hard rule 1):** integers only, id order, orders only.

## Where

- `rom-sim`: the rule, ownership on placement, and the payment from the builder's player.
- `rom-match`: the setup option.
- `rom-net`: the lobby and protocol carry the option.
- `rom-save`: if the format changes.
- `rom-app`: the setup forms show the switch only when built with the `hd` feature. Add the
  feature to `rom-app`'s `Cargo.toml`, on by default; the free release is built without it.
  Showing the option as on in the lobby and report needs no feature: free players see that the
  match uses it.

Another agent works in `rom-app` (task 190, the launcher's public server list). Keep the
`rom-app` part small: the `hd` feature and one switch in the setup forms.

## Done when

- **The gate** from `app/` is green: fmt, clippy `-D warnings`, workspace tests. Also run
  `cargo build -p rom-app --no-default-features` (plus any features the app needs) and check the
  free build compiles and its forms show no switch.
- **Hashes:** playthrough and ascension unchanged (the option is off).
- **Determinism:**
  - a scenario with the option on, where an ally builds in another's city, run twice, gives the
    same hash;
  - a save and load mid-construction keeps it.
- **Tests:**
  - an ally builds in a friend's territory: the friend owns the result, and the builder paid;
  - building in an enemy's or a neutral player's territory is refused;
  - a building the owner cannot have is refused;
  - with the option off, everything is as before.
- **Screenshot** `docs/img/192-*.png`, opened with Read: a building raised by an ally, in the
  friend's colours.
- Report as AGENTS.md says.

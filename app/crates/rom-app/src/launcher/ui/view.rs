// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The launcher's screens drawn in the game's look (task 112): home, the four forms and the
//! advanced launcher. Every piece comes from `crate::style`.

use std::path::PathBuf;
use std::rc::Rc;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, ClipboardItem, Context, InteractiveElement, IntoElement, MouseButton,
    MouseMoveEvent, ParentElement, ScrollHandle, SharedString, StatefulInteractiveElement, Styled,
    Window, div, px, relative, rgb, rgba,
};
use gpui_component::input::Input;
use gpui_component::select::Select;
use gpui_component::slider::Slider;
use gpui_component::{Sizable, StyledExt};

use super::super::curfew::{self, End};
use super::super::form::{
    CONTROLS, Form, GROUPS, MODELS_GROUP, PRESETS, SAVES_GROUP, SOUND_GROUP, commands, hidden,
    preset,
};
use super::super::models;
use super::super::presets::Preset;
use super::super::scripts;
use super::super::servers;
use super::super::simple::{self, Mode, Simple};
use super::{Launcher, SEGMENTS, Screen};
use crate::style::{self, Look};

/// The week strip's shade of curfew hours: the HUD's cyan, half seen.
const CURFEW_SHADE: u32 = 0x3fd0ff99;
/// The half shade of an hour that a quarter-hour edge cuts (task 194).
const CURFEW_PART: u32 = 0x3fd0ff38;
/// An hour of the strip under the pointer.
const CURFEW_HOVER: u32 = 0xe8c98a40;

/// What a choice does when picked: the launcher, the chosen key, the window.
type Pick = Rc<dyn Fn(&mut Launcher, &str, &mut Window, &mut Context<Launcher>)>;

/// How the advanced launcher edits one option.
enum Editor {
    /// A flag without a value: a switch.
    Switch,
    /// `on` or `off`: a switch.
    OnOff,
    /// A short list: a row of choices; `custom` keeps a text field for other values.
    Row { custom: bool },
    /// A text field, with a dropdown when the list is long.
    Text,
}

/// The element id of the teams field's row of a seat (task 195), one for each seat a match may
/// have (task 262), made once.
fn seat_id(seat: usize) -> &'static str {
    static IDS: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    let ids = IDS.get_or_init(|| {
        (1..=rom_match::MAX_SEATS)
            .map(|n| &*Box::leak(format!("team-seat-{n}").into_boxed_str()))
            .collect()
    });
    ids[seat.min(ids.len() - 1)]
}

impl Launcher {
    /// `element`, ringed in cyan while a tour highlights `key` (task 198); the ring takes no
    /// room.
    fn lit(&self, key: &str, element: AnyElement) -> AnyElement {
        if self.highlight.as_deref() != Some(key) {
            return element;
        }
        div()
            .m(px(-4.))
            .p(px(2.))
            .border_2()
            .border_color(rgb(style::CYAN))
            .rounded(px(8.))
            .bg(rgba(0x3fd0ff1c))
            .child(element)
            .into_any_element()
    }

    /// A row of choices, `current` glowing; picking one calls `pick`.
    fn segmented(
        &self,
        id: &'static str,
        items: Vec<(String, String)>,
        current: &str,
        pick: Pick,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut row = style::choices();
        for (index, (key, text)) in items.into_iter().enumerate() {
            let pick = pick.clone();
            let chosen = key == current;
            row = row
                .child(style::choice((id, index), text, chosen).on_click(
                    cx.listener(move |this, _, window, cx| pick(this, &key, window, cx)),
                ));
        }
        self.lit(id, row.into_any_element())
    }

    /// A count between − and +, kept within its bounds.
    fn stepper(&self, key: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let (low, high) = Simple::bounds(key).unwrap_or((0, 0));
        let value = self.config.simple.get(key).trim().parse::<u32>().ok();
        let less = value.is_none_or(|v| v > low);
        let more = value.is_none_or(|v| v < high);
        let stepper = style::stepper(
            style::small_button((key, 0usize), "−", less).when(less, |b| {
                b.on_click(cx.listener(move |this, _, _, cx| this.simple_step(key, -1, cx)))
            }),
            SharedString::from(value.map_or("?".to_owned(), |v| v.to_string())),
            style::small_button((key, 1usize), "+", more).when(more, |b| {
                b.on_click(cx.listener(move |this, _, _, cx| this.simple_step(key, 1, cx)))
            }),
        );
        self.lit(key, stepper.into_any_element())
    }

    fn text_input(&self, key: &'static str, width: Option<f32>) -> AnyElement {
        let input = Input::new(&self.simple_inputs[key]);
        let element = match width {
            Some(w) => div().w(px(w)).child(input).into_any_element(),
            None => div().w_full().child(input).into_any_element(),
        };
        self.lit(key, element)
    }

    /// Race cards: the default mix and each race with its count of nations.
    fn race_cards(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.config.simple.get("race").to_owned();
        let at = self
            .catalog
            .races
            .iter()
            .position(|r| r.nations.iter().any(|n| n.key == current));
        let mut row =
            div().flex().gap(px(8.)).child(
                div().flex_1().min_w_0().child(
                    style::option_card(
                        ("race", 0usize),
                        "Any",
                        "The default mix",
                        current.is_empty(),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.choose_nation(String::new(), window, cx)
                    })),
                ),
            );
        for (index, race) in self.catalog.races.iter().enumerate() {
            let first = race
                .nations
                .first()
                .map(|n| n.key.clone())
                .unwrap_or_default();
            let line = match race.nations.len() {
                1 => "1 nation".to_owned(),
                n => format!("{n} nations"),
            };
            row = row.child(
                div().flex_1().min_w_0().child(
                    style::option_card(
                        ("race", index + 1),
                        race.name.clone(),
                        line,
                        at == Some(index),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if at != Some(index) {
                            this.choose_nation(first.clone(), window, cx);
                        }
                    })),
                ),
            );
        }
        self.lit("race", row.into_any_element())
    }

    /// The nation of the chosen race: a row of choices, or a dropdown when it has many.
    fn nation_chooser(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let current = self.config.simple.get("race").to_owned();
        let race = self
            .catalog
            .races
            .iter()
            .find(|r| r.nations.iter().any(|n| n.key == current))?;
        if race.nations.len() > SEGMENTS {
            let select = self.nation_selects.get(&race.key)?;
            return Some(
                div()
                    .w(px(300.))
                    .child(Select::new(select))
                    .into_any_element(),
            );
        }
        let items = race
            .nations
            .iter()
            .map(|n| (n.key.clone(), n.label.clone()))
            .collect();
        Some(self.segmented(
            "nation",
            items,
            &current,
            Rc::new(|this, key, window, cx| this.choose_nation(key.to_owned(), window, cx)),
            cx,
        ))
    }

    fn difficulty(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.config.simple.get("difficulty") {
            "" => crate::computer::DEFAULT_SPEC.1.to_owned(),
            chosen => chosen.to_owned(),
        };
        let items = self
            .catalog
            .difficulties
            .iter()
            .map(|c| (c.key.clone(), c.label.clone()))
            .collect();
        self.segmented(
            "difficulty",
            items,
            &current,
            Rc::new(|this, key, _, cx| this.simple_change("difficulty", key.to_owned(), cx)),
            cx,
        )
    }

    fn placement(&self, cx: &mut Context<Self>) -> AnyElement {
        let default = self.catalog.placement_default.clone();
        let current = match self.config.simple.get("placement") {
            "" => default.clone(),
            chosen => chosen.to_owned(),
        };
        let items = self.catalog.lists["start-placement"]
            .iter()
            .map(|c| (c.key.clone(), c.label.clone()))
            .collect();
        self.segmented(
            "placement",
            items,
            &current,
            Rc::new(move |this, key, _, cx| {
                // The rules' default is left off the command line.
                let value = if key == default { "" } else { key };
                this.simple_change("placement", value.to_owned(), cx)
            }),
            cx,
        )
    }

    /// Whether the city area limits building (task 158).
    fn city_area_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.config.simple.get("city_area") {
            "off" => "off",
            _ => "on",
        };
        let sentence = if current == "on" {
            "Buildings of a city stand inside its area, the ring that grows with them."
        } else {
            "Buildings may stand anywhere in your borders; the city area still grows."
        };
        let items = vec![
            ("on".to_owned(), "Limits building".to_owned()),
            ("off".to_owned(), "Anywhere in the borders".to_owned()),
        ];
        style::field(
            "City area",
            Some(sentence.into()),
            self.segmented(
                "city-area",
                items,
                current,
                Rc::new(|this, key, _, cx| this.simple_change("city_area", key.to_owned(), cx)),
                cx,
            ),
        )
        .into_any_element()
    }

    /// When a player is out of the match (task 221): conquest by default, capital hold or
    /// sudden death for short matches; the sentence says what the rule chosen means.
    fn elimination_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.config.simple.get("elimination") {
            "capital" => "capital",
            "sudden_death" => "sudden_death",
            _ => "conquest",
        };
        let sentence = match current {
            "capital" => {
                "A player is out when an enemy holds its capital long enough. For short matches."
            }
            "sudden_death" => "A player is out as soon as an enemy takes its capital.",
            _ => {
                "A player is out when its last city and unit are gone. A lost capital passes to its largest city, and the loss slows its income and research for a while."
            }
        };
        let items = vec![
            ("conquest".to_owned(), "Conquest".to_owned()),
            ("capital".to_owned(), "Capital hold".to_owned()),
            ("sudden_death".to_owned(), "Sudden death".to_owned()),
        ];
        style::field(
            "Elimination",
            Some(sentence.into()),
            self.segmented(
                "elimination",
                items,
                current,
                Rc::new(|this, key, _, cx| this.simple_change("elimination", key.to_owned(), cx)),
                cx,
            ),
        )
        .into_any_element()
    }

    /// Whether builders may build in an ally's territory, for the ally (task 192); every edition
    /// offers it (docs/editions.md).
    fn cooperative_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.config.simple.get("cooperative_building") {
            "on" => "on",
            _ => "off",
        };
        let sentence = if current == "on" {
            "Builders may build in an ally's territory, from their own stock, for the ally."
        } else {
            "Everyone builds only in their own territory."
        };
        let items = vec![
            ("off".to_owned(), "Off".to_owned()),
            ("on".to_owned(), "In allies' territory".to_owned()),
        ];
        style::field(
            "Cooperative building",
            Some(sentence.into()),
            self.segmented(
                "cooperative-building",
                items,
                current,
                Rc::new(|this, key, _, cx| {
                    this.simple_change("cooperative_building", key.to_owned(), cx)
                }),
                cx,
            ),
        )
        .into_any_element()
    }

    /// Whether players may switch teams during the match (task 196); every edition offers it.
    fn team_switching_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.config.simple.get("team_switching") {
            "off" => "off",
            _ => "on",
        };
        let sentence = if current == "on" {
            "During the match a player may ask to join another team, and leave its own."
        } else {
            "Everyone keeps the team the match starts with."
        };
        let items = vec![
            ("on".to_owned(), "Allowed".to_owned()),
            ("off".to_owned(), "Teams fixed".to_owned()),
        ];
        style::field(
            "Team switching",
            Some(sentence.into()),
            self.segmented(
                "team-switching",
                items,
                current,
                Rc::new(|this, key, _, cx| {
                    this.simple_change("team_switching", key.to_owned(), cx)
                }),
                cx,
            ),
        )
        .into_any_element()
    }

    /// The seats of the match the form starts, in player order (task 195): their names as the
    /// teams field shows them.
    fn seat_names(&self, mode: Mode) -> Vec<String> {
        let count = |key: &str| {
            let (low, high) = Simple::bounds(key).unwrap_or((0, 0));
            self.config
                .simple
                .get(key)
                .trim()
                .parse::<u32>()
                .unwrap_or(low)
                .clamp(low, high)
        };
        let (people, computers) = match mode {
            Mode::Play => (1, count("opponents")),
            Mode::Host => (1 + count("remote"), count("opponents")),
            Mode::Serve => (count("humans"), count("computers")),
            Mode::Join => (0, 0),
        };
        let mut names = Vec::new();
        for n in 0..people {
            names.push(match (mode, n) {
                (Mode::Serve, n) => format!("Seat {}", n + 1),
                (_, 0) => "You".to_owned(),
                (_, n) => format!("Remote player {n}"),
            });
        }
        names.extend((1..=computers).map(|n| format!("Computer {n}")));
        names.truncate(rom_match::MAX_SEATS as usize);
        names
    }

    /// A team for every seat, the computers included (task 195): none (a team of one) or a
    /// team from 1 to 4, a row of choices each.
    fn teams_field(&self, mode: Mode, cx: &mut Context<Self>) -> AnyElement {
        let names = self.seat_names(mode);
        let mut rows = div().flex().flex_col().gap(px(6.));
        for (seat, name) in names.iter().enumerate() {
            let current = self.config.simple.seat_team(seat).to_string();
            let items = std::iter::once(("0".to_owned(), "None".to_owned()))
                .chain((1..=rom_match::MAX_TEAMS).map(|t| (t.to_string(), format!("Team {t}"))))
                .collect();
            let pick: Pick = Rc::new(move |this, key, _, cx| {
                let mut simple = this.config.simple.clone();
                simple.set_seat_team(seat, key.parse().unwrap_or(0));
                let teams = simple.get("teams").to_owned();
                this.simple_change("teams", teams, cx)
            });
            let team = self.config.simple.seat_team(seat);
            rows = rows.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .w(px(4.))
                            .h(px(26.))
                            .flex_shrink_0()
                            .bg(rgb(style::team_colour(team))),
                    )
                    .child(
                        div()
                            .w(px(130.))
                            .flex_shrink_0()
                            .text_size(px(12.))
                            .child(SharedString::from(name.clone())),
                    )
                    .child(self.segmented(seat_id(seat), items, &current, pick, cx)),
            );
        }
        style::field(
            "Teams",
            Some(
                "Teammates share vision, do not harm each other, pass each other's borders and \
                 win together. None: on your own."
                    .into(),
            ),
            rows,
        )
        .into_any_element()
    }

    /// The economy's pace (tasks 159, 166, 183): gathering rate and research speed, one above
    /// the other.
    fn pace_fields(&self, cx: &mut Context<Self>) -> AnyElement {
        let segmented = |this: &Self,
                         field: &'static str,
                         values: &[u32],
                         cx: &mut Context<Self>|
         -> AnyElement {
            let current = match this.config.simple.get(field).trim() {
                "" => "100".to_owned(),
                chosen => chosen.to_owned(),
            };
            // Bare numbers, the percent sign in the field's name: ten research speeds fit one
            // row (tasks 166, 183).
            let items = values
                .iter()
                .map(|pct| (pct.to_string(), pct.to_string()))
                .collect();
            this.segmented(
                field,
                items,
                &current,
                Rc::new(move |this, key, _, cx| this.simple_change(field, key.to_owned(), cx)),
                cx,
            )
        };
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(style::field(
                "Gathering rate %",
                Some("Of every income from the world. Units keep their speed.".into()),
                segmented(self, "gather_rate", &rom_sim::EconomyPace::GATHER_RATES, cx),
            ))
            .child(style::field(
                "Research speed %",
                Some("Of every research, age advances too. Prices stay.".into()),
                segmented(
                    self,
                    "research_speed",
                    &rom_sim::EconomyPace::RESEARCH_SPEEDS,
                    cx,
                ),
            ))
            .into_any_element()
    }

    fn drop_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.config.simple.get("drop").to_owned();
        let items = simple::drop_choices()
            .iter()
            .map(|(key, short, _)| ((*key).to_owned(), (*short).to_owned()))
            .collect();
        let sentence = simple::drop_choices()
            .iter()
            .find(|(key, _, _)| *key == current)
            .map(|(_, _, long)| *long)
            .unwrap_or("");
        style::field(
            "When a player drops",
            Some(sentence.into()),
            self.segmented(
                "drop",
                items,
                &current,
                Rc::new(|this, key, _, cx| this.simple_change("drop", key.to_owned(), cx)),
                cx,
            ),
        )
        .into_any_element()
    }

    /// A hosted or served match's lobby, or none (task 238): a drop-in match starts at once and
    /// people take free seats at any moment.
    fn drop_in_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.config.simple.get("drop_in") {
            "on" => "on",
            "open" => "open",
            _ => "off",
        };
        let sentence = match current {
            "on" => {
                "No lobby: the match starts at once, computers play the free seats and people take \
                 them at any moment. A taken seat stays taken."
            }
            // Task 260.
            "open" => {
                "An open world: it starts at once and never ends. A free slot holds nothing until \
                 someone takes it; nothing plays an away person's side; a defeated person is sent \
                 away and the slot offered again."
            }
            _ => "People gather in the lobby; the match starts when all are ready.",
        };
        let items = vec![
            ("off".to_owned(), "Lobby".to_owned()),
            ("on".to_owned(), "Drop-in".to_owned()),
            ("open".to_owned(), "Open world".to_owned()),
        ];
        style::field(
            "Joining",
            Some(sentence.into()),
            self.segmented(
                "drop-in",
                items,
                current,
                Rc::new(|this, key, _, cx| this.simple_change("drop_in", key.to_owned(), cx)),
                cx,
            ),
        )
        .into_any_element()
    }

    /// How a hosted or served match admits people without a key (task 263), and for a password
    /// match the password box.
    fn admission_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.config.simple.get("admission").to_owned();
        let choices = super::super::simple::admission_choices();
        let sentence = choices
            .iter()
            .find(|(key, _, _)| *key == current)
            .map_or("", |(_, _, sentence)| sentence);
        let items = choices
            .iter()
            .map(|(key, label, _)| ((*key).to_owned(), (*label).to_owned()))
            .collect();
        let mut column = div().flex().flex_col().gap(px(12.)).child(style::field(
            "Admission",
            Some(sentence.to_owned().into()),
            self.segmented(
                "admission",
                items,
                &current,
                Rc::new(|this, key, _, cx| this.simple_change("admission", key.to_owned(), cx)),
                cx,
            ),
        ));
        if current == "password" {
            column = column.child(style::field(
                "Password",
                Some("6 characters or more; tell it to your players. It is not saved.".into()),
                self.text_input("password", Some(320.)),
            ));
        }
        column.into_any_element()
    }

    /// A hosted or served match's wait for a dropped player and its autosave interval (task
    /// 183), side by side.
    fn network_times(&self) -> AnyElement {
        div()
            .flex()
            .gap(px(28.))
            .child(style::field(
                "Wait, seconds",
                Some("For a dropped player.".into()),
                self.text_input("wait", Some(110.)),
            ))
            .child(style::field(
                "Autosave",
                Some("Game minutes; 0 is off.".into()),
                self.text_input("autosave", Some(110.)),
            ))
            .into_any_element()
    }

    /// The map styles as picture cards, three to a row.
    fn map_cards(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = self.config.simple.get("style").to_owned();
        let mut grid = div().flex().flex_col().gap(px(12.));
        for (row_index, row) in self.catalog.styles.chunks(3).enumerate() {
            let mut line = div().flex().gap(px(12.));
            for (index, card) in row.iter().enumerate() {
                let key = card.key.clone();
                line = line.child(
                    div().flex_1().min_w_0().child(
                        style::card(
                            ("map-style", row_index * 3 + index),
                            Some(&format!("maps/{}", card.key)),
                            None,
                            card.name.clone(),
                            card.line.clone(),
                            card.key == current,
                            70.,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.simple_change("style", key.clone(), cx)
                        })),
                    ),
                );
            }
            for _ in row.len()..3 {
                line = line.child(div().flex_1());
            }
            grid = grid.child(line);
        }
        self.lit("style", grid.into_any_element())
    }

    /// The forms' setup: starting age and a script (bundled, or a file of the person's).
    fn setup_fields(&self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.config.simple.get("script").to_owned();
        let about = if chosen.is_empty() {
            Ok(None)
        } else {
            scripts::describe(&self.path, &chosen).map(Some)
        };
        let note = match &about {
            Ok(Some(about)) => style::hint(about.line.clone()),
            Ok(None) => style::hint("No script: the match starts as the rules set it."),
            Err(error) => style::status(error.clone(), true),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .items_start()
                    .child(
                        self.lit(
                            "age",
                            style::field(
                                "Starting age",
                                None,
                                div()
                                    .w(px(190.))
                                    .children(self.age_select.as_ref().map(Select::new)),
                            )
                            .into_any_element(),
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            self.lit(
                                "script",
                                style::field(
                                    "Start script",
                                    None,
                                    div()
                                        .flex()
                                        .gap(px(8.))
                                        .child(
                                            div().flex_1().min_w_0().children(
                                                self.script_select.as_ref().map(Select::new),
                                            ),
                                        )
                                        .child(
                                            style::button(
                                                "script-file",
                                                "Open file …",
                                                Look::Plain,
                                                true,
                                            )
                                            .on_click(
                                                cx.listener(|this, _, window, cx| {
                                                    this.pick_script(window, cx)
                                                }),
                                            ),
                                        ),
                                )
                                .into_any_element(),
                            ),
                        ),
                    ),
            )
            .child(note)
            .into_any_element()
    }

    /// The game speed (task 186): a row of choices like the pace rows. A speed set elsewhere
    /// (the advanced launcher, an older form) is shown after them, chosen.
    fn speed_field(&self, cx: &mut Context<Self>) -> AnyElement {
        let current = match self.config.simple.get("speed").trim() {
            "" => "100".to_owned(),
            chosen => chosen.to_owned(),
        };
        let mut items: Vec<(String, String)> = simple::SPEEDS
            .iter()
            .map(|pct| (pct.to_string(), pct.to_string()))
            .collect();
        if !items.iter().any(|(key, _)| *key == current)
            && current
                .parse::<u32>()
                .is_ok_and(|pct| (1..=10_000).contains(&pct))
        {
            items.push((current.clone(), current.clone()));
        }
        style::field(
            "Game speed %",
            Some("Of the normal pace, 20 game ticks a second.".into()),
            self.segmented(
                "speed",
                items,
                &current,
                Rc::new(|this, key, _, cx| this.simple_change("speed", key.to_owned(), cx)),
                cx,
            ),
        )
        .into_any_element()
    }

    /// One end of a curfew row: − , the time as typed, +.
    fn curfew_time(&self, index: usize, end: End, cx: &mut Context<Self>) -> AnyElement {
        let slot = usize::from(end == End::To);
        let id = index * 4 + slot * 2;
        let Some(input) = self.curfew_inputs.get(index).map(|f| f[slot].clone()) else {
            return div().into_any_element();
        };
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(style::label(if end == End::From { "From" } else { "To" }).mr(px(2.)))
            .child(
                style::small_button(("curfew-time", id), "−", true).on_click(cx.listener(
                    move |this, _, window, cx| this.curfew_step(index, end, false, window, cx),
                )),
            )
            .child(div().w(px(74.)).child(Input::new(&input)))
            .child(
                style::small_button(("curfew-time", id + 1), "+", true).on_click(cx.listener(
                    move |this, _, window, cx| this.curfew_step(index, end, true, window, cx),
                )),
            )
            .into_any_element()
    }

    /// One row of the curfew editor: the days with the quick picks, From and To, delete; under
    /// it the row's note or what is wrong with it.
    fn curfew_row(&self, index: usize, row: &curfew::Row, cx: &mut Context<Self>) -> AnyElement {
        let mut days = style::choices();
        for (day, name) in curfew::DAY_NAMES.iter().enumerate() {
            days = days.child(
                style::choice(("curfew-day", index * 7 + day), *name, row.days[day])
                    .on_click(cx.listener(move |this, _, _, cx| this.curfew_day(index, day, cx))),
            );
        }
        let mut picks = style::choices();
        for (k, pick) in curfew::Pick::ALL.into_iter().enumerate() {
            picks = picks.child(
                style::choice(("curfew-pick", index * 3 + k), pick.label(), row.is(pick))
                    .on_click(cx.listener(move |this, _, _, cx| this.curfew_pick(index, pick, cx))),
            );
        }
        let note = match (row.problem(), row.crossing()) {
            (Some(problem), _) => Some(style::status(
                format!("Row {}: {problem}.", index + 1),
                true,
            )),
            (None, Some(crossing)) => Some(style::hint(crossing)),
            (None, None) => None,
        };
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .pb(px(7.))
            .border_b_1()
            .border_color(rgb(style::LINE))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(days)
                    .child(picks),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(18.))
                    .child(self.curfew_time(index, End::From, cx))
                    .child(self.curfew_time(index, End::To, cx))
                    .child(div().flex_1())
                    .child(
                        style::button(("curfew-delete", index), "Delete", Look::Plain, true)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.curfew_delete(index, window, cx)
                            })),
                    ),
            )
            .children(note)
            .into_any_element()
    }

    /// The week strip: seven days of 24 hours, the curfew shaded as the match will play it.
    /// Each hour is a cell (task 194): a click toggles it, a drag sets every hour it crosses;
    /// an hour cut by a quarter-hour edge is half shaded.
    fn curfew_week(
        week: &[Vec<(u32, u32)>; 7],
        grid: &curfew::Grid,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let fraction = |minutes: u32| relative(minutes as f32 / curfew::DAY as f32);
        let mut hours = div().relative().flex_1().h(px(13.));
        for hour in (0..=24).step_by(3) {
            hours = hours.child(
                div()
                    .absolute()
                    .top_0()
                    .left(fraction(hour * 60))
                    .ml(px(if hour == 24 {
                        -16.
                    } else if hour == 0 {
                        0.
                    } else {
                        -8.
                    }))
                    .text_size(px(10.))
                    .text_color(rgb(style::MUTED))
                    .child(format!("{hour:02}")),
            );
        }
        let mut strip = div().flex().flex_col().gap(px(2.)).child(
            div()
                .flex()
                .gap(px(8.))
                .child(div().w(px(34.)).flex_shrink_0())
                .child(hours),
        );
        for (day, spans) in week.iter().enumerate() {
            let mut track = div()
                .relative()
                .flex_1()
                .h(px(13.))
                .bg(rgb(style::SLOT))
                .border_1()
                .border_color(rgb(style::LINE));
            for hour in 1..24 {
                track = track.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(fraction(hour * 60))
                        .w(px(1.))
                        .bg(rgb(if hour % 6 == 0 {
                            style::GOLD_M
                        } else {
                            style::LINE
                        })),
                );
            }
            for (from, to) in spans {
                track = track.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(fraction(*from))
                        .w(fraction(to - from))
                        .bg(rgba(CURFEW_SHADE)),
                );
            }
            let mut cells = div().absolute().inset_0().flex();
            for hour in 0..24 {
                let part = curfew::hour_of(grid, day, hour) == curfew::Hour::Part;
                cells = cells.child(
                    div()
                        .flex_1()
                        .h_full()
                        .cursor_pointer()
                        .when(part, |cell| cell.bg(rgba(CURFEW_PART)))
                        .hover(|cell| cell.bg(rgba(CURFEW_HOVER)))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                this.curfew_press(day, hour, window, cx)
                            }),
                        )
                        .on_mouse_move(cx.listener(
                            move |this, event: &MouseMoveEvent, window, cx| {
                                let held = event.pressed_button == Some(MouseButton::Left);
                                this.curfew_hover(day, hour, held, window, cx)
                            },
                        )),
                );
            }
            track = track.child(cells);
            strip = strip.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .w(px(34.))
                            .flex_shrink_0()
                            .text_size(px(11.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(rgb(style::TEXT))
                            .child(curfew::DAY_NAMES[day]),
                    )
                    .child(track),
            );
        }
        strip
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.curfew_release()),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.curfew_release()),
            )
            .into_any_element()
    }

    /// The curfew editor (task 186): a list of intervals, "Add interval" and the week strip,
    /// written to the roster text the forms keep.
    fn curfew_editor(&self, cx: &mut Context<Self>) -> AnyElement {
        let text = self.config.simple.get("curfew").trim().to_owned();
        let checked = curfew::check(&text);
        // The heading line: what a curfew is and, when the roster is good, its hours a week.
        let summary = match &checked {
            Ok(roster) if !roster.is_empty() => {
                let minutes = curfew::weekly_minutes(&curfew::week(roster));
                let (h, m) = (minutes / 60, minutes % 60);
                if m == 0 {
                    format!("No attacks between players; {h} h a week.")
                } else {
                    format!("No attacks between players; {h} h {m} min a week.")
                }
            }
            _ if self.curfew_rows.is_empty() && self.curfew_unread.is_empty() => {
                "No attacks between players. No intervals: no curfew.".to_owned()
            }
            _ => "No attacks between players.".to_owned(),
        };
        let mut column = div().flex().flex_col().gap(px(8.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(style::heading("Curfew, UTC").flex_shrink_0())
                .child(style::hint(summary).flex_1().min_w_0())
                .child(
                    style::button("curfew-add", "Add interval", Look::Framed, true)
                        .on_click(cx.listener(|this, _, window, cx| this.curfew_add(window, cx))),
                ),
        );
        for (index, row) in self.curfew_rows.iter().enumerate() {
            column = column.child(self.curfew_row(index, row, cx));
        }
        for (index, entry) in self.curfew_unread.iter().enumerate() {
            let problem = rom_match::Roster::parse(entry)
                .err()
                .map_or_else(|| "it cannot be read".to_owned(), |e| e.problem);
            column = column.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(style::status(format!("\"{entry}\": {problem}."), true)),
                    )
                    .child(
                        style::button(("curfew-unread", index), "Delete", Look::Plain, true)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.curfew_drop_unread(index, cx)
                            })),
                    ),
            );
        }
        // A roster refused as a whole (it covers the whole week); a bad row says so itself.
        if let Err(error) = &checked
            && self.curfew_rows.iter().all(|row| row.problem().is_none())
            && self.curfew_unread.is_empty()
        {
            column = column.child(style::status(format!("Curfew: {error}."), true));
        }
        // While a row is wrong, the strip shows the rows that are right.
        let week = match &checked {
            Ok(roster) => curfew::week(roster),
            Err(_) => curfew::valid_roster(&self.curfew_rows)
                .map(|roster| curfew::week(&roster))
                .unwrap_or_default(),
        };
        let grid = curfew::grid_of(&self.curfew_rows);
        column = column
            .child(Self::curfew_week(&week, &grid, cx))
            .child(style::hint(
                "Click an hour on the strip to toggle it, or drag across hours to set them all; \
                 the intervals above are rebuilt in their simplest form.",
            ));
        if let Some(reason) = &self.curfew_refused {
            column = column.child(style::status(format!("Not changed: {reason}."), true));
        }
        column.into_any_element()
    }

    /// The map section shared by Play, Host and Run a server.
    fn map_section(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .child(style::heading("The map"))
            .child(self.map_cards(cx))
            .child(
                div()
                    .flex()
                    .gap(px(16.))
                    .child(style::field("Placement", None, self.placement(cx)))
                    .child(style::field(
                        "Seed",
                        None,
                        self.text_input("seed", Some(150.)),
                    )),
            )
            .child(self.city_area_field(cx))
            .child(self.elimination_field(cx))
            .child(self.cooperative_field(cx))
            .child(self.team_switching_field(cx))
            .child(self.pace_fields(cx))
            .child(self.speed_field(cx))
            .child(style::heading("Setup"))
            .child(self.setup_fields(cx))
            .into_any_element()
    }

    /// The side section of a form: who plays.
    fn side_section(&self, mode: Mode, cx: &mut Context<Self>) -> AnyElement {
        let mut column = div().flex().flex_col().gap(px(14.));
        let difficulty = |this: &Self, cx: &mut Context<Self>| {
            style::field(
                "Difficulty",
                Some("How hard the computer players play.".into()),
                this.difficulty(cx),
            )
        };
        match mode {
            Mode::Play | Mode::Host => {
                column = column
                    .child(style::heading("Your side"))
                    .child(self.race_cards(cx));
                if let Some(nation) = self.nation_chooser(cx) {
                    column = column.child(style::field("Nation", None, nation));
                }
                column = column
                    .child(style::heading("Opponents"))
                    .child(style::field(
                        "Computer opponents",
                        Some("With none, you are alone on the map.".into()),
                        self.stepper("opponents", cx),
                    ))
                    .child(difficulty(self, cx))
                    .child(self.teams_field(mode, cx));
                if mode == Mode::Host {
                    column = column
                        .child(style::heading("Network"))
                        .child(
                            div()
                                .flex()
                                .gap(px(20.))
                                .child(style::field(
                                    "Remote players",
                                    Some("People on other computers.".into()),
                                    self.stepper("remote", cx),
                                ))
                                .child(style::field(
                                    "Port",
                                    Some("Usually 7400.".into()),
                                    self.text_input("port", Some(110.)),
                                )),
                        )
                        .child(self.drop_field(cx))
                        .child(self.network_times())
                        .child(self.drop_in_field(cx))
                        .child(self.admission_field(cx));
                }
            }
            Mode::Serve => {
                column = column
                    .child(style::heading("The server"))
                    .child(
                        div()
                            .flex()
                            .gap(px(20.))
                            .child(style::field(
                                "Listen address",
                                Some("0.0.0.0 lets the network in.".into()),
                                self.text_input("bind", Some(220.)),
                            ))
                            .child(style::field(
                                "Port",
                                None,
                                self.text_input("port", Some(110.)),
                            )),
                    )
                    .child(style::heading("Seats"))
                    .child(
                        div()
                            .flex()
                            .gap(px(28.))
                            .child(style::field(
                                "Human seats",
                                Some("People on other computers.".into()),
                                self.stepper("humans", cx),
                            ))
                            .child(style::field(
                                "Computer seats",
                                Some("At most 8 in all.".into()),
                                self.stepper("computers", cx),
                            )),
                    )
                    .child(difficulty(self, cx))
                    .child(self.teams_field(mode, cx))
                    .child(self.drop_field(cx))
                    .child(self.network_times())
                    .child(self.drop_in_field(cx))
                    .child(self.admission_field(cx));
            }
            Mode::Join => {
                // Task 263: a listed server that needs no key hides the key field; one with a
                // password shows the password box; an address typed by hand shows both.
                let chosen = self.chosen_server().map(|row| row.admission);
                let key = chosen.as_deref().is_none_or(|a| a == "key");
                let password = chosen.as_deref().is_none_or(|a| a == "password");
                column = column
                    .child(self.public_servers(cx))
                    .child(style::heading("The server"))
                    .child(style::field(
                        "Server address",
                        Some("Starts with http:// or https://, as the host gave it.".into()),
                        self.text_input("url", None),
                    ))
                    .when(key, |column| {
                        column.child(style::field(
                            "Key",
                            Some(if chosen.is_some() {
                                "The key the host gave you.".into()
                            } else {
                                "The key the host gave you; blank for an open server.".into()
                            }),
                            self.text_input("key", None),
                        ))
                    })
                    .when(password, |column| {
                        column.child(style::field(
                            "Password",
                            Some(if chosen.is_some() {
                                "This server asks for a password. It is not saved.".into()
                            } else {
                                "Only for a server that asks for one. It is not saved.".into()
                            }),
                            self.text_input("password", Some(320.)),
                        ))
                    })
                    .child(style::field(
                        "Your name",
                        Some(if key {
                            "What the other players see.".into()
                        } else {
                            "What the other players see: 1 to 24 characters.".into()
                        }),
                        self.text_input("name", Some(320.)),
                    ));
            }
        }
        column.into_any_element()
    }

    /// The Join form's public servers (task 190): the host's list, each joinable one a card
    /// that fills the address; one on another version greyed, with the reason.
    fn public_servers(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut list = div().flex().flex_col().gap(px(6.));
        match &self.servers {
            _ if self.servers_loading => {
                list = list.child(style::hint("Asking the host for its public servers …"));
            }
            None => {}
            Some((_, Err(error))) => {
                list = list.child(style::status(
                    format!("The list could not be read: {error}"),
                    true,
                ));
            }
            Some((host, Ok(found))) => {
                let rows = servers::rows(host, found, rom_net::VERSION);
                if rows.is_empty() {
                    list = list.child(style::hint("No public server runs on this host now."));
                }
                let current = self.config.simple.get("url").trim().to_owned();
                for (index, row) in rows.into_iter().enumerate() {
                    let chosen = row.refusal.is_none() && row.address == current;
                    let line = match &row.refusal {
                        Some(why) => format!("{} · cannot join: {why}", row.line),
                        None => format!("{} · {}", row.line, row.address),
                    };
                    list = list.child(match row.refusal {
                        // Greyed and inert: no hover outline, no click.
                        Some(_) => div()
                            .relative()
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap(px(2.))
                            .min_h(px(52.))
                            .px(px(12.))
                            .py(px(8.))
                            .opacity(0.5)
                            .child(style::frame("cell"))
                            .child(
                                div()
                                    .relative()
                                    .text_size(px(13.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(rgb(style::MUTED))
                                    .child(SharedString::from(row.title.to_uppercase())),
                            )
                            .child(
                                div()
                                    .relative()
                                    .text_size(px(11.))
                                    .text_color(rgb(style::MUTED))
                                    .child(line),
                            )
                            .into_any_element(),
                        // Task 263: one that needs no key has a Join button beside its card.
                        None if row.keyless() => {
                            let (address, join) = (row.address.clone(), row.address);
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(
                                    div().flex_1().min_w_0().child(
                                        style::option_card(
                                            ("server", index),
                                            row.title,
                                            line,
                                            chosen,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                this.choose_server(address.clone(), window, cx)
                                            }),
                                        ),
                                    ),
                                )
                                .child(
                                    style::button(("server-join", index), "Join", Look::Gold, true)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.join_server(join.clone(), window, cx)
                                        })),
                                )
                                .into_any_element()
                        }
                        None => {
                            let address = row.address;
                            style::option_card(("server", index), row.title, line, chosen)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.choose_server(address.clone(), window, cx)
                                }))
                                .into_any_element()
                        }
                    });
                }
            }
        }
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(style::heading("Public servers"))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(style::field(
                        "Host",
                        Some("Where the list comes from; the official host by default.".into()),
                        self.text_input("servers_host", None),
                    )))
                    .child(
                        style::button(
                            "servers-refresh",
                            "Refresh",
                            Look::Plain,
                            !self.servers_loading,
                        )
                        .when(!self.servers_loading, |b| {
                            b.on_click(cx.listener(|this, _, _, cx| this.load_servers(cx)))
                        }),
                    ),
            )
            .child(list)
            .into_any_element()
    }

    /// The last message and the started processes.
    fn status_lines(&self) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .children(
                self.message
                    .iter()
                    .map(|message| style::status(message.clone(), true)),
            )
            .children(
                self.processes
                    .iter()
                    .map(|p| style::hint(format!("Started PID {} · {}", p.child.id(), p.status))),
            )
            .into_any_element()
    }

    /// A screen over the backdrop, its content centred and scrolling when the window is small.
    fn screen(id: &'static str, content: impl IntoElement) -> AnyElement {
        Self::screen_tracked(id, content, None)
    }

    /// [`Self::screen`] whose scrolling `handle` follows and moves (a tour scrolls the forms).
    fn screen_tracked(
        id: &'static str,
        content: impl IntoElement,
        handle: Option<&ScrollHandle>,
    ) -> AnyElement {
        style::ground()
            .child(style::backdrop())
            .child(
                div()
                    .id(id)
                    .absolute()
                    .size_full()
                    .overflow_y_scroll()
                    .when_some(handle, |scroll, handle| scroll.track_scroll(handle))
                    .child(
                        div()
                            .min_h_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .p(px(20.))
                            .child(content),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .bottom(px(8.))
                    .right(px(14.))
                    .child(style::version()),
            )
            .into_any_element()
    }

    /// The preset tiles: the game's and the person's own, four to a row; the chosen one glows.
    fn preset_tiles(&self, cx: &mut Context<Self>) -> AnyElement {
        let tiles: Vec<(Preset, bool)> = self
            .bundled
            .iter()
            .map(|p| (p.clone(), false))
            .chain(self.config.play_presets.iter().map(|p| (p.clone(), true)))
            .collect();
        let mut grid = div().flex().flex_col().gap(px(14.));
        for (row_index, row) in tiles.chunks(4).enumerate() {
            let mut line = div().flex().gap(px(14.));
            for (index, (preset, own)) in row.iter().enumerate() {
                let id = row_index * 4 + index;
                let name = preset.name.clone();
                let picture = if preset.picture.is_empty() {
                    "tiles/custom"
                } else {
                    preset.picture.as_str()
                };
                let mut tile = div().relative().flex_1().min_w_0().child(
                    style::card(
                        ("preset-tile", id),
                        Some(picture),
                        Some(if preset.icon.is_empty() {
                            "flag"
                        } else {
                            preset.icon.as_str()
                        }),
                        preset.name.clone(),
                        preset.line.clone(),
                        preset.name == self.config.chosen,
                        104.,
                    )
                    .on_click(cx.listener(
                        move |this, event: &gpui::ClickEvent, _, cx| {
                            this.choose_preset(name.clone(), cx);
                            if event.click_count() > 1 {
                                this.play_chosen(cx);
                            }
                        },
                    )),
                );
                if *own {
                    let name = preset.name.clone();
                    tile = tile.child(div().absolute().top(px(6.)).right(px(6.)).child(
                        style::small_button(("remove-tile", id), "×", true).on_click(
                            cx.listener(move |this, _, _, cx| this.remove_play_preset(&name, cx)),
                        ),
                    ));
                }
                line = line.child(tile);
            }
            for _ in row.len()..4 {
                line = line.child(div().flex_1());
            }
            grid = grid.child(line);
        }
        grid.into_any_element()
    }

    /// The launcher's own music switch (task 133), remembered in its settings.
    fn music_switch(&self, id: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let on = self.config.launcher_music;
        style::toggle(id, on, "Music")
            .on_click(cx.listener(move |this, _, _, cx| {
                this.config.launcher_music = !on;
                this.save();
                cx.notify();
            }))
            .into_any_element()
    }

    /// The Sound group's last row: the launcher's music switch.
    fn launcher_music_row(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .py(px(10.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .w(px(190.))
                            .flex_shrink_0()
                            .text_size(px(13.))
                            .text_color(rgb(style::GOLD))
                            .child("Launcher music"),
                    )
                    .child(self.music_switch("advanced-music", cx)),
            )
            .child(div().pl(px(204.)).child(style::hint(
                "The main title, then each age's theme and interlude in age order, round and round, \
                 while the launcher is open and no game runs. Not a game option: the launcher \
                 keeps it.",
            )))
            .into_any_element()
    }

    pub(super) fn render_home(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let chosen = self.find_preset(&self.config.chosen);
        let hero = style::hero(250.).child(
            div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .gap(px(36.))
                .px(px(36.))
                .child(style::emblem(320.))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .relative()
                        .p(px(18.))
                        .child(style::frame("panel"))
                        .child(
                            style::play_button("play", "Play", chosen.is_some())
                                .on_click(cx.listener(|this, _, _, cx| this.play_chosen(cx))),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .w(px(260.))
                                .child(style::heading(
                                    chosen.as_ref().map_or(String::new(), |p| p.name.clone()),
                                ))
                                .child(style::hint(
                                    chosen.as_ref().map_or(String::new(), |p| p.line.clone()),
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(10.))
                                .child(
                                    style::button("customise", "Change …", Look::Framed, true)
                                        .on_click(cx.listener(|this, _, window, cx| {
                                            this.customise(window, cx)
                                        })),
                                )
                                .child(
                                    style::button("home-continue", "Continue", Look::Framed, true)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.continue_latest(cx)),
                                        ),
                                ),
                        ),
                ),
        );
        let mut others = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(10.));
        for mode in [Mode::Host, Mode::Join, Mode::Serve] {
            let button = style::button(("home", mode as usize), mode.title(), Look::Plain, true)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.go(Screen::Form(mode), window, cx)),
                );
            let key = match mode {
                Mode::Host => "home-host",
                Mode::Join => "home-join",
                _ => "home-serve",
            };
            others = others.child(self.lit(key, button.into_any_element()));
        }
        others = others
            .child(div().w(px(16.)))
            .child(self.music_switch("home-music", cx))
            .child(div().w(px(8.)))
            .child(
                style::button("home-advanced", "Advanced …", Look::Plain, true).on_click(
                    cx.listener(|this, _, window, cx| this.go(Screen::Advanced, window, cx)),
                ),
            )
            .child(
                style::button("home-quit", "Quit", Look::Plain, true)
                    .on_click(cx.listener(|_, _, _, cx| cx.quit())),
            );
        let tiles = style::panel()
            .w_full()
            .gap(px(12.))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(style::heading("Choose a match"))
                    .child(style::hint(
                        "Pick a tile, then Play. Double-click plays at once.",
                    ))
                    .child(div().flex_1())
                    .child(
                        style::button("import-presets", "Import …", Look::Plain, true)
                            .on_click(cx.listener(|this, _, _, cx| this.import_presets(cx))),
                    )
                    .child(
                        style::button("export-presets", "Export …", Look::Plain, true)
                            .on_click(cx.listener(|this, _, _, cx| this.export_presets(cx))),
                    ),
            )
            .child(div().relative().child(self.preset_tiles(cx)));
        let content = div()
            .w_full()
            .max_w(px(1220.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(18.))
            .child(hero)
            .child(tiles)
            .child(others)
            .child(div().w_full().child(self.status_lines()));
        Self::screen("home", content)
    }

    pub(super) fn render_form(
        &mut self,
        mode: Mode,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if mode == Mode::Join && self.servers.is_none() && !self.servers_loading {
            self.load_servers(cx);
        }
        let check = self.simple_check(mode);
        let token = mode == Mode::Join
            && self
                .config
                .tokens
                .contains_key(self.config.simple.get("url").trim());
        let (note, wrong) = match &check {
            Err(error) => (error.clone(), true),
            Ok(_) => ("Ready".to_owned(), false),
        };
        let body = if mode == Mode::Join {
            div()
                .w(px(620.))
                .child(self.side_section(mode, cx))
                .into_any_element()
        } else {
            // The curfew editor (task 186) stands under the side, which is the shorter column.
            div()
                .flex()
                .gap(px(36.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(22.))
                        .child(self.side_section(mode, cx))
                        .child(self.curfew_editor(cx)),
                )
                .child(div().flex_1().min_w_0().child(self.map_section(cx)))
                .into_any_element()
        };
        let footer = div()
            .flex()
            .items_center()
            .gap(px(12.))
            .pt(px(16.))
            .border_t_1()
            .border_color(rgb(style::LINE))
            .child(
                style::button("form-back", "Back", Look::Plain, true)
                    .on_click(cx.listener(|this, _, window, cx| this.go(Screen::Home, window, cx))),
            )
            .child(
                style::button("form-advanced", "Open in Advanced …", Look::Plain, true).on_click(
                    cx.listener(move |this, _, window, cx| this.open_in_advanced(mode, window, cx)),
                ),
            )
            .when(mode == Mode::Play, |footer| {
                footer
                    .child(
                        div()
                            .w(px(160.))
                            .child(Input::new(&self.play_preset_name).small()),
                    )
                    .child(
                        style::button("save-play-preset", "Save as preset", Look::Plain, true)
                            .on_click(cx.listener(|this, _, _, cx| this.save_play_preset(cx))),
                    )
            })
            .child(div().flex_1().min_w_0().child(style::status(note, wrong)))
            .when(token, |footer| {
                footer.child(
                    style::button("form-rejoin", "Rejoin", Look::Framed, true)
                        .on_click(cx.listener(|this, _, _, cx| this.rejoin(cx))),
                )
            })
            .child(
                self.lit(
                    "start",
                    style::button("form-start", mode.action(), Look::Gold, check.is_ok())
                        .when(check.is_ok(), |b| {
                            b.on_click(cx.listener(move |this, _, _, cx| this.start(mode, cx)))
                        })
                        .into_any_element(),
                ),
            );
        let panel = style::main_panel()
            .w_full()
            .max_w(px(if mode == Mode::Join { 760. } else { 1180. }))
            .gap(px(18.))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_end()
                    .gap(px(16.))
                    .child(style::title(mode.title()))
                    .child(style::hint(mode.blurb()).pb(px(3.))),
            )
            .child(div().relative().child(body))
            .child(div().relative().child(footer))
            .child(div().relative().child(self.status_lines()));
        Self::screen_tracked("form", panel, Some(&self.form_scroll))
    }
}

impl Launcher {
    /// How option `flag` is edited in the advanced launcher.
    fn editor(&self, flag: &str, toggle: bool) -> Editor {
        if toggle {
            return Editor::Switch;
        }
        match self.catalog.lists.get(flag) {
            Some(list) if list.iter().map(|c| c.key.as_str()).eq(["on", "off"]) => Editor::OnOff,
            Some(list) if list.len() <= SEGMENTS => Editor::Row {
                custom: list.iter().any(|c| c.key.contains('x')),
            },
            _ => Editor::Text,
        }
    }

    /// Sets option `index` from a choice, keeping its text field in step.
    fn set_option(
        &mut self,
        index: usize,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let flag = CONTROLS[index].flag;
        self.change(flag, value.to_owned(), cx);
        if let Some(input) = self.fields[index].input.clone() {
            input.update(cx, |input, cx| {
                input.set_value(value.to_owned(), window, cx)
            });
        }
    }

    /// One option of the advanced launcher: its flag, editor and help.
    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let control = &CONTROLS[index];
        let flag = control.flag;
        let field = &self.fields[index];
        let value = self.config.form.get(flag).to_owned();
        let default = if control.default.is_empty() {
            "automatic / off"
        } else {
            control.default
        };
        let editor: AnyElement = if let Some(slider) = self.volume_sliders.get(flag) {
            // A volume of the mixer (task 133): a slider and its value.
            let percent = value.trim().parse::<u32>().unwrap_or(100);
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(div().flex_1().min_w_0().child(Slider::new(slider)))
                .child(
                    div()
                        .w(px(56.))
                        .text_size(px(14.))
                        .text_color(rgb(if percent == 0 {
                            style::MUTED
                        } else {
                            style::GOLD
                        }))
                        .child(if percent == 0 {
                            "off".to_owned()
                        } else {
                            format!("{percent} %")
                        }),
                )
                .into_any_element()
        } else if flag == "style" {
            self.advanced_map_cards(index, &value, cx)
        } else if flag == "script" {
            self.advanced_script(index, &value, cx)
        } else {
            match self.editor(flag, control.toggle) {
                Editor::Switch => {
                    let on = value == "true";
                    style::toggle(("switch", index), on, if on { "On" } else { "Off" })
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.change(flag, (!on).to_string(), cx)
                        }))
                        .into_any_element()
                }
                Editor::OnOff => {
                    let on = value != "off";
                    style::toggle(("switch", index), on, if on { "On" } else { "Off" })
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.set_option(index, if on { "off" } else { "on" }, window, cx)
                        }))
                        .into_any_element()
                }
                Editor::Row { custom } => {
                    let mut items: Vec<(String, String)> = Vec::new();
                    if control.default.is_empty() {
                        items.push((String::new(), "Default".into()));
                    }
                    items.extend(self.catalog.lists[flag].iter().map(|c| {
                        let text = c.label.split(" · ").next().unwrap_or(&c.label);
                        (c.key.clone(), text.to_owned())
                    }));
                    let current = if value.is_empty() { "" } else { value.as_str() };
                    let row = self.segmented(
                        "option",
                        items,
                        current,
                        Rc::new(move |this, key, window, cx| {
                            this.set_option(index, key, window, cx)
                        }),
                        cx,
                    );
                    if custom {
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(10.))
                            .items_center()
                            .child(row)
                            .children(
                                field
                                    .input
                                    .as_ref()
                                    .map(|i| div().w(px(150.)).child(Input::new(i).small())),
                            )
                            .into_any_element()
                    } else {
                        row
                    }
                }
                Editor::Text => {
                    let mut line = div().flex().items_center().gap_2().w_full().child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .children(field.input.as_ref().map(|i| Input::new(i).small())),
                    );
                    if let Some(select) = &field.select {
                        line = line.child(
                            div()
                                .w(px(280.))
                                .child(Select::new(select).small().placeholder("Choose…")),
                        );
                    }
                    if flag == "seed" {
                        line = line.child(
                            style::button("random", "Random", Look::Plain, true).on_click(
                                cx.listener(|this, _, window, cx| {
                                    let seed = Self::random_seed();
                                    let mut form = this.config.form.clone();
                                    form.set("seed", seed.to_string());
                                    this.replace(form, window, cx);
                                }),
                            ),
                        );
                    }
                    if flag == "ai" {
                        line = line.child(
                            style::button("choose-computers", "Per seat …", Look::Plain, true)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.computers_open = !this.computers_open;
                                    cx.notify();
                                })),
                        );
                    }
                    if flag == "factions" {
                        line = line.child(
                            style::button("choose-factions", "Choose …", Look::Plain, true)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.factions_open = !this.factions_open;
                                    cx.notify();
                                })),
                        );
                    }
                    line.into_any_element()
                }
            }
        };
        let mut row = div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .py(px(10.))
            .border_b_1()
            .border_color(rgb(style::LINE))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .w(px(190.))
                            .flex_shrink_0()
                            .text_size(px(13.))
                            .font_family(style::MONO)
                            .text_color(rgb(style::GOLD))
                            .child(format!("--{flag}")),
                    )
                    .child(div().flex_1().min_w_0().child(editor)),
            )
            .child(
                div()
                    .pl(px(204.))
                    .child(style::hint(format!("{}  Default: {default}", control.help))),
            );
        if flag == "factions" && self.factions_open {
            let chosen: Vec<String> = self
                .config
                .form
                .get("factions")
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            let mut list = style::choices().pl(px(204.));
            for (i, choice) in self.catalog.factions.iter().enumerate() {
                let key = choice.key.clone();
                let on = chosen.contains(&key);
                let name = choice.label.split(" · ").next().unwrap_or(&choice.label);
                list = list.child(style::choice(("faction", i), name.to_owned(), on).on_click(
                    cx.listener(move |this, _, window, cx| {
                        let mut keys = this
                            .config
                            .form
                            .get("factions")
                            .split(',')
                            .filter(|s| !s.is_empty() && *s != key)
                            .map(str::to_owned)
                            .collect::<Vec<_>>();
                        if !on {
                            keys.push(key.clone());
                        }
                        let mut form = this.config.form.clone();
                        form.set("factions", keys.join(","));
                        this.replace(form, window, cx);
                    }),
                ));
            }
            row = row.child(list);
        }
        if flag == "ai" && self.computers_open {
            row = row.child(self.computer_slots(cx));
        }
        if flag == "look-at" {
            row = row.child(
                div()
                    .pl(px(204.))
                    .flex()
                    .gap_2()
                    .children(
                        self.look_selects
                            .iter()
                            .map(|s| div().flex_1().min_w_0().child(Select::new(s).small())),
                    )
                    .child(
                        div()
                            .w(px(155.))
                            .children(self.distance.as_ref().map(|d| Input::new(d).small())),
                    ),
            );
        }
        row.into_any_element()
    }

    /// The style option as the map styles' picture cards, in one row.
    fn advanced_map_cards(&self, index: usize, value: &str, cx: &mut Context<Self>) -> AnyElement {
        let mut row = div().flex().gap(px(10.));
        for (i, card) in self.catalog.styles.iter().enumerate() {
            let key = card.key.clone();
            let chosen = card.key == value;
            row = row.child(
                div().flex_1().min_w_0().child(
                    style::card(
                        ("advanced-style", i),
                        Some(&format!("maps/{}", card.key)),
                        None,
                        card.name.clone(),
                        card.line.clone(),
                        chosen,
                        58.,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let next = if chosen { String::new() } else { key.clone() };
                        this.set_option(index, &next, window, cx)
                    })),
                ),
            );
        }
        row.into_any_element()
    }

    /// The script option: a bundled script or a file, with what it does.
    fn advanced_script(&self, index: usize, value: &str, cx: &mut Context<Self>) -> AnyElement {
        let field = &self.fields[index];
        let note = if value.is_empty() {
            style::hint("None: the match starts as the rules set it.")
        } else {
            match scripts::describe(&self.path, value) {
                Ok(about) => style::hint(format!("{} · {}", about.title, about.line)),
                Err(error) => style::status(error, true),
            }
        };
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(300.))
                            .children(field.select.as_ref().map(|s| Select::new(s).small())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .children(field.input.as_ref().map(|i| Input::new(i).small())),
                    )
                    .child(
                        style::button("advanced-script-file", "Open file …", Look::Plain, true)
                            .on_click(cx.listener(move |_, _, window, cx| {
                                let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
                                    files: true,
                                    directories: false,
                                    multiple: false,
                                    prompt: Some("Use this script".into()),
                                });
                                cx.spawn_in(window, async move |this, cx| {
                                    let picked = chosen.await;
                                    let _ = this.update_in(cx, |this, window, cx| {
                                        if let Ok(Ok(Some(paths))) = picked
                                            && let Some(path) = paths.first()
                                        {
                                            let text = path.to_string_lossy().into_owned();
                                            this.set_option(index, &text, window, cx);
                                        }
                                    });
                                })
                                .detach();
                            })),
                    ),
            )
            .child(note)
            .into_any_element()
    }

    /// One line per computer seat: its profile and its difficulty as rows of choices.
    fn computer_slots(&self, cx: &mut Context<Self>) -> AnyElement {
        let form = &self.config.form;
        let mut list = div().flex().flex_col().gap(px(8.)).pl(px(204.));
        for slot in 0..form.computer_slots() {
            let (profile, difficulty) = form.computer(slot);
            let mut line =
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(6.))
                    .child(div().w(px(80.)).child(style::label(format!(
                        "Player {}",
                        slot + form.first_computer()
                    ))));
            for (index, choice) in self.catalog.profiles.iter().enumerate() {
                let (key, difficulty) = (choice.key.clone(), difficulty.clone());
                line = line.child(
                    style::choice(
                        ("ai-profile", slot * 64 + index),
                        choice.label.clone(),
                        choice.key == profile,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let mut form = this.config.form.clone();
                        form.set_computer(slot, &key, &difficulty);
                        this.replace(form, window, cx);
                    })),
                );
            }
            line = line.child(div().w(px(10.)));
            for (index, choice) in self.catalog.difficulties.iter().enumerate() {
                let (key, profile) = (choice.key.clone(), profile.clone());
                line = line.child(
                    style::choice(
                        ("ai-difficulty", slot * 64 + index),
                        choice.label.clone(),
                        choice.key == difficulty,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let mut form = this.config.form.clone();
                        form.set_computer(slot, &profile, &key);
                        this.replace(form, window, cx);
                    })),
                );
            }
            list = list.child(line);
        }
        list.into_any_element()
    }

    /// The Saved games group: every save, newest first, with a Load button each.
    fn saves_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut panel = div().flex().flex_col().gap(px(10.)).py(px(10.)).child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .child(
                    style::button("saves-refresh", "Refresh", Look::Plain, true).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.refresh_saves();
                            cx.notify();
                        }),
                    ),
                )
                .child(style::hint(self.saves_note.clone().unwrap_or_default())),
        );
        for (index, entry) in self.saves.iter().enumerate() {
            let path = entry.path.clone();
            let refused = entry.refusal.is_some();
            panel =
                panel.child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(14.))
                        .px(px(14.))
                        .py(px(10.))
                        .child(style::frame("cell"))
                        .child(
                            div()
                                .relative()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_bold()
                                        .text_color(rgb(if refused {
                                            style::MUTED
                                        } else {
                                            style::GOLD
                                        }))
                                        .child(format!("{} ({})", entry.name, entry.kind.label())),
                                )
                                .child(style::hint(entry.summary()))
                                .children(entry.refusal.as_ref().map(|why| {
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(style::WARN))
                                        .child(why.clone())
                                })),
                        )
                        .child({
                            let path = path.clone();
                            style::button(("save-report", index), "Report", Look::Plain, !refused)
                                .when(!refused, |b| {
                                    b.on_click(cx.listener(move |this, _, window, cx| {
                                        this.show_report(&path, window, cx)
                                    }))
                                })
                        })
                        .child(
                            style::button(("load-save", index), "Load", Look::Framed, !refused)
                                .when(!refused, |b| {
                                    b.on_click(
                                        cx.listener(move |this, _, _, cx| {
                                            this.load_save(&path, cx)
                                        }),
                                    )
                                }),
                        ),
                );
        }
        panel.into_any_element()
    }

    /// The Models group: the export folder, the two model tools and their status line.
    fn models_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let busy = self.model_busy;
        let folder_row = div()
            .flex()
            .items_center()
            .gap(px(10.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.model_folder).small()),
            )
            .child(
                style::button("model-folder", "Choose folder …", Look::Plain, true).on_click(
                    cx.listener(|_, _, window, cx| {
                        let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
                            files: false,
                            directories: true,
                            multiple: false,
                            prompt: Some("Export here".into()),
                        });
                        cx.spawn_in(window, async move |this, cx| {
                            let picked = chosen.await;
                            let _ = this.update_in(cx, |this, window, cx| {
                            match picked {
                                Ok(Ok(Some(paths))) => {
                                    if let Some(path) = paths.first() {
                                        let text = path.display().to_string();
                                        this.model_folder.update(cx, |input, cx| {
                                            input.set_value(text, window, cx)
                                        });
                                    }
                                }
                                Ok(Ok(None)) => {}
                                Ok(Err(e)) => {
                                    this.model_status = format!(
                                        "Folder picker unavailable ({e}); type the folder instead."
                                    )
                                }
                                Err(_) => {}
                            }
                            cx.notify();
                        });
                        })
                        .detach();
                    }),
                ),
            );
        let unlock = self.model_unlock;
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(14.))
            .child(
                style::button("export-models", "Export all models", Look::Gold, !busy).when(
                    !busy,
                    |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            let folder = PathBuf::from(this.model_folder.read(cx).value().trim());
                            this.model_job(
                                "Exporting every model…",
                                move || models::export_into(&folder),
                                cx,
                            );
                        }))
                    },
                ),
            )
            .child(
                style::button("import-model", "Import model …", Look::Framed, !busy).when(
                    !busy,
                    |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            let chosen = cx.prompt_for_paths(gpui::PathPromptOptions {
                                files: true,
                                directories: false,
                                multiple: false,
                                prompt: Some("Import".into()),
                            });
                            let unlock = this.model_unlock;
                            cx.spawn(async move |this, cx| {
                                let picked = chosen.await;
                                let _ = this.update(cx, |this, cx| match picked {
                                    Ok(Ok(Some(paths))) => {
                                        if let Some(path) = paths.first().cloned() {
                                            this.model_job(
                                                "Importing…",
                                                move || models::import_file(&path, unlock),
                                                cx,
                                            );
                                        }
                                    }
                                    Ok(Ok(None)) => {}
                                    Ok(Err(e)) => {
                                        this.model_status = format!(
                                            "File picker unavailable ({e}); use rom model import <file>."
                                        );
                                        cx.notify();
                                    }
                                    Err(_) => {}
                                });
                            })
                            .detach();
                        }))
                    },
                ),
            )
            .child(
                style::toggle(
                    "model-unlock",
                    unlock,
                    "Allow changing approved models (--unlock)",
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.model_unlock = !unlock;
                    cx.notify();
                })),
            );
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .py(px(12.))
            .child(style::hint(
                "Edit building and unit models in Meshcraft · docs/models-in-meshcraft.md",
            ))
            .child(style::field("Export folder", None, folder_row))
            .child(actions)
            .child(
                div()
                    .id("model-status")
                    .text_size(px(13.))
                    .max_h(px(160.))
                    .overflow_y_scroll()
                    .text_color(rgb(if busy { style::WARN } else { style::CYAN }))
                    .child(self.model_status.clone()),
            )
            .into_any_element()
    }

    /// The advanced launcher's workflows as a carousel of picture cards.
    fn carousel(&self, visible: usize, cx: &mut Context<Self>) -> AnyElement {
        let count = PRESETS.len();
        let visible = visible.clamp(1, count);
        let start = self.carousel.min(count - visible);
        let mut row = div().flex().items_start().gap(px(12.)).child(
            style::small_button("carousel-back", "‹", start > 0)
                .mt(px(22.))
                .when(start > 0, |b| {
                    b.on_click(cx.listener(|this, _, _, cx| {
                        this.carousel = this.carousel.saturating_sub(1);
                        cx.notify();
                    }))
                }),
        );
        for (index, (name, line, picture)) in PRESETS.iter().enumerate().skip(start).take(visible) {
            row = row.child(
                div().flex_1().min_w_0().child(
                    style::card(
                        ("workflow", index),
                        Some(picture),
                        None,
                        *name,
                        *line,
                        false,
                        74.,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let form = preset(
                            index,
                            this.catalog.first_model(),
                            &this.catalog.planet_style,
                        );
                        this.group = match index {
                            3 | 4 => 3,
                            5 => 4,
                            _ => 0,
                        };
                        this.replace(form, window, cx);
                    })),
                ),
            );
        }
        let more = start + visible < count;
        row.child(
            style::small_button("carousel-next", "›", more)
                .mt(px(22.))
                .when(more, |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| {
                        this.carousel = (start + 1).min(count - visible);
                        cx.notify();
                    }))
                }),
        )
        .into_any_element()
    }

    /// The "…" menu: the person's saved forms, saving the current one, and reset.
    fn advanced_menu(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut saved = style::choices();
        for (index, name) in self.config.presets.keys().enumerate() {
            let name = name.clone();
            let remove_name = name.clone();
            saved =
                saved
                    .child(
                        style::choice(("custom", index), name.clone(), false).on_click(
                            cx.listener(move |this, _, window, cx| {
                                let form = this.config.presets[&name].clone();
                                this.menu_open = false;
                                this.replace(form, window, cx);
                            }),
                        ),
                    )
                    .child(style::small_button(("remove", index), "×", true).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.config.presets.remove(&remove_name);
                            this.save();
                            cx.notify();
                        }),
                    ));
        }
        style::panel()
            .w(px(440.))
            .gap(px(12.))
            .child(div().relative().child(style::heading("My forms")))
            .child(
                div()
                    .relative()
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_1().child(Input::new(&self.preset_name).small()))
                    .child(
                        style::button("save-preset", "Save", Look::Framed, true).on_click(
                            cx.listener(|this, _, _, cx| {
                                let name = this.preset_name.read(cx).value().trim().to_owned();
                                if name.is_empty() {
                                    this.message = Some("Enter a preset name first.".into());
                                } else if this.config.presets.len() >= 12
                                    && !this.config.presets.contains_key(&name)
                                {
                                    this.message = Some(
                                        "Twelve custom presets saved; remove one first.".into(),
                                    );
                                } else {
                                    this.config.presets.insert(name, this.config.form.clone());
                                    this.message = None;
                                    this.save();
                                }
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .when(!self.config.presets.is_empty(), |panel| {
                panel.child(div().relative().child(saved))
            })
            .child(div().relative().flex().gap(px(8.)).child(
                style::button("reset", "Reset to defaults", Look::Plain, true).on_click(
                    cx.listener(|this, _, window, cx| {
                        this.menu_open = false;
                        this.replace(Form::default(), window, cx)
                    }),
                ),
            ))
            .into_any_element()
    }

    /// The advanced launcher: a carousel of workflows, the option groups as tabs, every option.
    pub(super) fn render_advanced(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let launched = self.config.form.clone().universe_match();
        let error = launched.validate().err();
        let width = f32::from(window.viewport_size().width);
        let visible = ((width - 120.) / 230.).floor().max(1.) as usize;
        let mut tabs = div().flex().flex_wrap().items_center().gap(px(6.));
        for (index, name) in GROUPS.iter().enumerate() {
            tabs = tabs.child(
                style::tab(
                    ("group", index),
                    GROUP_ICONS[index],
                    *name,
                    index == self.group,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.group = index;
                    if index == SAVES_GROUP {
                        this.refresh_saves();
                    }
                    cx.notify();
                })),
            );
        }
        tabs = tabs
            .child(div().flex_1())
            .child(style::small_button("menu", "…", true).on_click(cx.listener(
                |this, _, _, cx| {
                    this.menu_open = !this.menu_open;
                    cx.notify();
                },
            )));
        let mut tabs = div().relative().child(tabs);
        if self.menu_open {
            tabs = tabs.child(gpui::deferred(
                div()
                    .absolute()
                    .top(px(46.))
                    .right_0()
                    .child(self.advanced_menu(cx)),
            ));
        }
        let rows = if self.group == MODELS_GROUP {
            vec![self.models_panel(cx)]
        } else if self.group == SAVES_GROUP {
            vec![self.saves_panel(cx)]
        } else {
            let mut rows = CONTROLS
                .iter()
                .enumerate()
                .filter(|(_, c)| c.group == self.group && !hidden(c.flag))
                .map(|(i, _)| self.row(i, cx))
                .collect::<Vec<_>>();
            if self.group == SOUND_GROUP {
                rows.push(self.launcher_music_row(cx));
            }
            rows
        };
        let arguments = launched.arguments();
        let [binary_command, cargo_command] = commands(&self.executable, &arguments);
        let mut footer = style::panel().flex_shrink_0().gap(px(8.));
        for (index, (label, command)) in
            [("Release binary", binary_command), ("Cargo", cargo_command)]
                .into_iter()
                .enumerate()
        {
            let copy_command = command.clone();
            footer = footer.child(
                div()
                    .relative()
                    .flex()
                    .gap(px(12.))
                    .items_center()
                    .child(div().w(px(130.)).child(style::heading(label)))
                    .child(
                        div()
                            .id(("command", index))
                            .flex_1()
                            .min_w_0()
                            .max_h(px(40.))
                            .overflow_y_scroll()
                            .text_size(px(12.))
                            .font_family(style::MONO)
                            .text_color(rgb(style::TEXT))
                            .child(command),
                    )
                    .child(
                        style::button(("copy", index), "Copy", Look::Plain, true).on_click(
                            cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(
                                    copy_command.clone(),
                                ));
                            }),
                        ),
                    ),
            );
        }
        let wrong = error.is_some();
        footer = footer.child(
            div()
                .relative()
                .flex()
                .gap(px(12.))
                .items_center()
                .child(
                    style::button("continue", "Continue", Look::Framed, true)
                        .on_click(cx.listener(|this, _, _, cx| this.continue_latest(cx))),
                )
                .child(div().flex_1().min_w_0().child(style::status(
                    error.unwrap_or_else(|| "Ready · each launch opens a separate process".into()),
                    wrong,
                )))
                .child(
                    style::button("quit", "Close launcher", Look::Plain, true)
                        .on_click(cx.listener(|_, _, _, cx| cx.quit())),
                )
                .child(
                    style::button("launch", "Launch game", Look::Gold, !wrong).when(!wrong, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| this.launch(cx)))
                    }),
                ),
        );
        footer = footer.child(div().relative().child(self.status_lines()));
        let header = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(
                style::button("to-simple", "‹ Back", Look::Plain, true)
                    .on_click(cx.listener(|this, _, window, cx| this.go(Screen::Home, window, cx))),
            )
            .child(style::title("Advanced"))
            .child(style::hint(format!(
                "Every option of the game's command line · {}",
                crate::edition::current().version_line()
            )));
        let options = style::panel().flex_1().min_h_0().py(px(8.)).child(
            div()
                .id(("options", self.group))
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .children(rows),
        );
        let root = style::ground().child(style::backdrop()).child(
            div()
                .absolute()
                .size_full()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(16.))
                .child(header)
                .child(self.carousel(visible, cx))
                .child(tabs)
                .child(options)
                .child(footer),
        );
        root.into_any_element()
    }
}

/// The HUD icon of each option group, in `GROUPS` order.
const GROUP_ICONS: [&str; 9] = [
    "flag",
    "menu",
    "centre",
    "pic_tower",
    "clock",
    "diplomacy",
    "cmd_repair",
    "pic_scroll",
    "event",
];

impl Launcher {
    /// The match report of a saved game (task 117), with Back and Exit.
    pub(super) fn render_report(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let header = div()
            .flex()
            .items_center()
            .gap(px(16.))
            .child(
                style::button("report-back", "‹ Back", Look::Plain, true).on_click(cx.listener(
                    |this, _, window, cx| {
                        let to = this.report_from;
                        this.go(to, window, cx)
                    },
                )),
            )
            .child(style::title("Match report"))
            .child(div().flex_1())
            .child(
                style::button("report-exit", "Exit", Look::Plain, true)
                    .on_click(cx.listener(|_, _, _, cx| cx.quit())),
            );
        let body = match &self.report {
            None => style::hint("Reading the save …").into_any_element(),
            Some(Err(error)) => div()
                .text_color(rgb(style::WARN))
                .child(format!("The report could not be made: {error}"))
                .into_any_element(),
            Some(Ok(report)) => crate::report_view::report_element(report, None, 1180.),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(20.))
            .bg(rgb(0x0b1016))
            .text_color(rgb(0xf2f2f2))
            .child(header)
            .child(
                style::panel().flex_1().min_h_0().p(px(14.)).child(
                    div()
                        .id("report-body")
                        .size_full()
                        .overflow_y_scroll()
                        .child(body),
                ),
            )
            .into_any_element()
    }
}

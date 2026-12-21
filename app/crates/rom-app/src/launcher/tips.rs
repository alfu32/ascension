// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Tips through Microsoft Store add-ons (task 250): in the Store package the yellow button opens
//! one tile per tip, and a click opens Microsoft's own purchase dialog. The tips unlock nothing.
//! The add-ons are listed in `assets/launcher/store-tips.json`; the Store calls are Windows-only
//! (`store.rs`), so elsewhere the price query finds nothing and a purchase cannot start.

use std::future::Future;
use std::pin::Pin;
use std::sync::OnceLock;

use gpui::{
    FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, rgb,
};
use serde_json::Value;

use super::coffee::{YELLOW, cup};
use crate::style::{self, Look};

/// The first line of a tips file.
const FORMAT: &str = "ascension store tips 1";

/// One tip add-on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Tip {
    /// The add-on's Store ID from Partner Center (`9N…`); empty hides the tip.
    pub store_id: String,
    /// The tile's text.
    pub label: String,
    /// The tile's picture, a launcher picture name (`tips/coffee`).
    pub icon: String,
}

/// What the Store says about one add-on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Listing {
    pub store_id: String,
    /// The price as the Store formats it for the player (`€1.99`).
    pub price: String,
    /// The Store's product kind: `Consumable` (Store-managed), `UnmanagedConsumable`
    /// (developer-managed) or `Durable`.
    pub kind: String,
}

/// How a purchase ended, as the pop-up tells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// Bought and fulfilled.
    Thanks,
    /// An earlier purchase was still open; it is fulfilled now.
    Settled,
    /// The player closed the Store dialog.
    Cancelled,
    /// The Store could not be reached.
    Offline,
    /// Anything else.
    Failed,
}

impl Outcome {
    /// The pop-up's line: plain words, never an error code.
    pub(super) fn message(self) -> &'static str {
        match self {
            Outcome::Thanks => "Thank you for the tip! It means a lot.",
            Outcome::Settled => {
                "Your earlier tip is complete now. Thank you! You can tip again any time."
            }
            Outcome::Cancelled => "The purchase was cancelled. Nothing was charged.",
            Outcome::Offline => {
                "The Microsoft Store could not be reached. Check the connection and try again."
            }
            Outcome::Failed => "The purchase did not go through. Please try again later.",
        }
    }
}

/// The line shown while Microsoft's purchase dialog is open.
pub(super) const WAITING: &str = "Finish the purchase in the Microsoft Store window.";

/// Reads a tips file.
pub(super) fn parse(text: &str) -> Result<Vec<Tip>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if value["format"].as_str() != Some(FORMAT) {
        return Err(format!("not a tips file (the format line is \"{FORMAT}\")"));
    }
    let list = value["tips"]
        .as_array()
        .ok_or("the file has no \"tips\" list")?;
    list.iter()
        .map(|tip| {
            let text = |key: &str| tip[key].as_str().unwrap_or_default().trim().to_owned();
            let (store_id, label, icon) = (text("storeId"), text("label"), text("icon"));
            if label.is_empty() || icon.is_empty() {
                return Err("a tip needs a label and an icon".to_owned());
            }
            if !store_id.is_empty()
                && (store_id.len() != 12 || !store_id.chars().all(|c| c.is_ascii_alphanumeric()))
            {
                return Err(format!(
                    "{label}: \"{store_id}\" is not a Store ID (12 letters and digits)"
                ));
            }
            Ok(Tip {
                store_id,
                label,
                icon,
            })
        })
        .collect()
}

/// The tips that come with the game.
fn bundled() -> &'static [Tip] {
    static TIPS: OnceLock<Vec<Tip>> = OnceLock::new();
    TIPS.get_or_init(|| {
        parse(include_str!("../../../../assets/launcher/store-tips.json"))
            .map_err(|e| crate::edition::report!("store-tips.json: {e}"))
            .unwrap_or_default()
    })
}

/// The tips that have a Store ID: only these are shown.
pub(super) fn with_ids(tips: &[Tip]) -> Vec<&Tip> {
    tips.iter().filter(|t| !t.store_id.is_empty()).collect()
}

/// The bundled tips that have a Store ID.
pub(super) fn offered() -> Vec<&'static Tip> {
    with_ids(bundled())
}

/// Whether an add-on of `kind` keeps a balance in the Store (a Store-managed consumable): its
/// whole balance is fulfilled. A developer-managed consumable (or an unknown kind) reports 1.
pub(super) fn store_managed(kind: Option<&str>) -> bool {
    kind == Some("Consumable")
}

/// What the Store answered a purchase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Answer {
    /// The `StorePurchaseStatus` value; `None` when the request could not be made or read.
    pub status: Option<i32>,
    /// Whether the add-on was then reported fulfilled.
    pub fulfilled: bool,
}

impl Answer {
    /// `StorePurchaseStatus` values (`Windows.Services.Store`).
    const SUCCEEDED: i32 = 0;
    const ALREADY_PURCHASED: i32 = 1;
    const NOT_PURCHASED: i32 = 2;
    const NETWORK_ERROR: i32 = 3;

    /// The outcome told to the player. A purchase that went through is thanked even when its
    /// fulfilment failed: the next purchase answers "already purchased" and fulfils it then.
    pub(super) fn outcome(self) -> Outcome {
        match self.status {
            Some(Self::SUCCEEDED) => Outcome::Thanks,
            Some(Self::ALREADY_PURCHASED) if self.fulfilled => Outcome::Settled,
            Some(Self::NOT_PURCHASED) => Outcome::Cancelled,
            Some(Self::NETWORK_ERROR) => Outcome::Offline,
            _ => Outcome::Failed,
        }
    }
}

/// Work the Store finishes later, run on the launcher's foreground executor.
pub(super) type Pending<T> = Pin<Box<dyn Future<Output = T>>>;

/// Asks the Store for the add-ons' prices and kinds; empty where there is no Store.
pub(super) fn listings(window: &Window, ids: Vec<String>) -> Pending<Vec<Listing>> {
    // `(Store ID, formatted price, product kind)` per add-on the Store knows.
    #[cfg(windows)]
    let found = super::store::listings(window, ids);
    #[cfg(not(windows))]
    let found: Pending<Vec<(String, String, String)>> = {
        let _ = (window, ids);
        Box::pin(std::future::ready(Vec::new()))
    };
    Box::pin(async move {
        found
            .await
            .into_iter()
            .map(|(store_id, price, kind)| Listing {
                store_id,
                price,
                kind,
            })
            .collect()
    })
}

/// Opens Microsoft's purchase dialog for add-on `id` and fulfils what was bought; `kind` is the
/// Store's product kind, if known. Without a Store it fails at once.
pub(super) fn purchase(window: &Window, id: String, kind: Option<String>) -> Pending<Outcome> {
    let managed = store_managed(kind.as_deref());
    #[cfg(windows)]
    let answer = super::store::purchase(window, id, managed);
    #[cfg(not(windows))]
    let answer: Pending<Answer> = {
        let _ = (window, id, managed);
        Box::pin(std::future::ready(Answer::default()))
    };
    Box::pin(async move { answer.await.outcome() })
}

/// One tile of the pop-up: a tip and its price, if the Store gave one.
pub(super) struct Tile {
    pub tip: Tip,
    pub price: Option<String>,
}

/// The Store pop-up: a tile per tip, the last message and Close. `buy` gets a tile's Store ID;
/// tiles do nothing while `busy`.
pub(super) fn dialog(
    tiles: Vec<Tile>,
    message: Option<SharedString>,
    busy: bool,
    buy: impl Fn(String, &mut Window, &mut gpui::App) + Clone + 'static,
    close: impl Fn(&mut Window, &mut gpui::App) + Clone + 'static,
) -> impl IntoElement {
    let close_outside = close.clone();
    let row = div().flex().gap(px(14.)).children(
        tiles
            .into_iter()
            .enumerate()
            .map(|(index, tile)| tile_view(index, tile, busy, buy.clone())),
    );
    div()
        .id("tips-shade")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui::rgba(0x000000a0))
        .occlude()
        .on_click(move |_, window, cx| close_outside(window, cx))
        .child(
            div()
                .id("tips-dialog")
                .relative()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(14.))
                .p(px(28.))
                .max_w(px(560.))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(style::frame("panel"))
                .child(
                    div()
                        .relative()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(YELLOW))
                        .child(cup(20., YELLOW))
                        .child("Buy me a coffee"),
                )
                .child(
                    div()
                        .relative()
                        .text_size(px(13.))
                        .text_color(rgb(style::MUTED))
                        .child(
                            "A tip through the Microsoft Store. It unlocks nothing: it only \
                             says thank you for Ascension.",
                        ),
                )
                .child(row)
                .children(message.map(|m| {
                    div()
                        .relative()
                        .text_size(px(13.))
                        .text_color(rgb(style::TEXT))
                        .child(m)
                }))
                .child(
                    style::button("tips-close", "Close", Look::Plain, true)
                        .on_click(move |_, window, cx| close(window, cx)),
                ),
        )
}

/// One tip's tile: its picture, label and price.
fn tile_view(
    index: usize,
    tile: Tile,
    busy: bool,
    buy: impl Fn(String, &mut Window, &mut gpui::App) + 'static,
) -> impl IntoElement {
    let Tile { tip, price } = tile;
    let id = tip.store_id.clone();
    let mut view = div()
        .id(("store-tip", index))
        .group("store-tip")
        .relative()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.))
        .w(px(150.))
        .p(px(12.))
        .child(style::frame("tile"))
        .child(style::picture_box(&tip.icon, 96.).relative())
        .child(
            div()
                .relative()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(style::GOLD))
                .child(tip.label),
        )
        .child(
            div()
                .relative()
                .h(px(16.))
                .text_size(px(12.))
                .text_color(rgb(style::MUTED))
                .child(price.unwrap_or_default()),
        );
    if busy {
        view = view.opacity(0.5);
    } else {
        view = view
            .cursor_pointer()
            .hover(|s| s.bg(gpui::rgba(0xffdd0018)))
            .on_click(move |_, window, cx| buy(id.clone(), window, cx));
    }
    view
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundled_tips_read_and_their_pictures_exist() {
        let tips = parse(include_str!("../../../../assets/launcher/store-tips.json")).unwrap();
        let labels: Vec<&str> = tips.iter().map(|t| t.label.as_str()).collect();
        assert_eq!(labels, ["Buy me a coffee", "Buy me lunch", "Buy me dinner"]);
        for tip in &tips {
            assert!(
                style::chrome().picture(&tip.icon).is_some(),
                "{} has no picture",
                tip.icon
            );
        }
        assert_eq!(bundled(), tips.as_slice());
        assert_eq!(offered().len(), 3);
    }

    #[test]
    fn a_tip_without_an_id_is_not_shown() {
        let tips = parse(
            r#"{"format": "ascension store tips 1", "tips": [
                {"storeId": "9NJ1RD86GJ3R", "label": "Coffee", "icon": "tips/coffee"},
                {"storeId": "", "label": "Lunch", "icon": "tips/lunch"},
                {"label": "Dinner", "icon": "tips/dinner"}
            ]}"#,
        )
        .unwrap();
        assert_eq!(tips.len(), 3);
        let shown = with_ids(&tips);
        assert_eq!(shown.len(), 1);
        assert_eq!(shown[0].store_id, "9NJ1RD86GJ3R");
        assert_eq!(shown[0].label, "Coffee");
        let none = parse(
            r#"{"format": "ascension store tips 1", "tips": [
                {"storeId": "", "label": "Coffee", "icon": "tips/coffee"}
            ]}"#,
        )
        .unwrap();
        assert!(with_ids(&none).is_empty());
    }

    #[test]
    fn a_bad_file_is_refused() {
        assert!(parse("{}").is_err());
        assert!(parse(r#"{"format": "ascension store tips 1"}"#).is_err());
        assert!(
            parse(r#"{"format": "ascension store tips 1", "tips": [{"label": "Coffee"}]}"#)
                .is_err()
        );
        let bad_id = r#"{"format": "ascension store tips 1", "tips": [
            {"storeId": "coffee", "label": "Coffee", "icon": "tips/coffee"}]}"#;
        assert!(parse(bad_id).unwrap_err().contains("not a Store ID"));
    }

    #[test]
    fn only_a_store_managed_consumable_fulfils_its_balance() {
        assert!(store_managed(Some("Consumable")));
        assert!(!store_managed(Some("UnmanagedConsumable")));
        assert!(!store_managed(Some("Durable")));
        assert!(!store_managed(None));
    }

    #[test]
    fn the_store_answer_becomes_a_plain_outcome() {
        let answer = |status, fulfilled| Answer { status, fulfilled }.outcome();
        assert_eq!(answer(Some(0), true), Outcome::Thanks);
        assert_eq!(answer(Some(0), false), Outcome::Thanks);
        assert_eq!(answer(Some(1), true), Outcome::Settled);
        assert_eq!(answer(Some(1), false), Outcome::Failed);
        assert_eq!(answer(Some(2), false), Outcome::Cancelled);
        assert_eq!(answer(Some(3), false), Outcome::Offline);
        assert_eq!(answer(Some(4), false), Outcome::Failed);
        assert_eq!(answer(None, false), Outcome::Failed);
        assert_eq!(Answer::default().outcome(), Outcome::Failed);
    }

    #[test]
    fn every_outcome_has_a_plain_message() {
        for outcome in [
            Outcome::Thanks,
            Outcome::Settled,
            Outcome::Cancelled,
            Outcome::Offline,
            Outcome::Failed,
        ] {
            let message = outcome.message();
            assert!(!message.is_empty());
            assert!(!message.contains("0x"), "{message}");
        }
    }
}

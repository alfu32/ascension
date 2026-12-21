// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The "Buy me a coffee" button and its pop-up (task 249): a yellow pill at the launcher's top
//! right, a dialog with the QR picture and the link. In the Microsoft Store package the same button
//! opens the Store tip add-ons instead (task 250, `tips.rs`).

use gpui::{
    Div, FontWeight, InteractiveElement, IntoElement, ParentElement, StatefulInteractiveElement,
    Styled, div, px, rgb, svg,
};

use crate::style::{self, Look};

/// The page the button and the QR picture lead to.
pub(super) const URL: &str = "https://buymeacoffee.com/alfu32";

/// The button's yellow and the dark of its text.
pub(super) const YELLOW: u32 = 0xffdd00;
const INK: u32 = 0x1a1a1a;

/// What the yellow button opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Offer {
    /// The QR picture and the buymeacoffee.com link (every build outside a package).
    BuyMeACoffee,
    /// The Microsoft Store tip add-ons (the Store package, task 250).
    StoreTips,
    /// No button: a package without add-on IDs (Microsoft Store policy 10.8.2 on donations).
    Hidden,
}

/// The button's offer: outside a package Buy Me a Coffee; in a package the Store tips, while at
/// least one tip has its Store ID.
pub(super) fn offer(packaged: bool, tips_with_ids: usize) -> Offer {
    match (packaged, tips_with_ids) {
        (false, _) => Offer::BuyMeACoffee,
        (true, 0) => Offer::Hidden,
        (true, _) => Offer::StoreTips,
    }
}

/// Whether the program runs with a Windows package identity (the MSIX the Store installs),
/// asked once per run.
#[cfg(windows)]
pub(super) fn packaged() -> bool {
    static PACKAGED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *PACKAGED.get_or_init(package_identity)
}

/// Asks Windows whether this process has a package identity.
#[cfg(windows)]
fn package_identity() -> bool {
    unsafe extern "system" {
        fn GetCurrentPackageFullName(length: *mut u32, name: *mut u16) -> i32;
    }
    /// `APPMODEL_ERROR_NO_PACKAGE`: the process has no package identity.
    const NO_PACKAGE: i32 = 15700;
    let mut length = 0u32;
    // SAFETY: a zero length and a null buffer only ask for the size; kernel32 is always loaded.
    let status = unsafe { GetCurrentPackageFullName(&mut length, std::ptr::null_mut()) };
    status != NO_PACKAGE
}

/// Other systems have no package identity.
#[cfg(not(windows))]
pub(super) fn packaged() -> bool {
    false
}

/// The cup icon, in the colour of the text around it.
pub(super) fn cup(size: f32, colour: u32) -> impl IntoElement {
    svg()
        .path("icons/coffee.svg")
        .size(px(size))
        .flex_shrink_0()
        .text_color(rgb(colour))
}

/// The yellow button.
pub(super) fn button() -> gpui::Stateful<Div> {
    div()
        .id("coffee-button")
        .flex()
        .items_center()
        .gap(px(6.))
        .h(px(28.))
        .px(px(12.))
        .rounded(px(14.))
        .bg(rgb(YELLOW))
        .text_color(rgb(INK))
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0xffe94d)))
        .child(cup(16., INK))
        .child("Buy me a coffee")
}

/// The dialog: caption, QR picture, link and Close; `close` shuts it.
pub(super) fn dialog(
    close: impl Fn(&mut gpui::Window, &mut gpui::App) + Clone + 'static,
) -> impl IntoElement {
    let close_outside = close.clone();
    let close_button = close;
    div()
        .id("coffee-shade")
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
                .id("coffee-dialog")
                .relative()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(12.))
                .p(px(28.))
                .on_click(|_, _, cx| cx.stop_propagation())
                .child(style::frame("panel"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(16.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(YELLOW))
                        .child(cup(20., YELLOW))
                        .child("Buy Me a Coffee"),
                )
                .child(style::picture_box("coffee-qr", 300.))
                .child(
                    div()
                        .id("coffee-link")
                        .text_color(rgb(style::CYAN))
                        .underline()
                        .cursor_pointer()
                        .on_click(|_, _, cx| cx.open_url(URL))
                        .child(URL),
                )
                .child(
                    style::button("coffee-close", "Close", Look::Plain, true)
                        .on_click(move |_, window, cx| close_button(window, cx)),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_store_package_offers_its_tips_or_nothing() {
        assert_eq!(offer(false, 0), Offer::BuyMeACoffee);
        assert_eq!(offer(false, 3), Offer::BuyMeACoffee);
        assert_eq!(offer(true, 0), Offer::Hidden);
        assert_eq!(offer(true, 1), Offer::StoreTips);
        assert_eq!(offer(true, 3), Offer::StoreTips);
    }

    #[test]
    fn a_plain_run_has_no_package_identity() {
        #[cfg(not(windows))]
        assert!(!packaged());
    }

    #[test]
    fn link_and_picture_exist() {
        assert_eq!(URL, "https://buymeacoffee.com/alfu32");
        assert!(style::chrome().picture("coffee-qr").is_some());
    }
}

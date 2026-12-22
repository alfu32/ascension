// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The world view: shows the render thread's frames and forwards input to it.

use std::cell::Cell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

mod menu;

use crate::chat::ChatKey;
use crate::saves::Kind;
use crate::sim_thread::{SimLink, SimReport};
use gpui::{
    Context, CursorStyle, FocusHandle, ImageSource, InteractiveElement, IntoElement, KeyDownEvent,
    KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ObjectFit,
    ParentElement, Pixels, Point, Render, RenderImage, ScrollDelta, ScrollWheelEvent,
    StatefulInteractiveElement, Styled, StyledImage, Timer, Window, canvas, div, img, px, rgb,
    rgba,
};
use rom_render::{
    Frame, InputEvent, Key, Modifiers, PointerButton, RenderBridge, RenderStats, WheelGate,
};

/// How often the mailbox is checked for a new frame. Half a 60 Hz frame: at 16 ms the poll
/// drifted against the render clock and lost up to a fifth of the frames (docs/performance.md).
const POLL_INTERVAL: Duration = Duration::from_millis(8);
/// Step for changing the render scale with Page Up / Page Down, in percent.
const SCALE_STEP: u32 = 10;
/// Pixels of smooth scrolling that count as one wheel step.
const PIXELS_PER_WHEEL_STEP: f32 = 80.0;
/// Lines GPUI reports for one notch of a mouse wheel on Linux (its `SCROLL_LINES`).
const LINES_PER_NOTCH: f32 = 3.0;

/// Full-window canvas showing the latest frame, with a stats overlay on top.
pub struct WorldView {
    bridge: RenderBridge,
    show_stats: bool,
    sim: SimLink,
    focus: FocusHandle,
    pending: Option<Frame>,
    presented: Option<Arc<RenderImage>>,
    presented_frames: u64,
    presented_size: (u32, u32),
    recent_presents: VecDeque<Instant>,
    /// Canvas origin in window coordinates (logical pixels), measured during layout.
    origin: Rc<Cell<Point<Pixels>>>,
    /// Whether real mouse and keyboard input reaches the renderer; off for screenshot and
    /// benchmark runs, where a pointer resting at the window edge would pan the camera and
    /// keys would change the result.
    pointer_input: bool,
    /// The in-match menu while it is open.
    menu: Option<menu::Menu>,
    /// This window's own options (size, scale, HUD) that a loaded game keeps.
    display_arguments: Vec<String>,
    /// One zoom step per wheel gesture, whatever the wheel fires.
    wheel_gate: WheelGate,
    /// When the view was made: the clock of the wheel gate.
    created: Instant,
    /// The press that closed the new-age dialog (task 133): its release is not the world's.
    swallow_release: Cell<bool>,
}

impl WorldView {
    /// Stops forwarding mouse and keyboard input to the renderer and the simulation
    /// (automated screenshot and benchmark runs, which end on their own).
    pub fn ignore_pointer(&mut self) {
        self.pointer_input = false;
    }

    /// Creates the view and starts polling the frame mailbox.
    pub fn new(
        bridge: RenderBridge,
        sim: SimLink,
        show_stats: bool,
        display_arguments: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus);
        cx.on_release_in(window, |view, window, _| {
            if let Some(image) = view.presented.take() {
                retire_image(window, image);
            }
        })
        .detach();
        cx.observe_window_activation(window, |view, window, _| {
            let active = window.is_window_active();
            if !active {
                view.bridge.push_input(InputEvent::ReleaseAll);
            }
            // The game falls silent while another window has the focus (a Sound setting).
            crate::sound::set_focused(active);
        })
        .detach();
        let poll_bridge = bridge.clone();
        cx.spawn_in(window, async move |view, cx| {
            loop {
                Timer::after(POLL_INTERVAL).await;
                let alive = match poll_bridge.latest_frame() {
                    Some(frame) => view
                        .update(cx, |view, cx| {
                            view.pending = Some(frame);
                            cx.notify();
                        })
                        .is_ok(),
                    None => view.upgrade().is_some(),
                };
                if !alive {
                    break;
                }
                let _ = view.update_in(cx, |view, window, cx| view.pump(window, cx));
            }
        })
        .detach();
        Self {
            bridge,
            show_stats,
            sim,
            focus,
            pending: None,
            presented: None,
            presented_frames: 0,
            presented_size: (0, 0),
            recent_presents: VecDeque::new(),
            origin: Rc::new(Cell::new(Point::default())),
            pointer_input: true,
            menu: None,
            display_arguments,
            wheel_gate: WheelGate::default(),
            created: Instant::now(),
            swallow_release: Cell::new(false),
        }
    }

    /// Frames shown so far and the pixel size of the newest one.
    pub fn presented(&self) -> (u64, (u32, u32)) {
        (self.presented_frames, self.presented_size)
    }

    fn present_pending(&mut self, window: &mut Window) {
        let Some(frame) = self.pending.take() else {
            return;
        };
        // The mailbox hands the frame over, so the pixels are normally not shared and move without a copy.
        let pixels = Arc::try_unwrap(frame.pixels).unwrap_or_else(|shared| (*shared).clone());
        let image = Arc::new(RenderImage::new(vec![rom_render::image::Frame::new(
            pixels,
        )]));
        if let Some(previous) = self.presented.replace(image) {
            retire_image(window, previous);
        }
        let now = Instant::now();
        self.bridge.frame_shown(frame.sequence);
        self.presented_frames += 1;
        self.presented_size = (frame.width, frame.height);
        self.recent_presents.push_back(now);
        while self
            .recent_presents
            .front()
            .is_some_and(|at| now.duration_since(*at) > Duration::from_secs(1))
        {
            self.recent_presents.pop_front();
        }
    }

    fn canvas_point(&self, position: Point<Pixels>, window: &Window) -> (f32, f32) {
        let scale = window.scale_factor();
        let origin = self.origin.get();
        (
            f32::from(position.x - origin.x) * scale,
            f32::from(position.y - origin.y) * scale,
        )
    }

    fn button_event(
        &self,
        button: MouseButton,
        position: Point<Pixels>,
        window: &Window,
        modifiers: gpui::Modifiers,
        down: bool,
    ) {
        if !self.pointer_input {
            return;
        }
        let button = match button {
            MouseButton::Left => PointerButton::Left,
            MouseButton::Right => PointerButton::Right,
            MouseButton::Middle => PointerButton::Middle,
            _ => return,
        };
        // A press closes the new-age dialog (task 133); neither it nor its release reaches the
        // world.
        if down && self.sim.age_dialog_open() {
            self.sim.close_age_dialog();
            self.swallow_release.set(true);
            return;
        }
        if !down && self.swallow_release.replace(false) {
            return;
        }
        let (x, y) = self.canvas_point(position, window);
        let mods = Modifiers {
            shift: modifiers.shift,
            ctrl: modifiers.control,
            alt: modifiers.alt,
        };
        self.bridge.push_input(if down {
            InputEvent::ButtonDown { button, x, y, mods }
        } else {
            InputEvent::ButtonUp { button, x, y, mods }
        });
    }

    /// The chat (tasks 76 and 94): a keystroke as the chat takes it, if it is one. Letters and
    /// digits arrive as characters; Shift+Enter and Tab change the channel.
    fn chat_key_of(
        event: &KeyDownEvent,
        paste: impl FnOnce() -> Option<String>,
    ) -> Option<ChatKey> {
        let stroke = &event.keystroke;
        let key = stroke.key.as_str();
        if stroke.modifiers.control && key == "v" {
            return paste().map(ChatKey::Paste);
        }
        if stroke.modifiers.control || stroke.modifiers.alt || stroke.modifiers.platform {
            return None;
        }
        match key {
            "enter" if stroke.modifiers.shift => Some(ChatKey::Tab),
            "enter" | "escape" | "tab" | "backspace" | "delete" | "left" | "right" | "home"
            | "end" | "up" | "down" | "pageup" | "pagedown" | "f7" => ChatKey::from_name(key),
            _ => stroke
                .key_char
                .as_deref()
                .and_then(|text| text.chars().next())
                .filter(|c| !c.is_control())
                .map(ChatKey::Char),
        }
    }

    /// Offers a key to the chat; returns whether the chat took it. With the keyboard focused it
    /// takes every key, so no game hotkey or camera key moves while a line is typed. The rename
    /// field of the selection panel (task 144) takes the keys first while it is open.
    fn chat_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if self.sim.rename_focused() {
            let key = Self::chat_key_of(event, || {
                cx.read_from_clipboard().and_then(|item| item.text())
            });
            if let Some(key) = key {
                self.sim.rename_key(key);
            }
            return true;
        }
        let focused = self.sim.chat_focused();
        let key = Self::chat_key_of(event, || {
            cx.read_from_clipboard().and_then(|item| item.text())
        });
        match key {
            Some(key) => {
                let took = self.sim.chat_key(key);
                if took && !focused {
                    // The line just opened: forget the camera keys still held.
                    self.bridge.push_input(InputEvent::ReleaseAll);
                }
                took
            }
            None => focused,
        }
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.pointer_input {
            return;
        }
        if self.menu_open() {
            if event.keystroke.key == "escape" {
                self.menu_back(window, cx);
            }
            return;
        }
        // Any key closes the new-age dialog (task 133), and does nothing else.
        if self.sim.age_dialog_open() {
            if !is_modifier(&event.keystroke.key) {
                self.sim.close_age_dialog();
            }
            return;
        }
        if self.chat_key(event, cx) {
            return;
        }
        // Any key skips the journey under way to its end (task 253), and does nothing else.
        if self.bridge.journey_active() {
            if !is_modifier(&event.keystroke.key) {
                self.bridge.skip_journey();
            }
            return;
        }
        // Direct control of a unit (task 200): the movement, turn and ability keys steer it, and
        // Escape hands it back instead of opening the menu.
        if self.bridge.in_control() {
            let name = event.keystroke.key.as_str();
            if name == "escape" {
                self.bridge.push_input(InputEvent::Escape);
                return;
            }
            if let Some(key) = Key::drive_key(name) {
                self.bridge.push_input(InputEvent::KeyDown(key));
                return;
            }
        }
        match event.keystroke.key.as_str() {
            "escape" => {
                self.bridge.push_input(InputEvent::Escape);
                self.open_menu(window, cx);
                return;
            }
            "f5" => {
                self.sim.request_save(Kind::Quick, "");
                return;
            }
            "f9" => {
                self.quick_load(window, cx);
                return;
            }
            // Shows or hides the rankings panel (task 160).
            "f8" => {
                self.bridge.toggle_rankings();
                return;
            }
            // Flies to the person's avatar and selects it (task 253).
            "f10" => {
                self.sim.find_avatar();
                return;
            }
            _ => {}
        }
        let current = self.bridge.render_scale();
        match event.keystroke.key.as_str() {
            "pageup" => self
                .bridge
                .publish_render_scale(current.saturating_add(SCALE_STEP)),
            "pagedown" => self
                .bridge
                .publish_render_scale(current.saturating_sub(SCALE_STEP)),
            "=" | "+" => self
                .sim
                .set_speed(self.sim.speed().saturating_mul(2).min(1600)),
            "-" => self.sim.set_speed((self.sim.speed() / 2).max(6)),
            "space" if event.keystroke.modifiers.shift => self
                .bridge
                .push_input(InputEvent::KeyDown(Key::FollowSelection)),
            // Delete removes the selection (task 142); the selection turns it into orders.
            "delete" => {
                let modifiers = &event.keystroke.modifiers;
                self.bridge.push_input(InputEvent::Hotkey {
                    ch: crate::selection::DELETE_KEY,
                    mods: Modifiers {
                        shift: modifiers.shift,
                        ctrl: modifiers.control,
                        alt: modifiers.alt,
                    },
                });
            }
            name => {
                if let Some(key) = Key::from_keystroke(name, event.keystroke.modifiers.shift) {
                    self.bridge.push_input(InputEvent::KeyDown(key));
                } else if let (Some(ch), None) = (name.chars().next(), name.chars().nth(1))
                    && ch.is_ascii_alphanumeric()
                {
                    let modifiers = &event.keystroke.modifiers;
                    self.bridge.push_input(InputEvent::Hotkey {
                        ch: ch.to_ascii_lowercase(),
                        mods: Modifiers {
                            shift: modifiers.shift,
                            ctrl: modifiers.control,
                            alt: modifiers.alt,
                        },
                    });
                }
            }
        }
    }
}

impl Render for WorldView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.present_pending(window);

        let layout_bridge = self.bridge.clone();
        let layout_origin = Rc::clone(&self.origin);
        let layout_probe = canvas(
            move |bounds, window, _| {
                layout_origin.set(bounds.origin);
                let scale = window.scale_factor();
                let physical = |extent: Pixels| (f32::from(extent) * scale).round().max(0.0) as u32;
                layout_bridge
                    .publish_layout(physical(bounds.size.width), physical(bounds.size.height));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();

        let picture = match &self.presented {
            Some(image) => img(ImageSource::Render(Arc::clone(image)))
                .absolute()
                .size_full()
                .object_fit(ObjectFit::Fill)
                .into_any_element(),
            None => div()
                .absolute()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(rgb(0x9fb0c3))
                .child("Starting renderer…")
                .into_any_element(),
        };

        let overlay = self.show_stats.then(|| {
            stats_overlay(
                self.bridge.stats(),
                self.bridge.render_scale(),
                self.recent_presents.len(),
                self.sim.report(),
            )
        });
        // A hand over what a double click enters (a planet, a star, a system); a crosshair while
        // a click fires at the ground or at what the pointer rests on.
        let cursor = if self.bridge.in_control() && self.pointer_input {
            // Under direct control the reticle drawn in the picture is the pointer (task 200).
            CursorStyle::None
        } else if self.bridge.pointer_hand() {
            CursorStyle::PointingHand
        } else if self.sim.aiming() || self.bridge.pointer_attack() {
            // Attack ground is armed (task 142), or a right click attacks what the pointer
            // rests on (task 151).
            CursorStyle::Crosshair
        } else {
            CursorStyle::Arrow
        };
        div()
            .id("world-view")
            .track_focus(&self.focus)
            .cursor(cursor)
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(rgb(0x1b2430))
            .on_mouse_move(cx.listener(|view, event: &MouseMoveEvent, window, _| {
                if !view.pointer_input || view.menu_open() {
                    return;
                }
                let (x, y) = view.canvas_point(event.position, window);
                view.bridge.push_input(InputEvent::PointerMoved { x, y });
            }))
            .on_hover(cx.listener(|view, hovered: &bool, _, _| {
                if !*hovered && view.pointer_input && !view.menu_open() {
                    view.bridge.push_input(InputEvent::PointerLeft);
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, _| {
                    if view.menu_open() {
                        return;
                    }
                    window.focus(&view.focus);
                    view.button_event(event.button, event.position, window, event.modifiers, true);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|view, event: &MouseDownEvent, window, _| {
                    if view.menu_open() {
                        return;
                    }
                    view.button_event(event.button, event.position, window, event.modifiers, true);
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|view, event: &MouseDownEvent, window, _| {
                    if view.menu_open() {
                        return;
                    }
                    view.button_event(event.button, event.position, window, event.modifiers, true);
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, event: &MouseUpEvent, window, _| {
                    if view.menu_open() {
                        return;
                    }
                    view.button_event(event.button, event.position, window, event.modifiers, false);
                }),
            )
            .on_mouse_up(
                MouseButton::Right,
                cx.listener(|view, event: &MouseUpEvent, window, _| {
                    if view.menu_open() {
                        return;
                    }
                    view.button_event(event.button, event.position, window, event.modifiers, false);
                }),
            )
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(|view, event: &MouseUpEvent, window, _| {
                    if view.menu_open() {
                        return;
                    }
                    view.button_event(event.button, event.position, window, event.modifiers, false);
                }),
            )
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, _, _| {
                let notches = match event.delta {
                    ScrollDelta::Lines(delta) => delta.y / LINES_PER_NOTCH,
                    ScrollDelta::Pixels(delta) => f32::from(delta.y) / PIXELS_PER_WHEEL_STEP,
                };
                if notches == 0.0 || !view.pointer_input || view.menu_open() {
                    return;
                }
                // A notched wheel moves one step per gesture; smooth scrolling passes as it comes.
                let now_ms = view.created.elapsed().as_millis() as u64;
                let steps = view.wheel_gate.pass(now_ms, notches);
                if steps != 0.0 {
                    // With Ctrl it turns a building being placed (task 165).
                    view.bridge.push_input(if event.modifiers.control {
                        InputEvent::TurnWheel { steps }
                    } else {
                        InputEvent::Wheel { steps }
                    });
                }
            }))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                view.key_down(event, window, cx);
                cx.notify();
            }))
            .on_key_up(cx.listener(|view, event: &KeyUpEvent, _, _| {
                if !view.pointer_input || view.menu_open() {
                    return;
                }
                let name = event.keystroke.key.as_str();
                let drive = view.bridge.in_control().then(|| Key::drive_key(name));
                if let Some(key) = drive.flatten().or_else(|| Key::from_name(name)) {
                    view.bridge.push_input(InputEvent::KeyUp(key));
                }
            }))
            .child(layout_probe)
            .child(picture)
            .children(overlay)
            .children(self.render_menu(cx))
    }
}

/// Small GPUI panel drawn above the frame image.
/// Keys that only modify others (a dialog waits for a real key).
fn is_modifier(key: &str) -> bool {
    matches!(
        key,
        "shift" | "control" | "alt" | "platform" | "function" | "capslock"
    )
}

fn stats_overlay(
    stats: RenderStats,
    scale: u32,
    shown_last_second: usize,
    sim: SimReport,
) -> impl IntoElement {
    div()
        .absolute()
        .top(px(150.0))
        .right(px(10.0))
        .px(px(10.0))
        .py(px(6.0))
        .rounded(px(4.0))
        .bg(rgba(0x0f151ccc))
        .text_color(rgb(0xe6edf5))
        .text_size(px(12.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(format!(
            "render {}x{} at {scale}%",
            stats.render_width, stats.render_height
        ))
        .child(format!(
            "{} rendered/s, {shown_last_second} shown/s",
            stats.frames_last_second
        ))
        .child(format!(
            "frame {:.1} ms avg, {:.1} ms max",
            stats.frame_ms_avg, stats.frame_ms_max
        ))
        .child(format!(
            "read-back {:.1} ms avg, {:.1} ms max",
            stats.readback_ms_avg, stats.readback_ms_max
        ))
        .child(format!(
            "tick {}, {:.1} ticks/s, {} entities",
            sim.tick, sim.ticks_per_second, sim.entities
        ))
        .children((sim.computers > 0).then(|| {
            format!(
                "{} computer players: think {:.2} ms avg, {:.2} ms max; {} orders, {} refused",
                sim.computers,
                f64::from(sim.think_us_avg) / 1000.0,
                f64::from(sim.think_us_max) / 1000.0,
                sim.computer_orders,
                sim.computer_rejected
            )
        }))
        .child("PgUp/PgDn: render scale, +/-: sim speed")
}

/// Evicts `image` from the GPU atlas two frames from now, once no frame can still reference it.
fn retire_image(window: &Window, image: Arc<RenderImage>) {
    window.on_next_frame(move |window, _| {
        window.on_next_frame(move |window, _| {
            let _ = window.drop_image(image);
        });
    });
}

// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Where this instance's windows open (task 198): `ROM_WINDOW_AT=x,y` puts the launcher, lobby
//! and match windows at that point of the desktop (a monitor's origin) instead of the middle of
//! the screen, and `ROM_WINDOW_SIZE=WxH` sizes the launcher and lobby. The game's own window
//! takes `--size`. Two instances on two monitors use it for a recorded session. GPUI's X11
//! display is the whole desktop and the window manager places a new window by itself (and
//! maximises a large one), so [`settle`] asks, once the window exists, for it to be moved to
//! the origin: one ordinary configure request for the app's own window, found by process id.

use gpui::{App, Bounds, Pixels, WindowBounds, point, px, size};

/// The point of the desktop the windows open at, from `ROM_WINDOW_AT=x,y`.
pub fn origin() -> Option<(f32, f32)> {
    parse_origin(&std::env::var("ROM_WINDOW_AT").ok()?)
}

/// The size of the launcher and the lobby, from `ROM_WINDOW_SIZE=WxH`.
pub fn window_size() -> Option<(f32, f32)> {
    parse_size(&std::env::var("ROM_WINDOW_SIZE").ok()?)
}

fn parse_origin(text: &str) -> Option<(f32, f32)> {
    let (x, y) = text.split_once(',')?;
    let (x, y) = (x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?);
    (x.abs() <= 32768.0 && y.abs() <= 32768.0).then_some((x, y))
}

fn parse_size(text: &str) -> Option<(f32, f32)> {
    let (w, h) = text.split_once('x')?;
    let (w, h) = (w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?);
    ((640.0..=7680.0).contains(&w) && (480.0..=4320.0).contains(&h)).then_some((w, h))
}

/// The window decorations to ask for: with `ROM_WINDOW_AT` set the window draws its own frame, so
/// the window manager neither adds a title bar nor maximises a large window (which would put it
/// on the monitor it chooses); otherwise the platform's choice.
pub fn decorations() -> Option<gpui::WindowDecorations> {
    origin().map(|_| gpui::WindowDecorations::Client)
}

/// The bounds of a window of `width` by `height`: at `ROM_WINDOW_AT` if it is set, else in the
/// middle of the screen.
pub fn bounds(width: Pixels, height: Pixels, cx: &App) -> WindowBounds {
    match origin() {
        Some((x, y)) => {
            WindowBounds::Windowed(Bounds::new(point(px(x), px(y)), size(width, height)))
        }
        None => WindowBounds::centered(size(width, height), cx),
    }
}

/// Asks the window manager to put this process's window titled `title` at `ROM_WINDOW_AT`, on
/// the monitor that point lies in. A thread looks for the window (by process id and title,
/// read-only queries) for a few seconds and sends one ordinary configure request for it. Does
/// nothing when `ROM_WINDOW_AT` is not set.
pub fn settle(title: &str) {
    let Some((x, y)) = origin() else {
        return;
    };
    let title = title.to_owned();
    let _ = std::thread::Builder::new()
        .name("place window".into())
        .spawn(move || {
            // Until the window stands on the monitor of the point (a request made before the window
            // manager has taken the window up may be lost, and it may place or maximise it
            // elsewhere), at most eight times.
            // The window manager takes the window up a little after it appears (and may then
            // place or maximise it elsewhere), so the first look is late; it must stand where
            // it should on two looks in a row.
            let mut right = 0;
            for _ in 0..12 {
                std::thread::sleep(std::time::Duration::from_millis(900));
                match place(&title, x as i32, y as i32) {
                    Some(true) => right += 1,
                    _ => right = 0,
                }
                if right >= 2 {
                    return;
                }
            }
        });
}

fn place(title: &str, x: i32, y: i32) -> Option<bool> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageEvent, ConfigureWindowAux, ConnectionExt, EventMask,
    };
    let (connection, screen) = x11rb::connect(None).ok()?;
    let root = connection.setup().roots.get(screen)?.root;
    let pid_atom = connection
        .intern_atom(false, b"_NET_WM_PID")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let name_atom = connection
        .intern_atom(false, b"_NET_WM_NAME")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let utf8 = connection
        .intern_atom(false, b"UTF8_STRING")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let mut pending = vec![root];
    while let Some(window) = pending.pop() {
        let Some(tree) = connection
            .query_tree(window)
            .ok()
            .and_then(|c| c.reply().ok())
        else {
            continue;
        };
        for child in tree.children {
            pending.push(child);
            let pid = connection
                .get_property(false, child, pid_atom, AtomEnum::CARDINAL, 0, 1)
                .ok()
                .and_then(|c| c.reply().ok())
                .and_then(|p| p.value32().and_then(|mut v| v.next()));
            if pid != Some(std::process::id()) {
                continue;
            }
            let name = connection
                .get_property(false, child, name_atom, utf8, 0, 256)
                .ok()
                .and_then(|c| c.reply().ok())
                .map(|p| String::from_utf8_lossy(&p.value).into_owned());
            if name.as_deref() == Some(title) {
                // Where is it now, and is it maximised? The window manager maximises a large
                // window on the monitor it chooses; the window is restored, moved to the
                // monitor of the point and maximised there (EWMH `_NET_WM_STATE` requests, as a
                // toolkit makes them for its own window).
                let at = connection
                    .translate_coordinates(child, root, 0, 0)
                    .ok()?
                    .reply()
                    .ok()?;
                let band = |v: i32| v.div_euclid(1080);
                let atom = |name: &[u8]| -> Option<u32> {
                    Some(connection.intern_atom(false, name).ok()?.reply().ok()?.atom)
                };
                let (state, vert, horz) = (
                    atom(b"_NET_WM_STATE")?,
                    atom(b"_NET_WM_STATE_MAXIMIZED_VERT")?,
                    atom(b"_NET_WM_STATE_MAXIMIZED_HORZ")?,
                );
                let maximised = connection
                    .get_property(false, child, state, AtomEnum::ATOM, 0, 16)
                    .ok()
                    .and_then(|c| c.reply().ok())
                    .and_then(|p| p.value32().map(|v| v.collect::<Vec<u32>>()))
                    .is_some_and(|atoms| atoms.contains(&vert) && atoms.contains(&horz));
                if std::env::var_os("ROM_WINDOW_DEBUG").is_some() {
                    eprintln!(
                        "placement: {title:?} is at y {} maximised {maximised} (want {y})",
                        at.dst_y
                    );
                }
                let here = band(i32::from(at.dst_y)) == band(y);
                let mask = EventMask::SUBSTRUCTURE_NOTIFY | EventMask::SUBSTRUCTURE_REDIRECT;
                let ask = |add: u32| -> Option<()> {
                    let event = ClientMessageEvent::new(32, child, state, [add, vert, horz, 1, 0]);
                    connection.send_event(false, root, mask, event).ok()?;
                    connection.flush().ok()
                };
                if here && maximised {
                    return Some(true);
                }
                if here {
                    ask(1)?;
                    return Some(false);
                }
                if maximised {
                    ask(0)?;
                }
                let aux = ConfigureWindowAux::new().x(x).y(y);
                connection.configure_window(child, &aux).ok()?;
                connection.flush().ok()?;
                return Some(false);
            }
        }
    }
    if std::env::var_os("ROM_WINDOW_DEBUG").is_some() {
        eprintln!(
            "placement: no window {title:?} of process {}",
            std::process::id()
        );
    }
    Some(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_origin_and_size_are_read_from_text() {
        assert_eq!(parse_origin("0,1080"), Some((0.0, 1080.0)));
        assert_eq!(parse_origin(" -1920, 0 "), Some((-1920.0, 0.0)));
        assert_eq!(parse_origin("10"), None);
        assert_eq!(parse_origin("a,b"), None);
        assert_eq!(parse_size("1920x1080"), Some((1920.0, 1080.0)));
        assert_eq!(parse_size("10x10"), None);
        assert_eq!(parse_size("1920"), None);
    }
}

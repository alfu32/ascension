// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The video recording (task 198): `--record-video <file>` writes the frames the render thread
//! finishes, at a fixed 30 frames a second, to an `ffmpeg` that encodes them. The pixels are the
//! game's own (the image the window shows), so nothing else on the desktop can be in the file.
//! The last frame is repeated when none is new and extra frames are dropped. `<file>.json` holds
//! the wall clock time (seconds since the epoch) of the first frame.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rom_render::RenderBridge;

/// Frames a second of the recording.
pub const FPS: u32 = 30;

/// A running recording; dropping it ends the file.
pub struct Recorder {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Recorder {
    /// Starts recording the frames of `bridge` to `path` (Matroska, x264 superfast crf 18; a new file `name.N.mkv` when the window changes size).
    pub fn start(bridge: &RenderBridge, path: &Path) -> Recorder {
        bridge.enable_frame_tap();
        let stop = Arc::new(AtomicBool::new(false));
        let (bridge, path, flag) = (bridge.clone(), path.to_owned(), Arc::clone(&stop));
        let thread = std::thread::Builder::new()
            .name("record video".into())
            .spawn(move || record(&bridge, &path, &flag))
            .ok();
        Recorder { stop, thread }
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn encoder(path: &PathBuf, width: u32, height: u32) -> Option<std::process::Child> {
    Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
        ])
        .args(["-video_size", &format!("{width}x{height}")])
        // Frames are stamped with the time they arrive, so a computer too busy to keep 30 a
        // second makes the picture hold (frames repeated), never run faster than the sound.
        .args([
            "-use_wallclock_as_timestamps",
            "1",
            "-i",
            "-",
            "-fps_mode",
            "cfr",
            "-r",
        ])
        .arg(FPS.to_string())
        .args([
            "-vf",
            "crop=trunc(iw/2)*2:trunc(ih/2)*2,format=yuv420p",
            "-c:v",
            "libx264",
            "-preset",
            "superfast",
        ])
        .args(["-crf", "18", "-g", &(FPS * 2).to_string()])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| crate::edition::report!("cannot start ffmpeg: {e}"))
        .ok()
}

/// The file of segment `n`: the path itself, then `name.1.mkv`, `name.2.mkv`, ...
fn segment_path(path: &Path, n: u32) -> PathBuf {
    if n == 0 {
        path.to_owned()
    } else {
        path.with_extension(format!("{n}.mkv"))
    }
}

fn record(bridge: &RenderBridge, path: &Path, stop: &AtomicBool) {
    let path = path.to_owned();
    let mut child: Option<std::process::Child> = None;
    let mut size = (0, 0);
    let mut segments = 0_u32;
    // The window may still be placed and maximised when the first frames come, or change size
    // later: a file keeps one size, and a new file (a segment) starts when the frames have
    // been of another size for half a second. Until then the old file gets the frame cropped or
    // padded.
    let (mut candidate, mut steady) = ((0, 0), 0_u32);
    let mut next = Instant::now();
    let mut canvas: Vec<u8> = Vec::new();
    let period = Duration::from_secs_f64(1.0 / f64::from(FPS));
    while !stop.load(Ordering::Acquire) {
        let now = Instant::now();
        if now < next {
            std::thread::sleep(next - now);
        }
        next += period;
        // Fell far behind (a stall): drop the frames that were missed rather than catch up.
        if Instant::now() > next + period * 4 {
            next = Instant::now() + period;
        }
        let Some(frame) = bridge.tapped_frame() else {
            continue;
        };
        let now_size = (frame.width, frame.height);
        steady = if now_size == candidate { steady + 1 } else { 0 };
        candidate = now_size;
        if now_size != size && steady >= FPS / 2 {
            if let Some(mut old) = child.take() {
                drop(old.stdin.take());
                let _ = old.wait();
            }
            size = now_size;
            let file = segment_path(&path, segments);
            child = encoder(&file, size.0, size.1);
            canvas = vec![0; size.0 as usize * size.1 as usize * 4];
            let wall = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64());
            let mut side = file.into_os_string();
            side.push(".json");
            let _ = std::fs::write(
                side,
                format!(
                    "{{\"start_wall\": {wall}, \"fps\": {FPS}, \"width\": {}, \"height\": {}}}\n",
                    size.0, size.1
                ),
            );
            segments += 1;
        }
        let Some(stdin) = child.as_mut().and_then(|c| c.stdin.as_mut()) else {
            continue;
        };
        let written = if now_size == size {
            stdin.write_all(frame.pixels.as_raw())
        } else {
            canvas.fill(0);
            let rows = frame.height.min(size.1) as usize;
            let columns = frame.width.min(size.0) as usize * 4;
            let (from, to) = (frame.width as usize * 4, size.0 as usize * 4);
            let raw = frame.pixels.as_raw();
            for row in 0..rows {
                canvas[row * to..row * to + columns]
                    .copy_from_slice(&raw[row * from..row * from + columns]);
            }
            stdin.write_all(&canvas)
        };
        if written.is_err() {
            return;
        }
    }
    if let Some(mut child) = child {
        drop(child.stdin.take());
        let _ = child.wait();
    }
}

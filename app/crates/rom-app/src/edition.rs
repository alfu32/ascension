// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The edition a program runs (task 199): its name, its window class, its render extension and
//! its sounds. Everything else (launcher, setup, network, saves, rules) is shared; editions
//! play together.

use std::sync::OnceLock;

use rom_audio::EditionSound;
use rom_render::ExtensionFactory;

/// What one program changes in the shared game: the community edition changes nothing.
#[derive(Clone)]
pub struct Edition {
    /// The game's name in the window titles, the in-match menu and the launcher's version line:
    /// "Ascension" for the community edition.
    pub name: String,
    /// The application id (task 207): the X11 window class (`WM_CLASS`) and the Wayland app id
    /// of the game's window, for desktop entries (`StartupWMClass`). The launcher, lobby and
    /// server windows add `-launcher`, `-lobby` and `-server`. "rise-of-man" for the community
    /// edition.
    pub app_id: String,
    /// Makes the render extension on the render thread.
    pub render: ExtensionFactory,
    /// Recorded sounds in place of the generated ones, and the mixer stage.
    pub sound: EditionSound,
}

impl Edition {
    /// The community edition's name.
    pub const COMMUNITY: &str = "Ascension";
    /// The community edition's application id, and the name its `--version`, usage and error
    /// messages begin with (the packaging checks compare them).
    pub const COMMUNITY_APP_ID: &str = "rise-of-man";

    /// The free download: every hook at its default.
    pub fn community() -> Edition {
        Edition {
            name: Edition::COMMUNITY.to_owned(),
            app_id: Edition::COMMUNITY_APP_ID.to_owned(),
            render: rom_render::extension::community(),
            sound: EditionSound::default(),
        }
    }

    /// Whether this is the community edition's name.
    pub fn is_community(&self) -> bool {
        self.name == Edition::COMMUNITY
    }

    /// The name `--version`, the usage and the error messages begin with (task 207): the
    /// edition's name, and "rise-of-man" for the community edition, as its packages expect.
    pub fn program(&self) -> &str {
        if self.is_community() {
            Edition::COMMUNITY_APP_ID
        } else {
            &self.name
        }
    }

    /// The application id of one of the game's other windows: `<app_id>-<window>`.
    pub fn window_id(&self, window: &str) -> String {
        format!("{}-{window}", self.app_id)
    }

    /// The version line of the launcher: the version, after the edition's name in any edition
    /// but the community's.
    pub fn version_line(&self) -> String {
        if self.is_community() {
            crate::args::VERSION.to_owned()
        } else {
            format!("{} {}", self.name, crate::args::VERSION)
        }
    }
}

impl std::fmt::Debug for Edition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Edition")
            .field("name", &self.name)
            .field("app_id", &self.app_id)
            .field("sound", &self.sound)
            .finish_non_exhaustive()
    }
}

static EDITION: OnceLock<Edition> = OnceLock::new();

/// Makes `edition` the process's edition; the first one installed stays.
pub(crate) fn install(edition: Edition) {
    let _ = EDITION.set(edition);
}

/// The process's edition: the community's until another is installed (tests).
pub(crate) fn current() -> &'static Edition {
    EDITION.get_or_init(Edition::community)
}

/// The process's program name ([`Edition::program`]), for messages.
pub(crate) fn program() -> &'static str {
    current().program()
}

/// Prints an error or warning on standard error after the edition's program name (task 207):
/// `rise-of-man: …` in the community edition.
macro_rules! report {
    ($($arg:tt)*) => {
        eprintln!("{}: {}", $crate::edition::program(), format_args!($($arg)*))
    };
}
pub(crate) use report;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_community_edition_keeps_its_name_and_version_line() {
        let community = Edition::community();
        assert_eq!(community.name, "Ascension");
        assert!(community.is_community() && community.sound.stage.is_none());
        assert!(community.sound.overrides.is_empty());
        assert_eq!(community.version_line(), crate::args::VERSION);
        assert_eq!(community.program(), "rise-of-man");
        assert_eq!(community.app_id, "rise-of-man");
        assert_eq!(community.window_id("launcher"), "rise-of-man-launcher");
        let other = Edition {
            name: "Ascension Test".into(),
            app_id: "ascension-test".into(),
            ..Edition::community()
        };
        assert!(!other.is_community());
        assert_eq!(other.program(), "Ascension Test");
        assert_eq!(other.window_id("lobby"), "ascension-test-lobby");
        assert_eq!(
            other.version_line(),
            format!("Ascension Test {}", crate::args::VERSION)
        );
    }
}

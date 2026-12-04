// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The edition a program runs (task 199): its name, its render extension and its sounds.
//! Everything else (launcher, setup, network, saves, rules) is shared; editions play together.

use std::sync::OnceLock;

use rom_audio::EditionSound;
use rom_render::ExtensionFactory;

/// What one program changes in the shared game: the community edition changes nothing.
#[derive(Clone)]
pub struct Edition {
    /// The game's name in the window titles, the in-match menu and the launcher's version line:
    /// "Ascension" for the community edition.
    pub name: String,
    /// Makes the render extension on the render thread.
    pub render: ExtensionFactory,
    /// Recorded sounds in place of the generated ones, and the mixer stage.
    pub sound: EditionSound,
}

impl Edition {
    /// The community edition's name.
    pub const COMMUNITY: &str = "Ascension";

    /// The free download: every hook at its default.
    pub fn community() -> Edition {
        Edition {
            name: Edition::COMMUNITY.to_owned(),
            render: rom_render::extension::community(),
            sound: EditionSound::default(),
        }
    }

    /// Whether this is the community edition's name.
    pub fn is_community(&self) -> bool {
        self.name == Edition::COMMUNITY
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
        let other = Edition {
            name: "Ascension Test".into(),
            ..Edition::community()
        };
        assert!(!other.is_community());
        assert_eq!(
            other.version_line(),
            format!("Ascension Test {}", crate::args::VERSION)
        );
    }
}

// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! Game versions (`docs/server-fleet.md` section 4): the binaries `bin/rom-<version>` built on
//! this host.

use crate::layout::{Layout, valid_version};

/// The built versions, oldest first.
pub fn built(layout: &Layout) -> Vec<String> {
    let mut versions: Vec<String> = std::fs::read_dir(layout.bin())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_str()?.to_owned();
            let version = name.strip_prefix("rom-")?;
            (valid_version(version) && entry.path().is_file()).then(|| version.to_owned())
        })
        .collect();
    versions.sort_by_key(|v| key(v));
    versions
}

/// A version's numbers, for ordering.
pub fn key(version: &str) -> Vec<u64> {
    version.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

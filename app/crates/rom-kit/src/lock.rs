// Copyright (c) 2026 alfu32. All rights reserved. See LICENSE in the repository root.
//! The lock on the approved kit models (task 177): the models made in code from the part kit
//! (the drop pod of task 174, the lift engine of task 170) are not in the model book, so
//! `docs/art/approved.toml` does not cover them. Each approved one is listed here with the
//! fingerprint of its baked geometry; a test fails when it changes. Change a fingerprint only
//! with the owner's say-so.

use crate::models::{ModelLook, bake_model};

/// The approved kit models: id and fingerprint of the baked near and far geometry, written as
/// `approved.toml` writes it (16 hexadecimal digits).
pub const APPROVED_KIT: &[(&str, &str)] = &[
    // Task 170, the lift engine under a building in the air.
    ("kit.lift_engine", "9cd8d9895a0dc475"),
    // Task 174, the drop pod: falling, then its opening stages (review round 23).
    ("kit.drop_pod_hot", "0f816d278a0c10fc"),
    ("kit.drop_pod", "901f9f1698321408"),
    ("kit.drop_pod_20", "e3827d313e3c55c4"),
    ("kit.drop_pod_40", "f0823c39a4271c04"),
    ("kit.drop_pod_60", "0face681c96b024b"),
    ("kit.drop_pod_80", "f84b93d2bab9f5fa"),
    ("kit.drop_pod_open", "a7721a5d6e1e67ca"),
];

/// Every model made from the part kit in code: the lift engine, then the drop pods.
pub fn kit_models() -> Vec<ModelLook> {
    std::iter::once(crate::engines::lift_engine())
        .chain(crate::pods::drop_pods())
        .collect()
}

/// The fingerprint of `look` as [`APPROVED_KIT`] writes it.
pub fn fingerprint(look: &ModelLook) -> String {
    format!("{:016x}", bake_model(&look.spec).fingerprint())
}

/// The approved kit models whose fingerprint no longer matches (or which are gone), each with
/// the old and new fingerprint.
pub fn changed(models: &[ModelLook]) -> Vec<String> {
    APPROVED_KIT
        .iter()
        .filter_map(
            |&(id, locked)| match models.iter().find(|m| m.id == id).map(fingerprint) {
                Some(now) if now == locked => None,
                Some(now) => Some(format!("{id}: approved {locked}, now {now}")),
                None => Some(format!("{id}: approved {locked}, model gone")),
            },
        )
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approved_kit_models_are_unchanged() {
        let changed = changed(&kit_models());
        assert!(
            changed.is_empty(),
            "approved kit models changed (update APPROVED_KIT only with the owner's say-so):\n{}",
            changed.join("\n")
        );
    }

    #[test]
    fn the_lock_covers_the_drop_pod_and_the_lift_engine_and_catches_a_change() {
        let models = kit_models();
        assert_eq!(APPROVED_KIT.len(), models.len());
        for model in &models {
            assert!(
                APPROVED_KIT.iter().any(|(id, _)| *id == model.id),
                "{}",
                model.id
            );
        }
        assert!(APPROVED_KIT.iter().all(|(_, f)| f.len() == 16));
        // A pod short of one part is no longer the approved one; a missing model is gone.
        let mut moved = models.clone();
        let pod = moved
            .iter_mut()
            .find(|m| m.id == crate::pods::DROP_POD_OPEN_ID)
            .unwrap();
        std::sync::Arc::make_mut(&mut pod.spec).parts.pop();
        let now = changed(&moved);
        assert_eq!(now.len(), 1, "{now:?}");
        assert!(now[0].starts_with("kit.drop_pod_open: approved a7721a5d6e1e67ca, now "));
        let gone = changed(&models[1..]);
        assert_eq!(
            gone,
            vec!["kit.lift_engine: approved 9cd8d9895a0dc475, model gone"]
        );
    }
}

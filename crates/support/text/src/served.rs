//! The families a native program brings for the scripts the kit's fonts lack
//! (`kition_photo_kit::add_font`). The font database puts each in its fallback stack once it has a
//! face of it. The fonts of the kit and of the host are in [`crate::package`] and [`crate::lent`].

use std::sync::{Mutex, MutexGuard, PoisonError};

static FAMILIES: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn families() -> MutexGuard<'static, Vec<String>> {
    FAMILIES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Type falls back to `family` for a character the kit's fonts lack, once the database has it.
pub fn add_script_fallback(family: &str) {
    let mut families = families();
    if !families.iter().any(|have| have == family) {
        families.push(family.to_owned());
    }
}

/// The families added, in the order they stand in.
pub fn script_fallback_families() -> Vec<String> {
    families().clone()
}

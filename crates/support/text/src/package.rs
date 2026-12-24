//! The fonts that are files of the kit's package in a page, not compiled in (Kition platform E9c):
//! Droid Sans Fallback, Smiley Sans, Noto Sans SC and NanumGothic, 16 MB together. The engine knows
//! their names and characters before it has them, picks a face as if it had all four, and asks for
//! the file of the one a text needs ([`wanted`]). Until it came the text is laid out with what is
//! there and not drawn; a layer whose pixels were made so is told by its text ([`drawn_without`]),
//! to be drawn again. A native build has its fonts compiled in ([`crate::KITION_FONTS`]) and none
//! of this.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

use kition_fontbook::kition_fonts::{DROID_SANS_FALLBACK_FULL, NANUM_GOTHIC_REGULAR, SMILEY_SANS_OBLIQUE};
use kition_fontbook::{Package, PackagedFont};

use crate::fonts::FaceInfo;

mod noto_sans_sc;
pub use noto_sans_sc::NOTO_SANS_SC_REGULAR;

/// The package's fonts in the order they stand in for characters a text's own font lacks, after the
/// families each script prefers ([`crate::fonts::fallback_candidates`]). NanumGothic is last: it
/// draws Korean, which none of the others has, and nothing they draw changes.
static FONTS: [&PackagedFont; 4] = [&DROID_SANS_FALLBACK_FULL, &SMILEY_SANS_OBLIQUE, &NOTO_SANS_SC_REGULAR, &NANUM_GOTHIC_REGULAR];
/// Their PostScript names, which a PSD names its fonts by.
const POSTSCRIPT: [&str; 4] = ["DroidSansFallback", "SmileySans-Oblique", "NotoSansSC-Regular", "NanumGothic"];

static FILES: Mutex<Package> = Mutex::new(Package::new(&FONTS));
/// The texts whose pixels were made while a font of theirs was still to come.
static DRAWN_WITHOUT: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Whether this process has them as files: in a page.
static IN_USE: AtomicBool = AtomicBool::new(cfg!(target_arch = "wasm32"));

fn files() -> MutexGuard<'static, Package> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn texts_drawn_without() -> MutexGuard<'static, BTreeSet<String>> {
    DRAWN_WITHOUT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The package's font files, in fallback order.
pub fn file_names() -> impl Iterator<Item = &'static str> {
    FONTS.iter().map(|font| font.file)
}

/// Their families, in fallback order; none in a build with its fonts compiled in.
pub(crate) fn families() -> impl Iterator<Item = &'static str> {
    FONTS.iter().filter(|_| IN_USE.load(Ordering::Relaxed)).map(|font| font.family)
}

/// Whether a file of the package is still to come.
pub fn awaits() -> bool {
    IN_USE.load(Ordering::Relaxed) && files().fonts().any(|(_, _, to_come)| to_come)
}

/// The place in the package of `family`, when its file is still to come.
pub(crate) fn to_come(family: &str) -> Option<usize> {
    if !IN_USE.load(Ordering::Relaxed) {
        return None;
    }
    files().fonts().find(|(_, font, to_come)| *to_come && font.family.eq_ignore_ascii_case(family)).map(|(at, _, _)| at)
}

/// The families whose files are still to come.
pub(crate) fn families_to_come() -> Vec<&'static str> {
    if !IN_USE.load(Ordering::Relaxed) {
        return Vec::new();
    }
    files().fonts().filter(|(_, _, to_come)| *to_come).map(|(_, font, _)| font.family).collect()
}

/// Whether the font at `at` has `c`.
pub(crate) fn covers(at: usize, c: char) -> bool {
    FONTS.get(at).is_some_and(|font| font.covers(c))
}

/// The face the font at `at` has, as [`crate::FontDb::faces`] tells it once the file came.
pub(crate) fn face(at: usize) -> Option<FaceInfo> {
    let font = FONTS.get(at)?;
    Some(FaceInfo {
        family: font.family.to_owned(),
        style: font.style.to_owned(),
        postscript_name: POSTSCRIPT.get(at).map(|name| (*name).to_owned()),
        weight: f32::from(font.weight),
        italic: font.italic,
        axes: Vec::new(),
    })
}

/// A text is laid out with the font at `at`; answers its family when the file is still to come.
pub(crate) fn want(at: usize) -> Option<&'static str> {
    files().want(at);
    let font = FONTS.get(at)?;
    to_come(font.family).map(|_| font.family)
}

/// The files of the package that text needs and that have not come, by name.
pub fn wanted() -> Vec<String> {
    files().wanted().into_iter().map(str::to_owned).collect()
}

/// Asks for the files that `texts` need before they are laid out, and answers their families. A
/// text that is the name of a family of the package (a command's `fontFamily`) asks for that one;
/// a character none of those has, for the first of the fallback faces that has it.
pub fn want_for<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<&'static str> {
    if !awaits() {
        return Vec::new();
    }
    let mut characters = BTreeSet::new();
    let mut needed = BTreeSet::new();
    let mut named = Vec::new();
    for text in texts {
        if let Some(font) = FONTS.iter().find(|font| font.family.eq_ignore_ascii_case(text)) {
            named.push(*font);
            needed.extend(to_come(text));
        } else if !text.is_ascii() {
            characters.extend(text.chars().filter(|c| !c.is_ascii()));
        }
    }
    characters.retain(|c| !named.iter().any(|font| font.covers(*c)));
    if !characters.is_empty() {
        let mut text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
        needed.extend(text.fonts.awaited("", characters).into_values());
    }
    needed.into_iter().filter_map(want).collect()
}

/// Adds a file of the package; `bytes` is empty when it could not be read, and the engine does
/// without it then. Answers the families it added.
pub fn add(file: &str, bytes: Vec<u8>) -> Vec<String> {
    if files().settle(file).is_none() {
        return Vec::new();
    }
    let mut text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
    if bytes.is_empty() {
        text.fonts.refresh_generics();
        return Vec::new();
    }
    text.fonts.register_font_data(bytes)
}

/// A font file of `size` bytes with these `families` came by another way (the Type tool's served
/// fonts): one of the package is not asked for again.
pub fn came(families: &[String], size: usize) {
    let font = FONTS.iter().find(|font| font.size as usize == size && families.iter().any(|family| family == font.family));
    let settled = font.and_then(|font| files().settle(font.file));
    if settled.is_some() {
        crate::shared().lock().unwrap_or_else(PoisonError::into_inner).fonts.refresh_generics();
    }
}

/// The pixels of a type layer with `text` were made, with a font of its still to come (`awaits`) or
/// with all of them.
pub fn drawn(text: &str, awaits: bool) {
    let mut without = texts_drawn_without();
    if awaits {
        without.insert(text.to_owned());
    } else if !without.is_empty() {
        without.remove(text);
    }
}

/// The texts whose pixels were made while a font of theirs was still to come: their layers are drawn
/// again once it came.
pub fn drawn_without() -> BTreeSet<String> {
    texts_drawn_without().clone()
}

/// Has this process use the fonts a page has: the bundled ones, and the package's as files still to
/// come. For the tests, before anything is laid out.
#[doc(hidden)]
pub fn as_in_a_page() {
    crate::no_system_access();
    IN_USE.store(true, Ordering::Relaxed);
    *files() = Package::new(&FONTS);
    texts_drawn_without().clear();
    crate::shared().lock().unwrap_or_else(PoisonError::into_inner).fonts = crate::FontDb::bundled();
}

//! The fonts installed where the host runs, which it lends (Kition platform E9b): the engine never
//! looks for one itself. A lent face draws only type that names its family, in any of the font's
//! languages, and goes before a font of the kit with the same name. A character it lacks is drawn as
//! in every other font, with one of the kit's ([`crate::FontDb`]), so an image looks the same
//! whatever was open before it.
//!
//! Type drawn before its font was lent is noted ([`came_since_drawn`]), to be drawn again.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};

use kition_fontbook::kition_fonts::INTER_REGULAR;
use kition_fontbook::{Face, Family, Fontbook};
use kition_photo_doc::TextLayer;

/// The faces lent and the families that can be, for the life of the process.
static BOOK: Fontbook = Fontbook::new();
/// The type layers drawn lately.
static DRAWN: Mutex<Drawn> = Mutex::new(Drawn { layers: VecDeque::new(), bytes: 0 });

/// Type layers whose pixels were made, the latest last.
struct Drawn {
    layers: VecDeque<DrawnLayer>,
    /// The length of their texts together.
    bytes: usize,
}

struct DrawnLayer {
    text: String,
    families: Vec<String>,
    /// How many faces were lent by then.
    faces: usize,
}

/// How much text [`Drawn`] keeps: a font comes soon after type was set in it.
const MAX_BYTES: usize = 1 << 20;

fn lately() -> MutexGuard<'static, Drawn> {
    DRAWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A family's name without what a PostScript name leaves out: an image made in other software names
/// `SimSun` only as the face `SimSun`, which is read as `Sim Sun`.
fn compact(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, ' ' | '-')).flat_map(char::to_lowercase).collect()
}

fn is_of(face: &Face, family: &str) -> bool {
    face.is_named(family) || compact(face.family()) == compact(family)
}

/// Adds the font files the host lent, each with the indices of its faces to add (every one when it
/// lists none), all at once. Answers how many faces were new.
pub fn add(files: Vec<(Vec<u8>, Vec<u32>)>) -> usize {
    let mut text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
    let added = BOOK.lend(files);
    if added > 0 {
        text.fonts.lent_changed();
    }
    added
}

/// The families the host can lend, each with its name in the person's language when it has one.
pub fn set_lendable(families: impl IntoIterator<Item = (String, Option<String>)>) {
    let mut text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
    BOOK.set_lendable(families.into_iter().map(|(name, local_name)| Family { name, local_name }).collect());
    text.fonts.lent_changed();
}

/// The faces lent of `family`.
pub(crate) fn faces(family: &str) -> Vec<&'static Face> {
    BOOK.faces().into_iter().filter(|face| is_of(face, family)).collect()
}

/// The name to ask the host for `family` by: the one it lists the family with, else `family`.
pub fn name_to_ask(family: &str) -> String {
    let listed = || BOOK.lendable().into_iter().map(|listed| listed.name).find(|name| compact(name) == compact(family));
    if BOOK.can_lend(family) { family.to_owned() } else { listed().unwrap_or_else(|| family.to_owned()) }
}

/// Whether type of `family` may be drawn with a face the host lends: it can lend the family, or the
/// kit has none of that name.
pub fn may_come(family: &str) -> bool {
    let of_kit = || std::iter::once(&INTER_REGULAR).chain(crate::package::FONTS).any(|font| font.family.eq_ignore_ascii_case(family));
    !family.is_empty() && (BOOK.can_lend(&name_to_ask(family)) || !of_kit())
}

/// The families the host can lend or lent.
pub(crate) fn families() -> Vec<String> {
    let lent = BOOK.faces().into_iter().map(|face| face.family().to_owned());
    BOOK.lendable().into_iter().map(|family| family.name).chain(lent).collect()
}

fn families_of(layer: &TextLayer) -> Vec<String> {
    let mut families: Vec<String> = layer.char_runs().into_iter().map(|run| run.style.font_family).collect();
    families.sort_unstable();
    families.dedup();
    families
}

/// The pixels of `layer` were made.
pub fn drawn(layer: &TextLayer) {
    let families = families_of(layer);
    let faces = BOOK.faces().len();
    let mut lately = lately();
    if let Some(at) = lately.layers.iter().position(|drawn| drawn.text == layer.text && drawn.families == families) {
        lately.layers.remove(at);
        lately.bytes -= layer.text.len();
    }
    lately.bytes += layer.text.len();
    lately.layers.push_back(DrawnLayer { text: layer.text.clone(), families, faces });
    while lately.bytes > MAX_BYTES {
        let Some(oldest) = lately.layers.pop_front() else { break };
        lately.bytes -= oldest.text.len();
    }
}

/// Whether the pixels of `layer` were made here before a face of one of its families was lent: it is
/// drawn again.
pub fn came_since_drawn(layer: &TextLayer) -> bool {
    let faces = BOOK.faces();
    if faces.is_empty() {
        return false;
    }
    let families = families_of(layer);
    let before = lately().layers.iter().find(|drawn| drawn.text == layer.text && drawn.families == families).map(|drawn| drawn.faces);
    before.is_some_and(|before| faces.iter().skip(before).any(|face| families.iter().any(|family| is_of(face, family))))
}

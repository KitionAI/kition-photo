//! The fonts the kit brings (Kition platform E9c), all but the one compiled in ([`crate::fonts`]):
//! files that `resources.lock.json` lists and the host brings, to a page and to `kition-photo` alike.
//! The engine knows their names and characters before it has them, picks a face as if it had them
//! all, and asks for the file of the one a text needs ([`wanted`]). Until it came the text is laid
//! out with what is there and not drawn; a layer whose pixels were made so is told by its text
//! ([`drawn_without`]), to be drawn again.
//!
//! The tests that draw without a host have them all from the start, read from where the repository
//! has them (feature `from-repository`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use kition_fontbook::kition_fonts::{
    ARIMO_ITALIC_VARIABLE, ARIMO_VARIABLE, BIZUD_MINCHO_REGULAR, BIZUDP_GOTHIC_REGULAR, BRICOLAGE_GROTESQUE_VARIABLE, CALADEA_BOLD,
    CALADEA_BOLD_ITALIC, CALADEA_ITALIC, CALADEA_REGULAR, CARLITO_BOLD, CARLITO_BOLD_ITALIC, CARLITO_ITALIC, CARLITO_REGULAR, COUSINE_BOLD,
    COUSINE_BOLD_ITALIC, COUSINE_ITALIC, COUSINE_REGULAR, DROID_SANS_FALLBACK_FULL, INTER_MEDIUM, INTER_REGULAR, INTER_SEMI_BOLD,
    JET_BRAINS_MONO_REGULAR, LORA_VARIABLE, MA_SHAN_ZHENG_REGULAR, NANUM_GOTHIC_REGULAR, NOTO_SANS_ARABIC_VARIABLE, NOTO_SANS_SC_REGULAR,
    SHIPPORI_MINCHO_REGULAR, SMILEY_SANS_OBLIQUE, TINOS_BOLD, TINOS_BOLD_ITALIC, TINOS_ITALIC, TINOS_REGULAR,
};
use kition_fontbook::{Package, PackagedFont};

use crate::fonts::FaceInfo;

/// How many of [`FONTS`], the first ones, stand in for characters a text's own font lacks, after the
/// families each script prefers ([`crate::fonts::fallback_candidates`]) and in this order.
/// NanumGothic is last: it draws Korean, which none of the others has, and nothing they draw changes.
const STAND_INS: usize = 4;
/// How many there are.
const COUNT: usize = 32;
/// The fonts, by their place: those of the kit's own designs, then the other families the Type tool offers.
pub static FONTS: [&PackagedFont; COUNT] = [
    &DROID_SANS_FALLBACK_FULL,
    &SMILEY_SANS_OBLIQUE,
    &NOTO_SANS_SC_REGULAR,
    &NANUM_GOTHIC_REGULAR,
    &INTER_MEDIUM,
    &INTER_SEMI_BOLD,
    &JET_BRAINS_MONO_REGULAR,
    &ARIMO_VARIABLE,
    &ARIMO_ITALIC_VARIABLE,
    &CARLITO_REGULAR,
    &CARLITO_BOLD,
    &CARLITO_ITALIC,
    &CARLITO_BOLD_ITALIC,
    &BRICOLAGE_GROTESQUE_VARIABLE,
    &LORA_VARIABLE,
    &TINOS_REGULAR,
    &TINOS_BOLD,
    &TINOS_ITALIC,
    &TINOS_BOLD_ITALIC,
    &CALADEA_REGULAR,
    &CALADEA_BOLD,
    &CALADEA_ITALIC,
    &CALADEA_BOLD_ITALIC,
    &COUSINE_REGULAR,
    &COUSINE_BOLD,
    &COUSINE_ITALIC,
    &COUSINE_BOLD_ITALIC,
    &MA_SHAN_ZHENG_REGULAR,
    &SHIPPORI_MINCHO_REGULAR,
    &BIZUD_MINCHO_REGULAR,
    &BIZUDP_GOTHIC_REGULAR,
    &NOTO_SANS_ARABIC_VARIABLE,
];
/// Their PostScript names, which a PSD names its fonts by.
const POSTSCRIPT: [&str; COUNT] = [
    "DroidSansFallback",
    "SmileySans-Oblique",
    "NotoSansSC-Regular",
    "NanumGothic",
    "Inter-Medium",
    "Inter-SemiBold",
    "JetBrainsMono-Regular",
    "Arimo-Regular",
    "Arimo-Italic",
    "Carlito-Regular",
    "Carlito-Bold",
    "Carlito-Italic",
    "Carlito-BoldItalic",
    "BricolageGrotesque-96ptExtraBold",
    "Lora-Regular",
    "Tinos-Regular",
    "Tinos-Bold",
    "Tinos-Italic",
    "Tinos-BoldItalic",
    "Caladea-Regular",
    "Caladea-Bold",
    "Caladea-Italic",
    "Caladea-BoldItalic",
    "Cousine-Regular",
    "Cousine-Bold",
    "Cousine-Italic",
    "Cousine-BoldItalic",
    "MaShanZheng-Regular",
    "ShipporiMincho-Regular",
    "BIZUDMincho-Regular",
    "BIZUDPGothic-Regular",
    "NotoSansArabic-Regular",
];

/// An axis of a variable font: its tag, and its least, usual and greatest value.
type Axis = (&'static str, f32, f32, f32);
/// The axes of the variable ones, by PostScript name.
const AXES: [(&str, &[Axis]); 5] = [
    ("Arimo-Regular", &[("wght", 400.0, 400.0, 700.0)]),
    ("Arimo-Italic", &[("wght", 400.0, 400.0, 700.0)]),
    ("BricolageGrotesque-96ptExtraBold", &[("opsz", 12.0, 96.0, 96.0), ("wght", 200.0, 800.0, 800.0), ("wdth", 75.0, 100.0, 100.0)]),
    ("Lora-Regular", &[("wght", 400.0, 400.0, 700.0)]),
    ("NotoSansArabic-Regular", &[("wght", 100.0, 400.0, 900.0), ("wdth", 62.5, 100.0, 100.0)]),
];

/// Which files the engine asked for, and those it got.
struct Files {
    package: Package,
    /// The files that came, by place; one that could not be read is not among them.
    came: BTreeMap<usize, Arc<Vec<u8>>>,
}

impl Files {
    const fn new() -> Self {
        Self { package: Package::new(&FONTS), came: BTreeMap::new() }
    }

    /// The fonts that are here or still to come, each with its place and whether it is to come.
    fn fonts(&self) -> impl Iterator<Item = (usize, &'static PackagedFont, bool)> + '_ {
        self.package.fonts().filter(|(at, _, to_come)| *to_come || self.came.contains_key(at))
    }
}

static FILES: Mutex<Files> = Mutex::new(Files::new());
/// The texts whose pixels were made while a font of theirs was still to come.
static DRAWN_WITHOUT: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// Whether this process gets them from its host, once type needs one.
static FROM_HOST: AtomicBool = AtomicBool::new(cfg!(not(feature = "from-repository")));

fn files() -> MutexGuard<'static, Files> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn from_host() -> bool {
    FROM_HOST.load(Ordering::Relaxed)
}

fn texts_drawn_without() -> MutexGuard<'static, BTreeSet<String>> {
    DRAWN_WITHOUT.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The files of the fonts that stand in for the characters of others, in that order.
pub fn file_names() -> impl Iterator<Item = &'static str> {
    FONTS.iter().take(STAND_INS).map(|font| font.file)
}

/// Their families.
pub(crate) fn stand_ins() -> impl Iterator<Item = &'static str> {
    FONTS.iter().take(STAND_INS).map(|font| font.family)
}

/// Whether a file is still to come.
pub fn awaits() -> bool {
    from_host() && files().fonts().any(|(_, _, to_come)| to_come)
}

/// The place of the font that type of `family` at `weight`, upright or italic, is set in, when its
/// file is still to come: the one that is matched when every file is here.
pub(crate) fn to_come(family: &str, weight: u16, italic: bool) -> Option<usize> {
    if !from_host() {
        return None;
    }
    let files = files();
    let compiled_in = std::iter::once((None, &INTER_REGULAR));
    let fonts = files.fonts().map(|(at, font, to_come)| (to_come.then_some(at), font)).chain(compiled_in);
    let of_family = fonts.filter(|(_, font)| font.family.eq_ignore_ascii_case(family));
    of_family.min_by_key(|(_, font)| mismatch(font, weight, italic)).and_then(|(to_come, _)| to_come)
}

/// How far a font is from type of `weight`, upright or italic: a variable one goes to the weight.
fn mismatch(font: &PackagedFont, weight: u16, italic: bool) -> (bool, (u8, u16)) {
    let has = font.weights.map_or(font.weight, |(lightest, heaviest)| weight.clamp(lightest, heaviest.max(lightest)));
    (font.italic != italic, distance(has, weight))
}

/// How far a font of weight `has` is from the weight `wanted`, as faces are matched: from regular to
/// medium the next heavier one up to medium goes first, under it a lighter one, over it a heavier one.
fn distance(has: u16, wanted: u16) -> (u8, u16) {
    let regular_to_medium = (400..=500).contains(&wanted);
    let first = if regular_to_medium { has >= wanted && has <= 500 } else { (has >= wanted) == (wanted > 500) };
    let second = !regular_to_medium || has < wanted;
    (
        if first || has == wanted {
            0
        } else if second {
            1
        } else {
            2
        },
        has.abs_diff(wanted),
    )
}

/// Whether a font of `family` is still to come.
pub(crate) fn has_to_come(family: &str) -> bool {
    !fonts_to_come(family).is_empty()
}

/// The families with fonts still to come.
pub(crate) fn families_to_come() -> Vec<&'static str> {
    if !from_host() {
        return Vec::new();
    }
    files().fonts().filter(|(_, _, to_come)| *to_come).map(|(_, font, _)| font.family).collect()
}

/// Whether the font at `at` has `c`.
pub(crate) fn covers(at: usize, c: char) -> bool {
    FONTS.get(at).is_some_and(|font| font.covers(c))
}

/// The fonts of `family` still to come.
pub(crate) fn fonts_to_come(family: &str) -> Vec<&'static PackagedFont> {
    if !from_host() {
        return Vec::new();
    }
    files().fonts().filter(|(_, font, to_come)| *to_come && font.family.eq_ignore_ascii_case(family)).map(|(_, font, _)| font).collect()
}

/// Their faces, as [`crate::FontDb::faces`] tells them once their files came.
pub(crate) fn faces_to_come(family: &str) -> Vec<FaceInfo> {
    fonts_to_come(family).into_iter().map(face).collect()
}

fn face(font: &PackagedFont) -> FaceInfo {
    let at = FONTS.iter().position(|of_kit| of_kit.file == font.file);
    let name = at.and_then(|at| POSTSCRIPT.get(at)).copied();
    let axes: &[Axis] = AXES.iter().find(|(of, _)| Some(*of) == name).map_or(&[], |(_, axes)| *axes);
    FaceInfo {
        family: font.family.to_owned(),
        style: font.style.to_owned(),
        postscript_name: name.map(str::to_owned),
        weight: f32::from(font.weight),
        italic: font.italic,
        axes: axes.iter().map(|(tag, least, usual, greatest)| ((*tag).to_owned(), *least, *usual, *greatest)).collect(),
    }
}

/// The place of `face` among the kit's fonts, whichever file came first; `None` for another.
pub(crate) fn place(face: &FaceInfo) -> Option<usize> {
    POSTSCRIPT.iter().position(|name| face.postscript_name.as_deref() == Some(name))
}

/// A text is laid out with the font at `at`; answers its family when the file is still to come.
pub(crate) fn want(at: usize) -> Option<&'static str> {
    let mut files = files();
    files.package.want(at);
    files.package.fonts().find(|(place, _, to_come)| *place == at && *to_come).map(|(_, font, _)| font.family)
}

/// The files that text needs and that have not come, by name (`<group>/<file>`).
pub fn wanted() -> Vec<String> {
    files().package.wanted().into_iter().map(str::to_owned).collect()
}

/// [`want_for_styles`] for upright type of the usual weight.
pub fn want_for<'a>(texts: impl IntoIterator<Item = &'a str>) -> Vec<&'static str> {
    want_for_styles(texts, [(INTER_REGULAR.weight, false)])
}

/// Asks for the files that `texts` need before they are laid out, and answers their families. A
/// text that is the name of a family of the kit (a command's `fontFamily`) asks for its font of each
/// weight and slant of `styles`, and the name a PSD has for a face for that one; a character none of
/// those has, for the first of the fallback faces that has it.
pub fn want_for_styles<'a>(texts: impl IntoIterator<Item = &'a str>, styles: impl IntoIterator<Item = (u16, bool)>) -> Vec<&'static str> {
    if !awaits() {
        return Vec::new();
    }
    let styles: BTreeSet<(u16, bool)> = styles.into_iter().collect();
    let mut characters = BTreeSet::new();
    let mut needed = BTreeSet::new();
    let (mut named, mut lent) = (Vec::new(), Vec::new());
    for text in texts {
        let faces = crate::lent::faces(text);
        if !faces.is_empty() {
            lent.extend(faces);
        } else if let Some(font) = FONTS.iter().find(|font| font.family.eq_ignore_ascii_case(text)) {
            named.push(*font);
            needed.extend(styles.iter().filter_map(|(weight, italic)| to_come(text, *weight, *italic)));
        } else if let Some(at) = POSTSCRIPT.iter().position(|name| *name == text) {
            needed.insert(at);
        } else if !text.is_ascii() {
            characters.extend(text.chars().filter(|c| !c.is_ascii()));
        }
    }
    characters.retain(|c| !named.iter().any(|font| font.covers(*c)) && !lent.iter().any(|face| face.covers(*c)));
    if !characters.is_empty() {
        let mut text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
        for (weight, italic) in styles {
            needed.extend(text.fonts.awaited("", weight, italic, characters.iter().copied()).into_values());
        }
    }
    let mut families: Vec<&str> = needed.into_iter().filter_map(want).collect();
    families.dedup();
    families
}

/// Adds a file; `bytes` is empty when it could not be read, and the engine does without it then.
/// Answers the families it added.
pub fn add(file: &str, bytes: Vec<u8>) -> Vec<String> {
    let mut text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
    let mut files = files();
    let Some(at) = files.package.settle(file) else { return Vec::new() };
    let bytes = Arc::new(bytes);
    if !bytes.is_empty() {
        files.came.insert(at, bytes.clone());
    }
    drop(files);
    if bytes.is_empty() {
        text.fonts.refresh_generics();
        return Vec::new();
    }
    text.fonts.register_file(bytes)
}

/// A font file with these `families` came by another way (the Type tool's list): one of the kit's
/// fonts is not asked for again.
pub fn came(families: &[String], bytes: &[u8]) {
    let same = |font: &&PackagedFont| font.size as usize == bytes.len() && families.iter().any(|family| family == font.family);
    let Some(font) = FONTS.iter().copied().find(same) else { return };
    let mut text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
    let mut files = files();
    let Some(at) = files.package.settle(font.file) else { return };
    files.came.insert(at, Arc::new(bytes.to_vec()));
    drop(files);
    text.fonts.refresh_generics();
}

/// The files that are here: those that came from the host, or those of the repository.
pub(crate) fn here() -> impl Iterator<Item = Arc<Vec<u8>>> {
    here_by_place().into_iter().map(|(_, file)| file)
}

fn here_by_place() -> Vec<(usize, Arc<Vec<u8>>)> {
    #[cfg(feature = "from-repository")]
    if !from_host() {
        return repository_files().iter().cloned().enumerate().collect();
    }
    files().came.iter().map(|(at, file)| (*at, file.clone())).collect()
}

/// [`here`], in the order the fonts stand in for one another: for an importer that looks for a face
/// itself.
pub fn here_by_fallback() -> Vec<Arc<Vec<u8>>> {
    let text = crate::shared().lock().unwrap_or_else(PoisonError::into_inner);
    let rank = |at: usize| FONTS.get(at).and_then(|font| text.fonts.fallback_stack().position(|family| family == font.family)).unwrap_or(usize::MAX);
    let mut files = here_by_place();
    files.sort_by_key(|(at, _)| rank(*at));
    files.into_iter().map(|(_, file)| file).collect()
}

/// Every font of the kit but the one compiled in, from where the repository has it.
#[cfg(feature = "from-repository")]
fn repository_files() -> &'static [Arc<Vec<u8>>] {
    static READ: std::sync::OnceLock<Vec<Arc<Vec<u8>>>> = std::sync::OnceLock::new();
    READ.get_or_init(|| FONTS.iter().map(|font| Arc::new(repository_file(font.file))).collect())
}

/// A font by its name among the kit's (`<group>/<file>`), from the kition-resources checkout: the one
/// `KITION_RESOURCES_DIR` names, or the one beside the repository.
#[cfg(feature = "from-repository")]
pub fn repository_file(file: &str) -> Vec<u8> {
    let beside = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../kition-resources");
    let root = std::env::var_os("KITION_RESOURCES_DIR").filter(|dir| !dir.is_empty()).map_or_else(|| beside.into(), std::path::PathBuf::from);
    let path = root.join("fonts").join(file);
    let read = std::fs::read(&path).ok();
    assert!(read.is_some(), "no {} (KITION_RESOURCES_DIR, or a kition-resources checkout beside the repository)", path.display());
    read.unwrap_or_default()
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

/// From now on this process gets the kit's fonts from its host, each once type needs it, and has none
/// of them yet: what `kition-photo` says when it starts, and what a page and a build without
/// `from-repository` start with.
pub fn fonts_from_package() {
    crate::no_system_access();
    FROM_HOST.store(true, Ordering::Relaxed);
    *files() = Files::new();
    texts_drawn_without().clear();
    crate::shared().lock().unwrap_or_else(PoisonError::into_inner).fonts = crate::FontDb::new();
}

#[cfg(test)]
mod tests {
    use kition_fontbook::packaged::describe;
    use parley::fontique::{FontStyle, FontWeight, FontWidth};

    use super::*;
    use crate::FontDb;

    #[test]
    fn the_fonts_are_described_as_their_files_are() {
        for font in FONTS {
            let file = repository_file(font.file);
            assert!(describe(font.file, &file).is_some_and(|description| description == *font), "{}", font.file);
            // As the kit reads its face once it is here.
            let mut db = FontDb::new();
            assert!(db.faces(font.family).contains(&face(font)), "{:?} is not among {:?}", face(font), db.faces(font.family));
        }
    }

    /// The font asked for is the one drawn with once every file is here.
    #[test]
    fn a_font_to_come_is_matched_as_the_faces_that_are_here() {
        let mut db = FontDb::new();
        for font in FONTS.into_iter().chain([&INTER_REGULAR]) {
            let of_family = || FONTS.into_iter().chain([&INTER_REGULAR]).filter(|other| other.family == font.family);
            let here = db.fcx.collection.family_by_name(font.family).unwrap();
            for (weight, italic) in (100..=900).step_by(50).flat_map(|weight| [(weight, false), (weight, true)]) {
                let style = if italic { FontStyle::Italic } else { FontStyle::Normal };
                let drawn = here.match_font(FontWidth::default(), style, FontWeight::new(f32::from(weight)), true).unwrap();
                let asked = of_family().min_by_key(|font| mismatch(font, weight, italic)).unwrap();
                assert_eq!(drawn.weight().value(), f32::from(asked.weight), "{} {weight}", font.family);
                assert_eq!(drawn.style() != FontStyle::Normal, asked.italic, "{} {weight}", font.family);
            }
        }
    }

    /// The kit's lock has every file the engine may ask for.
    #[test]
    fn the_kit_brings_every_font() {
        let lock = include_str!("../../../../resources.lock.json");
        for font in FONTS.into_iter().chain([&INTER_REGULAR]) {
            assert!(lock.contains(&format!("\"path\": \"fonts/{}\"", font.file)), "{}", font.file);
        }
    }
}

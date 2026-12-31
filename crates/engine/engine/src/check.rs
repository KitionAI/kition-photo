//! Structural and design diagnostics for Photo documents. Each layer target uses the same
//! `layer:<id>` as the command APIs. Poster findings measure type contrast, subject overlap,
//! clipping, safe margins and enlargement of placed photos. Layer-split findings measure subject
//! mattes and the completed background. Fixes are suggested commands.
//! [`PER_CODE`] bounds the number of findings per code, with a count in `photo.truncated`; the few that
//! sum up what many layers have are listed beside those.

#[path = "poster_check/mod.rs"]
mod poster_check;
#[path = "split_check.rs"]
mod split_check;

use std::collections::BTreeMap;

use kdm_model::kition_kit::diagnostics::{Diagnostic, Severity, Target};
use kition_photo_doc::{Document, Layer, LayerContent, Metadata, SmartSource};
use kition_photo_geom::Rect;
use kition_photo_io::{LAST_STATE, Loss};
use serde_json::json;

use crate::DocState;

/// At most this many diagnostics of one code; the rest are counted in one `photo.truncated`.
pub const PER_CODE: usize = 100;

/// What the check asks of the fonts that can draw text here.
pub trait Fonts {
    /// Whether `family` can be drawn here.
    fn has_family(&mut self, family: &str) -> bool;
    /// The characters of `text` that neither `family` nor any fallback font can draw.
    fn missing(&mut self, family: &str, text: &str) -> Vec<char>;
    /// The weight `family` draws `weight` at here (the nearest a face has); `None` when unknown.
    fn drawn_weight(&mut self, _family: &str, _weight: u16, _italic: bool) -> Option<f32> {
        None
    }
}

impl Fonts for kition_photo_text::FontDb {
    fn has_family(&mut self, family: &str) -> bool {
        kition_photo_text::FontDb::has_family(self, family)
    }
    fn missing(&mut self, family: &str, text: &str) -> Vec<char> {
        self.missing_chars(family, text)
    }
    fn drawn_weight(&mut self, family: &str, weight: u16, italic: bool) -> Option<f32> {
        kition_photo_text::FontDb::drawn_weight(self, family, weight, italic)
    }
}

/// Families only (every character is taken as drawable).
struct Families<'a>(&'a mut dyn FnMut(&str) -> bool);

impl Fonts for Families<'_> {
    fn has_family(&mut self, family: &str) -> bool {
        (self.0)(family)
    }
    fn missing(&mut self, _: &str, _: &str) -> Vec<char> {
        Vec::new()
    }
}

/// [`check_document`], and what the image's file does not hold: what of a PSD the reader could not
/// read ([`DocState::unread`]), and what of the image a PSD has no place for ([`DocState::not_kept`]).
pub fn check_state(state: &DocState) -> Vec<Diagnostic> {
    let mut found = shared(&state.doc);
    if !state.unread.is_empty() {
        found.push(Diagnostic::new(
            NOT_KEPT,
            Severity::Warning,
            format!(
                "The image does not hold all that is in the file it was opened from: {}. A save under the file's own name is refused, so the file keeps it: save the image as a Kition Image (.kphoto), or as a PSD under another name.",
                kition_photo_io::list_losses(&state.unread)
            ),
        ));
    }
    let (summed, each): (Vec<Loss>, Vec<Loss>) = state.not_kept().into_iter().partition(|loss| SUMMED.contains(&loss.kind));
    for loss in each {
        found.push(not_kept(std::slice::from_ref(&loss)));
    }
    let of_a_kind = SUMMED.map(|kind| summed.iter().filter(|loss| loss.kind == kind).cloned().collect::<Vec<_>>());
    found.beside(of_a_kind.iter().filter(|losses| !losses.is_empty()).map(|losses| not_kept(losses)).collect());
    found.finish()
}

/// The kinds of loss that hundreds of layers can have: each is one finding, which takes no place from a movie or a
/// timeline.
const SUMMED: [&str; 4] = ["effects", "glowPattern", "polygon", LAST_STATE];

/// That a PSD does not keep `losses`, of one kind when there are more.
fn not_kept_text(losses: &[Loss]) -> String {
    let what = kition_photo_io::list_losses(losses);
    if losses.iter().any(|loss| loss.kind == LAST_STATE) {
        format!("Neither a PSD nor the file of a Kition Image (.kphoto) keeps {what}.")
    } else {
        format!("A PSD does not keep {what}: save the image as a Kition Image (.kphoto) to keep it.")
    }
}

/// What a file named `name` leaves out of the image ([`DocState::not_kept_in`]), as the check says it: a sentence for
/// each kind.
pub fn left_out(state: &DocState, name: &str) -> Vec<String> {
    let mut kinds: Vec<Vec<Loss>> = Vec::new();
    for loss in state.not_kept_in(name) {
        match kinds.iter_mut().find(|losses| losses.iter().any(|first| first.kind == loss.kind)) {
            Some(losses) => losses.push(loss),
            None => kinds.push(vec![loss]),
        }
    }
    kinds.iter().map(|losses| not_kept_text(losses)).collect()
}

/// The finding of [`not_kept_text`], on the layer when there is one.
fn not_kept(losses: &[Loss]) -> Diagnostic {
    let told = Diagnostic::new(NOT_KEPT, Severity::Warning, not_kept_text(losses));
    match losses {
        [Loss { layer: Some(layer), .. }] => told.on(on(layer.0)),
        _ => told,
    }
}

/// The code of [`check_state`]'s own findings.
const NOT_KEPT: &str = "photo.not-kept";

/// [`check_fonts`] with the engine's own font database (bundled, served, and system fonts).
pub fn check_document(doc: &Document) -> Vec<Diagnostic> {
    shared(doc).finish()
}

/// [`check_document`]'s findings.
fn shared(doc: &Document) -> Found {
    let mut found = {
        let mut text = kition_photo_text::shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        structural(doc, &mut text.fonts)
    };
    poster_check::check(doc, &mut found);
    split_check::check(doc, &mut found);
    found
}

/// [`check_fonts`] where `has_font` says whether a family can be drawn here, and every
/// character is taken as drawable.
pub fn check(doc: &Document, has_font: &mut dyn FnMut(&str) -> bool) -> Vec<Diagnostic> {
    check_fonts(doc, &mut Families(has_font))
}

/// Everything worth fixing in the image, errors first. `fonts` says which families and characters
/// can be drawn here (the engine's font database).
pub fn check_fonts(doc: &Document, fonts: &mut dyn Fonts) -> Vec<Diagnostic> {
    let mut found = structural(doc, fonts);
    poster_check::check(doc, &mut found);
    split_check::check(doc, &mut found);
    found.finish()
}

fn structural(doc: &Document, fonts: &mut dyn Fonts) -> Found {
    let mut found = Found::default();
    if doc.size.width == 0 || doc.size.height == 0 {
        found.push(Diagnostic::new("photo.empty-canvas", Severity::Error, "The canvas has no area: nothing can be drawn or exported."));
    }
    let canvas = Rect::new(0, 0, i32::try_from(doc.size.width).unwrap_or(i32::MAX), i32::try_from(doc.size.height).unwrap_or(i32::MAX));
    let mut families = BTreeMap::new();
    let mut pieces = Vec::new();
    layers(&doc.layers, &doc.metadata, canvas, &mut families, &mut pieces, &mut found);
    for (family, layer) in families {
        if !family.is_empty() && !fonts.has_family(&family) {
            found.push(
                Diagnostic::new(
                    "photo.font-substituted",
                    Severity::Info,
                    format!("The font \"{family}\" is not available here, so its text is drawn with a substitute."),
                )
                .on(on(layer)),
            );
        }
    }
    // Weights no face of the family has, once per layer and family (drawn at the nearest weight).
    let mut weights = std::collections::BTreeSet::new();
    for piece in &pieces {
        let Some(drawn) = fonts.drawn_weight(&piece.family, piece.weight, piece.italic) else { continue };
        if (drawn - f32::from(piece.weight)).abs() >= 0.5 && weights.insert((piece.layer, piece.family.clone(), piece.weight)) {
            found.push(
                Diagnostic::new(
                    "photo.font-substituted",
                    Severity::Info,
                    format!(
                        "Type layer \"{}\" asks for {} at weight {}, which no font here has, so it is drawn at weight {drawn}. Add a font with that weight (kition-resources' variable Inter has every weight).",
                        piece.name, piece.family, piece.weight
                    ),
                )
                .on(on(piece.layer)),
            );
        }
    }
    poster_check::missing_glyphs(&pieces, fonts, &mut found);
    found
}

/// A run of a type layer's text and the family and weight it asks for.
struct Piece {
    layer: u64,
    name: String,
    family: String,
    weight: u16,
    italic: bool,
    text: String,
}

#[derive(Default)]
struct Found {
    list: Vec<Diagnostic>,
    counts: BTreeMap<String, usize>,
}

impl Found {
    fn push(&mut self, diagnostic: Diagnostic) {
        let count = self.counts.entry(diagnostic.code.clone()).or_default();
        *count += 1;
        if *count <= PER_CODE {
            self.list.push(diagnostic);
        }
    }

    /// Lists `summed`, findings of the code found last, beside its [`PER_CODE`]. When the last of the code is about
    /// the whole image, it stays the last: a reader that is given the first few of a code is given that one too.
    fn beside(&mut self, summed: Vec<Diagnostic>) {
        let last = self.list.last().zip(summed.first()).is_some_and(|(last, first)| last.code == first.code && last.target == Target::default());
        let at = self.list.len() - usize::from(last);
        self.list.splice(at..at, summed);
    }

    fn finish(mut self) -> Vec<Diagnostic> {
        for (code, count) in &self.counts {
            if *count > PER_CODE {
                self.list.push(Diagnostic::new(
                    "photo.truncated",
                    Severity::Info,
                    format!("{} more `{code}` diagnostics are not listed.", count - PER_CODE),
                ));
            }
        }
        self.list.sort_by_key(|diagnostic| diagnostic.severity);
        self.list
    }
}

/// A layer, by its id in `objectId` (KHP A24), and in `path` too, which readers of the check read it
/// from.
fn on(layer: u64) -> Target {
    let id = format!("layer:{layer}");
    Target { object_id: Some(id.clone().into()), path: Some(id), ..Target::default() }
}

/// The pixels a layer shows, in document coordinates, when the engine holds them: a pixel layer's
/// content, or the rendered appearance of a type, shape, or object layer. `None` when the
/// layer has no pixels of its own (groups, adjustments, fills) or none rendered yet.
fn drawn(layer: &Layer) -> Option<Rect> {
    let surface = match &layer.content {
        LayerContent::Raster(surface) => surface,
        LayerContent::Text(text) => text.cache.as_ref()?,
        LayerContent::Shape(shape) => shape.cache.as_ref()?,
        LayerContent::Smart(smart) => smart.cache.as_ref()?,
        LayerContent::Group(_) | LayerContent::Adjustment(_) | LayerContent::Fill(_) => return None,
    };
    Some(surface.content_bounds())
}

fn layers(list: &[Layer], meta: &Metadata, canvas: Rect, fonts: &mut BTreeMap<String, u64>, pieces: &mut Vec<Piece>, found: &mut Found) {
    for layer in list {
        let id = layer.id.0;
        let name = &layer.name;
        match &layer.content {
            LayerContent::Group(group) => layers(&group.children, meta, canvas, fonts, pieces, found),
            LayerContent::Smart(smart) => match &smart.source {
                SmartSource::Embedded { bytes, .. } if bytes.is_empty() && smart.cache.is_none() => found.push(
                    Diagnostic::new(
                        "photo.missing-object-source",
                        Severity::Error,
                        format!("Object layer \"{name}\" holds no source and no preview, so it shows nothing."),
                    )
                    .on(on(id)),
                ),
                SmartSource::Embedded { .. } => {}
                // A reopened PSD can address its embedded liFD bytes by UUID.
                SmartSource::Linked { path } if kition_photo_io::linked::find_linked_file(meta, path).is_some_and(|file| !file.bytes.is_empty()) => {}
                SmartSource::Linked { path }
                    if kition_photo_format::host_files::host_files_only() && kition_photo_format::host_files::read_linked(path).is_none() =>
                {
                    let shows = if smart.cache.is_some() { "shows its saved preview" } else { "shows nothing" };
                    found.push(
                        Diagnostic::new(
                            "photo.missing-object-source",
                            Severity::Error,
                            format!(
                                "Object layer \"{name}\" links to \"{path}\", which is not a file of the workspace, so its source is missing: it {shows} and cannot be updated. Put the file in the workspace and link it there, or embed it."
                            ),
                        )
                        .on(on(id)),
                    );
                }
                SmartSource::Linked { path } => {
                    let (severity, shows) =
                        if smart.cache.is_some() { (Severity::Warning, "shows its saved preview") } else { (Severity::Error, "shows nothing") };
                    found.push(
                        Diagnostic::new(
                            if smart.cache.is_some() { "photo.linked-object-layer" } else { "photo.missing-object-source" },
                            severity,
                            format!("Object layer \"{name}\" links to \"{path}\" outside the document; it {shows} and cannot be updated here."),
                        )
                        .on(on(id)),
                    );
                }
            },
            LayerContent::Text(text) => {
                if text.text.trim().is_empty() {
                    found.push(
                        Diagnostic::new("photo.empty-text", Severity::Info, format!("Type layer \"{name}\" has no text."))
                            .on(on(id))
                            .fix("edit.delete", Some(json!({ "ids": [format!("layer:{id}")] }))),
                    );
                }
                // One diagnostic per family, on the first layer that uses it.
                fonts.entry(text.font_family.clone()).or_insert(id);
                for run in &text.runs {
                    fonts.entry(run.style.font_family.clone()).or_insert(id);
                }
                let mut at = 0usize;
                for run in text.char_runs() {
                    let end = at.saturating_add(run.len);
                    if let Some(piece) = text.text.get(at..end) {
                        pieces.push(Piece {
                            layer: id,
                            name: name.clone(),
                            family: run.style.font_family,
                            weight: run.style.weight,
                            italic: run.style.italic,
                            text: piece.to_owned(),
                        });
                    }
                    at = end;
                }
            }
            _ => {}
        }
        let Some(bounds) = drawn(layer) else { continue };
        if bounds.is_empty() {
            if matches!(layer.content, LayerContent::Raster(_)) {
                found.push(
                    Diagnostic::new("photo.empty-layer", Severity::Info, format!("Pixel layer \"{name}\" has no pixels."))
                        .on(on(id))
                        .fix("edit.delete", Some(json!({ "ids": [format!("layer:{id}")] }))),
                );
            }
            continue;
        }
        if bounds.intersect(&canvas).is_empty() {
            found.push(
                Diagnostic::new(
                    "photo.off-canvas",
                    Severity::Warning,
                    format!("Layer \"{name}\" lies entirely outside the canvas, so it never shows."),
                )
                .on(on(id)),
            );
        } else if !layer.visible {
            found.push(
                Diagnostic::new("photo.hidden-layer", Severity::Info, format!("Layer \"{name}\" is hidden: its content is saved but does not show."))
                    .on(on(id))
                    .fix("layer.set", Some(json!({ "ids": [format!("layer:{id}")], "hidden": false }))),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Session;

    fn image() -> Session {
        let mut session = Session::new();
        session.execute("file.new", json!({ "width": 64, "height": 48, "background": "white" })).expect("new image");
        session
    }

    fn codes(session: &Session, fonts: &[&str]) -> Vec<String> {
        let doc = &session.active().expect("open").doc;
        check(doc, &mut |family| fonts.contains(&family)).into_iter().map(|d| d.code).collect()
    }

    fn doc(session: &mut Session) -> &mut Document {
        std::sync::Arc::make_mut(&mut session.active_mut().expect("open").doc)
    }

    fn top(session: &mut Session) -> &mut Layer {
        doc(session).layers.last_mut().expect("a layer")
    }

    #[test]
    fn a_fresh_image_is_clean() {
        assert_eq!(codes(&image(), &[]), Vec::<String>::new());
    }

    /// What the check says of a hundred layers like `layer` in a PSD with a timeline and `movies` movies: one finding.
    /// Those of the movies and the timeline stay, in their order, also for a reader that is given the first ten and
    /// the last about the whole image.
    fn summed_beside(movies: usize, layer: &Layer) -> String {
        let mut session = image();
        session.execute("timeline.add", json!({ "duration": 2, "fps": 24 })).expect("a timeline");
        session.active_mut().expect("open").psd_values = true;
        doc(&mut session).layers.extend((0..movies).map(|_| {
            let mut movie = Layer::raster("Clip", kition_photo_color::PixelFormat::RGBA8);
            movie.video = Some(kition_photo_doc::VideoData::new(Vec::new(), 25.0));
            movie
        }));
        let told = |session: &Session| {
            let found = check_state(session.active().expect("open"));
            found.into_iter().filter(|one| one.code == NOT_KEPT).collect::<Vec<_>>()
        };
        let first = |all: &[Diagnostic]| {
            let last = all.last().filter(|last| last.target == Target::default());
            all.iter().take(10).chain(last).cloned().collect::<Vec<_>>()
        };
        let before = told(&session);
        assert_eq!(before.len(), (movies + 1).min(PER_CODE));
        let layers = (0..=PER_CODE).map(|_| Layer { id: kition_photo_doc::LayerId::fresh(), ..layer.clone() });
        doc(&mut session).layers.splice(0..0, layers);
        let after = told(&session);
        let (rest, summed): (Vec<_>, Vec<_>) = after.iter().cloned().partition(|one| before.contains(one));
        assert_eq!((rest, summed.len()), (before.clone(), 1), "{movies} movies");
        assert!(first(&before).iter().all(|one| first(&after).contains(one)), "{movies} movies");
        summed[0].message.clone()
    }

    /// Six layers have two outer glows and two have two satins: five are named of the one, and both of the other.
    #[test]
    fn no_effect_a_psd_does_not_keep_is_only_counted() {
        let mut session = image();
        session.active_mut().expect("open").psd_values = true;
        let glow = "outerGlow";
        for (name, effect) in ["A", "B", "C", "D", "E", "F", "G", "H"].into_iter().zip([glow, glow, glow, glow, glow, "satin", glow, "satin"]) {
            let layer = session.execute("layer.new.layer", json!({ "name": name })).expect("a layer")["layer"].clone();
            for _ in 0..2 {
                session.execute(&format!("layer.layerStyle.{effect}"), json!({ "layer": layer, "add": true })).expect("an effect");
            }
        }
        let found = check_state(session.active().expect("open"));
        let told: Vec<_> = found.into_iter().filter(|one| one.code == NOT_KEPT).map(|one| one.message).collect();
        let of =
            |label: &str, names: &[&str]| names.iter().map(|name| format!("more than one {label} effect of layer \"{name}\"")).collect::<Vec<_>>();
        let named = [of("Outer Glow", &["A", "B", "C", "D", "E"]), of("Satin", &["F", "H"])].concat().join("; ");
        assert_eq!(told, [format!("A PSD does not keep {named}; 1 more: save the image as a Kition Image (.kphoto) to keep it.")]);
    }

    #[test]
    fn effects_a_psd_does_not_keep_take_no_place_from_the_rest() {
        let stars = kition_photo_doc::Effect::PatternOverlay {
            common: kition_photo_doc::FxCommon::new(kition_photo_color::BlendMode::Normal, 1.0),
            name: "Stars".into(),
            id: "stars".into(),
            scale: 1.0,
            angle: 0.0,
            link: true,
            phase: (0.0, 0.0),
        };
        let mut twice = Layer::raster("Twice", kition_photo_color::PixelFormat::RGBA8);
        twice.effects.items = vec![stars.clone(), stars];
        for movies in [2, 9, 12, PER_CODE] {
            let message = summed_beside(movies, &twice);
            assert!(message.contains("more than one Pattern Overlay effect of layer \"Twice\"") && message.contains("96 more"), "{message}");
        }
    }

    #[test]
    fn polygons_take_no_place_from_the_rest() {
        let live = kition_photo_doc::LiveShape::Polygon { rect: [8.0, 8.0, 16.0, 16.0], sides: 5, star_ratio: 0.5 };
        let path = kition_photo_vector::shapes::live_path(&live);
        let star = kition_photo_doc::ShapeLayer { path, live: Some(live), ..Default::default() };
        for movies in [2, 9, 12, PER_CODE] {
            let message = summed_beside(movies, &Layer::new("Star", LayerContent::Shape(star.clone())));
            assert!(message.contains("sides of the polygon or star in layer \"Star\"") && message.contains("96 more"), "{message}");
        }
    }

    #[test]
    fn reports_an_empty_pixel_layer_with_a_delete_hint() {
        let mut session = image();
        session.execute("layer.new.layer", json!({})).expect("new layer");
        let id = top(&mut session).id.0;
        let doc = &session.active().expect("open").doc;
        let found = check(doc, &mut |_| true);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].code, "photo.empty-layer");
        assert_eq!(found[0].target.path.as_deref(), Some(format!("layer:{id}").as_str()));
        assert_eq!(found[0].fix.as_ref().map(|f| f.command.as_str()), Some("edit.delete"));
    }

    #[test]
    fn reports_hidden_content_and_content_off_the_canvas() {
        let mut session = image();
        top(&mut session).visible = false;
        assert_eq!(codes(&session, &[]), ["photo.hidden-layer"]);
        let mut session = image();
        let LayerContent::Raster(surface) = &top(&mut session).content else { panic!("pixel layer") };
        let moved = surface.translated(500, 0, surface.content_bounds());
        top(&mut session).content = LayerContent::Raster(moved);
        assert_eq!(codes(&session, &[]), ["photo.off-canvas"]);
    }

    #[test]
    fn reports_linked_and_missing_smart_sources_errors_first() {
        let mut session = image();
        session.execute("layer.new.layer", json!({})).expect("new layer");
        let smart = |source| LayerContent::Smart(kition_photo_doc::ObjectLayer::new(source, kition_photo_geom::Affine::IDENTITY, None));
        top(&mut session).content = smart(SmartSource::Linked { path: "photos/beach.jpg".into() });
        let doc = &session.active().expect("open").doc;
        let found = check(doc, &mut |_| true);
        assert_eq!(found.iter().map(|d| (d.code.as_str(), d.severity)).collect::<Vec<_>>(), [("photo.missing-object-source", Severity::Error)]);
        assert!(found[0].message.contains("photos/beach.jpg"));
        top(&mut session).content = smart(SmartSource::Embedded { file_name: "x.png".into(), bytes: std::sync::Arc::new(Vec::new()) });
        assert_eq!(codes(&session, &[]), ["photo.missing-object-source"]);
    }

    #[test]
    fn reports_empty_text_and_each_missing_font_once() {
        let mut session = image();
        let made = session
            .execute("text.add", json!({ "x": 4, "y": 20, "text": "Hello", "fontSize": 12, "color": {"rgb": "#000000"} }))
            .expect("type layer");
        let id = kition_photo_doc::LayerId(made["layer"].as_u64().expect("layer id"));
        session.execute("text.add", json!({ "x": 4, "y": 40, "text": "World", "fontSize": 12, "color": {"rgb": "#000000"} })).expect("type layer");
        let text = |session: &mut Session| match &mut doc(session).layer_mut(id).expect("layer").content {
            LayerContent::Text(text) => text.font_family.clone(),
            _ => panic!("type layer"),
        };
        let family = text(&mut session);
        assert_eq!(codes(&session, &[family.as_str()]), Vec::<String>::new());
        assert_eq!(codes(&session, &[]), ["photo.font-substituted"]);
        if let LayerContent::Text(text) = &mut doc(&mut session).layer_mut(id).expect("layer").content {
            text.text.clear();
        }
        assert!(codes(&session, &[family.as_str()]).contains(&"photo.empty-text".to_owned()));
    }

    #[test]
    fn caps_each_code_and_says_how_many_more() {
        let mut session = image();
        for _ in 0..(PER_CODE + 3) {
            session.execute("layer.new.layer", json!({})).expect("new layer");
        }
        let doc = &session.active().expect("open").doc;
        let found = check(doc, &mut |_| true);
        assert_eq!(found.iter().filter(|d| d.code == "photo.empty-layer").count(), PER_CODE);
        let truncated: Vec<_> = found.iter().filter(|d| d.code == "photo.truncated").collect();
        assert_eq!(truncated.len(), 1);
        assert!(truncated[0].message.starts_with("3 more `photo.empty-layer`"));
        kdm_model::kition_kit::diagnostics::check_diagnostics(&found).expect("valid diagnostics");
    }
}

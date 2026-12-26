//! Writes the conformance fixtures (KHP `spec/conformance.md`): `basic.psd` and `basic.kphoto`, the
//! same image in both formats the kit edits (the `.kphoto` with a timeline, which a PSD does not
//! keep, so it exports to MP4 too), which `photo_check` finds clean, one `check-<code>` file per code of `agent/checks.json`, on which the check reports
//! that code, and `expected/` (the expected previews of `basic.psd`).
//! `cargo run -p kition-photo-kit --example checks -- conformance`. The images are made with the
//! engine's own commands (and, for states no command makes, its document model) and written by its
//! own PSD and Kition Photo writers, so they are the same on every run: the run counts the ids a
//! `.kphoto` names (its document, its objects) from a fixed seed, [`SEED`] in
//! [`SEED_VARIABLE`] (kition-kit's `reproducible-ids`, a dev-dependency only), restarting itself
//! with the variable set when it is not. `tests/conformance_fixtures.rs` checks that every
//! committed fixture is what this writes.

use std::path::Path;
use std::sync::Arc;

use kition_photo_engine::Session;
use kition_photo_engine::doc::{Document, Layer, LayerContent};
use serde_json::json;

/// The made-up path of the picture `check-missing-object-source.kphoto` links to, which is gone.
const MISSING_PICTURE: &str = "missing-picture.png";

/// The variable that makes kition-kdm count new ids from a seed instead of drawing them.
pub const SEED_VARIABLE: &str = "KITION_REPRODUCIBLE_IDS";

/// The seed the fixtures' ids are counted from.
pub const SEED: &str = "1794182400";

fn image() -> Result<Session, String> {
    let mut session = Session::new();
    session.execute("file.new", json!({ "width": 320, "height": 200, "background": "white" })).map_err(|error| error.to_string())?;
    // Something to see: a filled rectangle on the background.
    session.execute("select.rect", json!({ "x": 40, "y": 40, "width": 160, "height": 100 })).map_err(|error| error.to_string())?;
    session.execute("edit.fill", json!({ "color": {"rgb": "#1f4e8c"} })).map_err(|error| error.to_string())?;
    session.execute("edit.deselectAll", json!({})).map_err(|error| error.to_string())?;
    Ok(session)
}

fn run(session: &mut Session, command: &str, params: serde_json::Value) -> Result<serde_json::Value, String> {
    session.execute(command, params).map_err(|error| format!("{command}: {error}"))
}

fn doc(session: &mut Session) -> Result<&mut Document, String> {
    Ok(Arc::make_mut(&mut session.active_mut().ok_or("no image")?.doc))
}

fn top(session: &mut Session) -> Result<&mut Layer, String> {
    doc(session)?.layers.last_mut().ok_or_else(|| "no layer".to_owned())
}

fn title_layer(layout: &serde_json::Value) -> Result<u64, String> {
    layout["layers"]
        .as_array()
        .and_then(|layers| layers.iter().find(|layer| layer["role"] == "title"))
        .and_then(|title| title["layer"].as_u64())
        .ok_or_else(|| "poster layout returned no title layer".to_owned())
}

fn design_fixtures(out: &mut Vec<(&'static str, Session)>) -> Result<(), String> {
    for (name, x, y, color) in [
        ("check-text-low-contrast.psd", 224, 80, "#ffffff"),
        ("check-text-outside-safe-area.psd", 2, 80, "#000000"),
        ("check-text-clipped.psd", -8, 80, "#000000"),
    ] {
        let mut s = image()?;
        run(&mut s, "text.add", json!({"text":"Title","x":x,"y":y,"fontSize":18,"color":{"rgb": color}}))?;
        out.push((name, s));
    }

    // The photograph's blue subject starts at (40, 40). Put lettering above it or inside it.
    for (name, y, color) in [("check-text-subject-gap.psd", 30, "#000000"), ("check-text-over-subject.psd", 85, "#ffffff")] {
        let mut s = image()?;
        run(&mut s, "text.posterLayout", json!({"title":"Sky","layout":"fullBleed"}))?;
        run(&mut s, "text.add", json!({"text":"Title","x":50,"y":y,"fontSize":18,"color":{"rgb": color}}))?;
        out.push((name, s));
    }

    let mut scrim = image()?;
    run(&mut scrim, "shape.add", json!({"kind":"rectangle","frame":{"x": 195, "y": 55, "width": 110, "height": 65},"fill":{"rgb": "#111111"}}))?;
    run(&mut scrim, "text.add", json!({"text":"Title","x":215,"y":90,"fontSize":18,"color":{"rgb": "#ffffff"}}))?;
    out.push(("check-hard-edged-scrim.psd", scrim));

    // Use the same embedded PNG for both placement checks. A 1.3x crop stays below
    // the upscaling threshold, while the 2x placement on an ordinary image checks resolution alone.
    use base64::Engine;
    let png = kition_photo_io::export(doc(&mut image()?)?, "subject.png", &Default::default()).map_err(|e| e.to_string())?.bytes;
    let data = base64::engine::general_purpose::STANDARD.encode(png);
    for (name, scale, poster) in [("check-upscaled-photo.psd", 2., false), ("check-severe-poster-crop.psd", 1.3, true)] {
        let mut s = image()?;
        let photo = run(&mut s, "file.placeEmbedded", json!({"name":"subject.png","data":data}))?;
        if poster {
            run(&mut s, "text.posterLayout", json!({"title":"Sky"}))?;
        }
        let matrix = [scale, 0., 0., scale, 160. * (1. - scale), 100. * (1. - scale)];
        run(&mut s, "edit.transform", json!({"layer":photo["layer"],"matrix":matrix}))?;
        out.push((name, s));
    }

    let mut wrapped = image()?;
    let layout = run(&mut wrapped, "text.posterLayout", json!({"title":"Red moon","layout":"band"}))?;
    run(&mut wrapped, "text.edit", json!({"layer":title_layer(&layout)?,"text":"Red\nmoon"}))?;
    out.push(("check-short-title-wrapped.psd", wrapped));

    let mut growth = image()?;
    run(&mut growth, "text.posterLayout", json!({"title":"Sky","layout":"band"}))?;
    let layout = run(&mut growth, "text.posterLayout", json!({"emphasis":1.25}))?;
    run(&mut growth, "text.setStyle", json!({"layer":title_layer(&layout)?,"fontSize":9}))?;
    out.push(("check-insufficient-title-growth.psd", growth));

    let mut hierarchy = image()?;
    let layout = run(&mut hierarchy, "text.posterLayout", json!({"title":"Sky","subtitle":"A film","layout":"band"}))?;
    run(&mut hierarchy, "text.setStyle", json!({"layer":title_layer(&layout)?,"fontSize":6}))?;
    out.push(("check-weak-title-hierarchy.psd", hierarchy));
    Ok(())
}

/// The layer split of the synthetic cel-shaded scene (`image.splitLayers` with the figure's box).
fn split_scene() -> Result<(Session, u64), String> {
    use kition_photo_geom::Rect;
    let scene = kition_photo_algo::layer_split::fixture::scene(160, 200);
    let mut s = Session::new();
    run(&mut s, "file.new", json!({ "width": 160, "height": 200, "name": "Scene" }))?;
    s.edit("paint", |doc, _| {
        let surface = doc.layers[0].surface_mut().ok_or(kition_photo_engine::EngineError::Other("no pixels".into()))?;
        let n = surface.channels();
        let data: Vec<f32> = scene.img.px.iter().flat_map(|p| [p[0], p[1], p[2], 1.0].into_iter().take(n)).collect();
        surface.write_region(Rect::new(0, 0, 160, 200), &data);
        Ok(())
    })
    .map_err(|error| error.to_string())?;
    let r = scene.figure_rect;
    let made = run(
        &mut s,
        "image.splitLayers",
        json!({ "subjects": [{ "name": "Figure", "area": { "x": r.x0, "y": r.y0, "width": r.width(), "height": r.height() } }] }),
    )?;
    let figure = made["layers"]
        .as_array()
        .and_then(|layers| layers.iter().find(|l| l["role"] == "subject"))
        .and_then(|l| l["layer"].as_u64())
        .ok_or("the split made no subject layer")?;
    Ok((s, figure))
}

/// Rewrites a layer's mask values with `f(value, x, y)` over the canvas.
fn remask(session: &mut Session, layer: u64, f: impl Fn(&[f32], usize, usize, usize) -> f32) -> Result<(), String> {
    use kition_photo_geom::Rect;
    let doc = doc(session)?;
    let canvas = Rect::new(0, 0, doc.size.width as i32, doc.size.height as i32);
    let (w, h) = (doc.size.width as usize, doc.size.height as usize);
    let l = doc.layer_mut(kition_photo_engine::doc::LayerId(layer)).ok_or("no subject layer")?;
    let mask = l.mask.as_mut().ok_or("the subject has no mask")?;
    let values = mask.surface.read_region(canvas);
    let new: Vec<f32> = (0..w * h).map(|i| f(&values, i % w, i / w, w)).collect();
    mask.surface.write_region(canvas, &new);
    let _ = h;
    Ok(())
}

fn split_fixtures(out: &mut Vec<(&'static str, Session)>) -> Result<(), String> {
    // A fringe: the subject's mask grown by three pixels shows the background around the figure.
    let (mut halo, figure) = split_scene()?;
    remask(&mut halo, figure, |v, x, y, w| {
        let h = v.len() / w;
        let mut m = 0.0f32;
        for yy in y.saturating_sub(3)..(y + 4).min(h) {
            for xx in x.saturating_sub(3)..(x + 4).min(w) {
                m = m.max(v[yy * w + xx]);
            }
        }
        m
    })?;
    out.push(("check-split-matte-halo.psd", halo));

    // A washed-out matte: every covered pixel half transparent.
    let (mut washed, figure) = split_scene()?;
    remask(&mut washed, figure, |v, x, y, w| v[y * w + x] * 0.5)?;
    out.push(("check-split-matte-uncertain.psd", washed));

    // A seam: the completed area of the plate brightened in every stratum layer.
    let (mut seam, _) = split_scene()?;
    {
        use kition_photo_engine::doc::LayerContent;
        use kition_photo_geom::Rect;
        let doc = doc(&mut seam)?;
        let canvas = Rect::new(0, 0, doc.size.width as i32, doc.size.height as i32);
        let children = doc.layers[0].children_mut().ok_or("no split group")?;
        let (original, on) = match &children[0].content {
            LayerContent::Raster(surface) => (surface.read_region(canvas), surface.channels()),
            _ => return Err("no original layer".into()),
        };
        for layer in children.iter_mut().skip(1).take(3) {
            if let LayerContent::Raster(surface) = &mut layer.content {
                let n = surface.channels();
                let mut px = surface.read_region(canvas);
                for (i, p) in px.chunks_exact_mut(n).enumerate() {
                    let o = &original[i * on..i * on + 3];
                    if (0..3).any(|c| (p[c] - o[c]).abs() > 3.0 / 255.0) {
                        for v in &mut p[..3] {
                            *v = (*v + 0.35).min(1.0);
                        }
                    }
                }
                surface.write_region(canvas, &px);
            }
        }
    }
    out.push(("check-split-fill-seam.psd", seam));
    Ok(())
}

fn fixtures() -> Result<Vec<(&'static str, Session)>, String> {
    let mut out = vec![("basic.psd", image()?)];

    let mut empty_layer = image()?;
    run(&mut empty_layer, "layer.new.layer", json!({ "name": "Empty" }))?;
    out.push(("check-empty-layer.psd", empty_layer));

    let mut hidden = image()?;
    run(&mut hidden, "layer.new.layer", json!({ "name": "Badge" }))?;
    run(&mut hidden, "select.rect", json!({ "x": 220, "y": 120, "width": 60, "height": 40 }))?;
    run(&mut hidden, "edit.fill", json!({ "color": {"rgb": "#c0392b"} }))?;
    run(&mut hidden, "edit.deselectAll", json!({}))?;
    top(&mut hidden)?.visible = false;
    out.push(("check-hidden-layer.psd", hidden));

    let mut off_canvas = image()?;
    run(&mut off_canvas, "layer.new.layer", json!({ "name": "Stray" }))?;
    run(&mut off_canvas, "select.rect", json!({ "x": 10, "y": 10, "width": 30, "height": 30 }))?;
    run(&mut off_canvas, "edit.fill", json!({ "color": {"rgb": "#27ae60"} }))?;
    run(&mut off_canvas, "edit.deselectAll", json!({}))?;
    if let LayerContent::Raster(surface) = &top(&mut off_canvas)?.content {
        let moved = surface.translated(900, 0, surface.content_bounds());
        top(&mut off_canvas)?.content = LayerContent::Raster(moved);
    }
    out.push(("check-off-canvas.psd", off_canvas));

    let mut empty_text = image()?;
    let made = run(&mut empty_text, "text.add", json!({ "x": 20, "y": 30, "text": "Title", "fontSize": 18, "color": {"rgb": "#000000"} }))?;
    run(&mut empty_text, "text.edit", json!({ "layer": made["layer"], "text": "" }))?;
    out.push(("check-empty-text.kphoto", empty_text));

    let mut substituted = image()?;
    run(
        &mut substituted,
        "text.add",
        json!({ "x": 20, "y": 30, "text": "Title", "fontSize": 18, "color": {"rgb": "#000000"}, "fontFamily": "No Such Font Family 42" }),
    )?;
    out.push(("check-font-substituted.kphoto", substituted));

    // An object layer linked to a picture that is gone: placed from a file that is then removed.
    // The link names the file by a fixed made-up path ([`MISSING_PICTURE`], relative to a folder
    // made for the placing), so every run writes the same content apart from its ids.
    let mut missing = image()?;
    let folder = std::env::temp_dir().join(format!("kition-photo-fixture-{}", std::process::id()));
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    image::RgbaImage::from_pixel(8, 8, image::Rgba([200, 60, 40, 255])).save(folder.join(MISSING_PICTURE)).map_err(|error| error.to_string())?;
    let here = std::env::current_dir().map_err(|error| error.to_string())?;
    std::env::set_current_dir(&folder).map_err(|error| error.to_string())?;
    let placed = run(&mut missing, "file.placeLinked", json!({ "path": MISSING_PICTURE, "fit": false }));
    std::env::set_current_dir(here).map_err(|error| error.to_string())?;
    let _ = std::fs::remove_dir_all(&folder);
    placed?;
    if let Some(layer) = doc(&mut missing)?.layers.last().map(|layer| layer.id) {
        run(&mut missing, "layer.rename", json!({ "layer": layer.0, "name": "Placed photo" })).ok();
    }
    out.push(("check-missing-object-source.kphoto", missing));

    let mut truncated = image()?;
    for _ in 0..103 {
        run(&mut truncated, "layer.new.layer", json!({}))?;
    }
    out.push(("check-truncated.psd", truncated));
    design_fixtures(&mut out)?;
    split_fixtures(&mut out)?;
    // The last, so the ids of the other `.kphoto` fixtures stay as they were counted.
    // It has a timeline, so it exports to every format the kit writes, MP4 too.
    let mut basic = image()?;
    run(&mut basic, "timeline.add", json!({ "duration": 3, "fps": 24 }))?;
    out.push(("basic.kphoto", basic));
    Ok(out)
}

fn main() -> Result<(), String> {
    // The ids are counted from the seed only when the variable is set before the first one is
    // made: without it, the run starts itself again with it.
    if std::env::var(SEED_VARIABLE).ok().as_deref() != Some(SEED) {
        let status = std::process::Command::new(std::env::current_exe().map_err(|error| error.to_string())?)
            .args(std::env::args_os().skip(1))
            .env(SEED_VARIABLE, SEED)
            .status()
            .map_err(|error| error.to_string())?;
        return if status.success() { Ok(()) } else { Err(format!("the run with {SEED_VARIABLE}={SEED} failed: {status}")) };
    }
    let dir = std::env::args().nth(1).unwrap_or_else(|| "conformance".into());
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    for (name, bytes) in fixture_files()? {
        std::fs::write(dir.join(name), &bytes).map_err(|error| format!("{name}: {error}"))?;
        println!("wrote {name}");
        if name == "basic.psd" {
            expected_previews(dir, &bytes)?;
        }
    }
    Ok(())
}

/// Every fixture's file name and bytes, in the order they are made. The ids of a `.kphoto` are
/// the same on every run only in a process counting them from [`SEED`] (see the module docs).
pub fn fixture_files() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let mut out = Vec::new();
    for (name, session) in fixtures()? {
        // PSD keeps no linked object layer, empty type layer or font name, so those fixtures are
        // in the kit's own format, which keeps the whole document: packages, since another
        // process (the headless kit, a host) opens them with no store holding their bytes.
        let bytes = if name.ends_with(".kphoto") {
            settled(name, &session.active().ok_or("no image")?.save_kphoto_package().map_err(|error| error.to_string())?)?
        } else {
            kition_photo_io::export(&session.active().ok_or("no image")?.doc, name, &kition_photo_io::ExportOptions::default())
                .map_err(|error| error.to_string())?
                .bytes
        };
        out.push((name, bytes));
    }
    out.push(("check-not-kept.psd", bitmap()));
    Ok(out)
}

/// A PSD in a colour mode the kit reads as another and does not write: 1-bit Bitmap, 16 x 2 px,
/// black on the left and white on the right.
fn bitmap() -> Vec<u8> {
    let mut file = b"8BPS".to_vec();
    file.extend_from_slice(&1u16.to_be_bytes());
    file.extend_from_slice(&[0; 6]);
    file.extend_from_slice(&1u16.to_be_bytes()); // channels
    file.extend_from_slice(&2u32.to_be_bytes()); // height
    file.extend_from_slice(&16u32.to_be_bytes()); // width
    file.extend_from_slice(&1u16.to_be_bytes()); // bits a channel
    file.extend_from_slice(&0u16.to_be_bytes()); // Bitmap
    file.extend_from_slice(&[0; 12]); // no colour data, resources or layers
    file.extend_from_slice(&0u16.to_be_bytes()); // the picture, uncompressed
    file.extend_from_slice(&[0xff, 0x00, 0xff, 0x00]);
    file
}

/// A `.kphoto` as the kit saves it once it has opened it (a package opened saves as one): what a
/// session holds and its KDM state does not (an object layer's rendered appearance when its linked
/// file is gone) is not in it, so the committed sample opens and saves to its own bytes
/// (`tests/samples.rs`).
fn settled(name: &str, bytes: &[u8]) -> Result<Vec<u8>, String> {
    use kition_kit::KitDocument;
    kition_photo_kit::PhotoDocument::open(name, bytes)?.save(Some(name))
}

/// `expected/basic.png` and `expected/basic-scale-2.png`: the engine's own render of `basic.psd` at 1 and
/// 2 pixels per pixel, which `<prefix>_inspect { preview }` must match.
fn expected_previews(dir: &Path, bytes: &[u8]) -> Result<(), String> {
    use kition_kit::KitDocument;
    let doc = kition_photo_kit::PhotoDocument::open("basic.psd", bytes)?;
    let expected = dir.join("expected");
    std::fs::create_dir_all(&expected).map_err(|error| error.to_string())?;
    for (file, scale) in [("basic.png", 1.0), ("basic-scale-2.png", 2.0)] {
        let (width, height) = ((f64::from(doc.width()) * scale) as u32, (f64::from(doc.height()) * scale) as u32);
        let rgba = doc.render(0.0, 0.0, scale, width, height)?;
        let picture = image::RgbaImage::from_raw(width, height, rgba).ok_or("a render of the wrong size")?;
        picture.save(expected.join(file)).map_err(|error| error.to_string())?;
        println!("wrote expected/{file}");
    }
    Ok(())
}

//! The automation session ([`Headless`]) the headless kit serves: documents, file I/O through the
//! granted workspace, previews and errors, driven by its requests the way an agent drives it.

use std::io::Write;

use base64::Engine as _;
use kition_photo_automation::{AuthorizedWorkspace, Headless};
use kition_photo_doc::{LayerContent, LayerId, SmartSource};
use serde_json::{Value, json};

fn ok(h: &mut Headless, method: &str, params: Value) -> Value {
    h.handle(method, params).unwrap_or_else(|e| panic!("{method} failed: {e}"))
}

fn err(h: &mut Headless, method: &str, params: Value) -> String {
    match h.handle(method, params) {
        Ok(v) => panic!("{method} succeeded: {v}"),
        Err(e) => e.to_string(),
    }
}

fn run(h: &mut Headless, id: &str, params: Value) -> Value {
    ok(h, "engine.execute", json!({"command": id, "params": params}))
}

fn run_err(h: &mut Headless, id: &str, params: Value) -> String {
    err(h, "engine.execute", json!({"command": id, "params": params}))
}

/// A layer of `color` over everything in the active document.
fn cover(h: &mut Headless, color: &str) {
    run(h, "layer.new.layer", json!({}));
    run(h, "edit.fill", json!({"color": {"rgb": color}}));
}

/// The colour in the middle of the document at `index`, 16 px wide and 8 px high.
fn middle(h: &mut Headless, index: usize) -> [u8; 4] {
    decode_render(&ok(h, "doc.render", json!({"index": index, "maxSide": 0}))).to_rgba8().as_chunks::<4>().0[4 * 16 + 8]
}

/// What the object layer `layer` of the first document has as its source.
fn source(h: &Headless, layer: u64) -> SmartSource {
    let LayerContent::Smart(object) = &h.session.documents()[0].doc.layer(LayerId(layer)).unwrap().content else { panic!("an object layer") };
    object.source.clone()
}

/// The contents at `index` do not close: they were saved, and would embed their linked layer.
fn stays_open(h: &mut Headless, index: usize) {
    let before = ok(h, "session.list", json!({}));
    let error = err(h, "doc.close", json!({"index": index}));
    assert!(error.contains(&format!("nothing was closed: the changes of document {index} ")), "{error}");
    assert!(
        error.contains("Save them into the layer (layer.objectLayers.saveContents), which embeds them, or save a copy of the document as a .kphoto"),
        "{error}"
    );
    assert_eq!(ok(h, "session.list", json!({})), before);
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pc-headless-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn workspace(root: &std::path::Path) -> Headless {
    Headless::with_workspace(AuthorizedWorkspace::new(Some(root), Some(root)).expect("test workspace"))
}

fn write_image(dir: &std::path::Path, name: &str, format: kition_photo_codecs::Format) -> Vec<u8> {
    let img =
        kition_photo_codecs::Image::from_u8(16, 8, kition_photo_codecs::ChannelLayout::Rgb, (0..384).map(|i| (i * 7 % 251) as u8).collect()).unwrap();
    let bytes = kition_photo_codecs::encode(&img, format, &Default::default()).unwrap();
    std::fs::write(dir.join(name), &bytes).unwrap();
    bytes
}

fn decode_render(reply: &Value) -> kition_photo_codecs::Image {
    assert_eq!(reply["mime"], "image/png", "{reply}");
    let png = base64::engine::general_purpose::STANDARD.decode(reply["base64"].as_str().expect("base64 PNG")).unwrap();
    kition_photo_codecs::decode(&png).unwrap()
}

#[test]
fn edit_render_save_roundtrip() {
    let dir = tmp("edit");
    let mut h = workspace(&dir);
    ok(&mut h, "doc.new", json!({"width": 64, "height": 48, "background": "white", "name": "Agent"}));
    run(&mut h, "layer.new.layer", json!({"name": "Ink"}));
    run(&mut h, "paint.stroke", json!({"points": [[5, 5, 1.0], [50, 40, 1.0]], "size": 6, "color": {"rgb": "#ff0000"}}));

    let doc = ok(&mut h, "doc.inspect", json!({}));
    assert_eq!(doc["width"], 64);
    let names: Vec<&str> = doc["layers"].as_array().unwrap().iter().filter_map(|l| l["name"].as_str()).collect();
    assert_eq!(names, ["Ink", "Background"]);

    let preview = decode_render(&ok(&mut h, "doc.render", json!({"maxSide": 32})));
    assert_eq!(preview.dimensions(), (32, 24));

    assert_eq!(ok(&mut h, "doc.save", json!({"path": "agent.kphoto"}))["path"], "agent.kphoto");
    ok(&mut h, "doc.save", json!({"path": "agent.png"}));
    ok(&mut h, "doc.save", json!({"path": "agent.jpg", "quality": 70}));
    assert!(kition_photo_codecs::decode(&std::fs::read(dir.join("agent.png")).unwrap()).is_ok());
    assert!(std::fs::metadata(dir.join("agent.jpg")).unwrap().len() > 100);

    // Re-open the native file: identical layer tree.
    assert_eq!(ok(&mut h, "doc.open", json!({"path": "agent.kphoto"}))["index"], 1);
    assert_eq!(ok(&mut h, "doc.inspect", json!({"index": 1}))["layers"].as_array().unwrap().len(), 2);
    assert_eq!(ok(&mut h, "session.list", json!({}))["documents"].as_array().unwrap().len(), 2);
    ok(&mut h, "doc.close", json!({"index": 1}));
    ok(&mut h, "doc.select", json!({"index": 0}));
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn command_list_filters_and_reports_enabled() {
    let mut h = Headless::new();
    let all = ok(&mut h, "engine.commands", json!({}));
    let n_all = all.as_array().unwrap().len();
    assert!(n_all > 20);
    let blur = ok(&mut h, "engine.commands", json!({"filter": "blur"}));
    assert!(!blur.as_array().unwrap().is_empty() && blur.as_array().unwrap().len() < n_all);
    assert!(blur.as_array().unwrap().iter().all(|c| c["params"].is_string()));
    let enabled = |id: &str| all.as_array().unwrap().iter().find(|c| c["id"] == id).map(|c| c["enabled"].clone());
    assert_eq!(enabled("file.new"), Some(json!(true)));
    assert_eq!(enabled("layer.new.layer"), Some(json!(false)), "needs a document");
}

#[test]
fn errors_are_errors_not_crashes() {
    let mut h = Headless::new();
    assert!(run_err(&mut h, "no.such.command", json!({})).contains("unknown command"));
    err(&mut h, "doc.inspect", json!({"index": 0}));
    err(&mut h, "doc.open", json!({"path": "/definitely/missing.png"}));
    err(&mut h, "doc.save", json!({}));
    // The session still serves.
    assert_eq!(ok(&mut h, "session.list", json!({}))["documents"], json!([]));
}

#[test]
fn open_png_and_inspect() {
    let dir = tmp("open");
    let img = kition_photo_codecs::Image::from_u8(8, 4, kition_photo_codecs::ChannelLayout::Rgb, vec![200; 96]).unwrap();
    std::fs::File::create(dir.join("in.png"))
        .unwrap()
        .write_all(&kition_photo_codecs::encode(&img, kition_photo_codecs::Format::Png, &Default::default()).unwrap())
        .unwrap();
    let mut h = workspace(&dir);
    let o = ok(&mut h, "doc.open", json!({"path": "in.png"}));
    assert_eq!((o["width"].as_u64(), o["height"].as_u64()), (Some(8), Some(4)));
    let px = run(&mut h, "file.pixel", json!({"x": 1, "y": 1}));
    assert!(px.to_string().contains("0.78"), "{px}");
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// `doc.open` returns why an opened image is incomplete.
#[test]
fn open_reports_decode_warnings() {
    let dir = tmp("open-warnings");
    let jpeg = write_image(&dir, "whole.jpg", kition_photo_codecs::Format::Jpeg);
    std::fs::write(dir.join("cut.jpg"), &jpeg[..jpeg.len() - 4]).unwrap();
    // Two 1x1 frames.
    let mut gif = b"GIF89a\x01\0\x01\0\x80\0\0\0\0\0\xFF\xFF\xFF".to_vec();
    for _ in 0..2 {
        gif.extend_from_slice(b"\x2C\0\0\0\0\x01\0\x01\0\0\x02\x02\x44\x01\0");
    }
    gif.push(0x3B);
    std::fs::write(dir.join("anim.gif"), gif).unwrap();
    let mut h = workspace(&dir);
    let mut warnings = |path: &str| ok(&mut h, "doc.open", json!({"path": path}))["warnings"].clone();
    assert_eq!(warnings("whole.jpg"), json!([]));
    assert_eq!(warnings("cut.jpg"), json!(["JPEG data ends early (the file is truncated or damaged); part of the image is missing"]));
    assert_eq!(warnings("anim.gif"), json!(["only the first of 2 frames was imported"]));
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn affinity_preview_warns_and_requires_a_new_save_path() {
    let dir = tmp("affinity-preview");
    let png = write_image(&dir, "preview.png", kition_photo_codecs::Format::Png);
    // Synthetic v12 envelope; the native document graph is intentionally absent.
    let mut bytes = vec![0; 72];
    bytes[..4].copy_from_slice(b"\x00\xffKA");
    bytes[4..6].copy_from_slice(&12u16.to_le_bytes());
    bytes[8..12].copy_from_slice(b"nsrP");
    bytes[12..16].copy_from_slice(b"#Inf");
    bytes[24..32].copy_from_slice(&72u64.to_le_bytes());
    bytes[64..68].copy_from_slice(b"Prot");
    bytes.extend(b"\xff\xff\xff\xffThmb");
    bytes.extend(1u32.to_le_bytes());
    bytes.extend((png.len() as u32 + 13).to_le_bytes());
    bytes.extend(29u32.to_le_bytes());
    bytes.extend(0u32.to_le_bytes());
    bytes.extend((png.len() as u32).to_le_bytes());
    bytes.push(1);
    bytes.extend(png);
    std::fs::write(dir.join("source.af"), &bytes).unwrap();
    // A renamed layered extension must not bypass source protection.
    std::fs::write(dir.join("renamed.psd"), &bytes).unwrap();
    let mut h = workspace(&dir);
    for name in ["source.af", "renamed.psd"] {
        let opened = ok(&mut h, "doc.open", json!({"path": name}));
        assert!(opened["warnings"].to_string().contains("only its embedded 16×8 PNG preview"));
        assert_eq!(opened["width"], 16);
        let refused = err(&mut h, "doc.save", json!({}));
        assert!(refused.contains("pass `path`"), "{refused}");
        assert!(err(&mut h, "doc.save", json!({"path": "source.af"})).contains("Affinity export"));
        assert_eq!(std::fs::read(dir.join(name)).unwrap(), bytes);
    }
    ok(&mut h, "doc.save", json!({"path": "copy.kphoto"}));
    assert_eq!(ok(&mut h, "doc.save", json!({}))["path"], "copy.kphoto");
    assert_eq!(std::fs::read(dir.join("source.af")).unwrap(), bytes);
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// A save without `path` writes back only to a layered file in its own format.
#[test]
fn save_without_path_never_flattens_over_the_opened_file() {
    let dir = tmp("save-in-place");
    let png = write_image(&dir, "seed.png", kition_photo_codecs::Format::Png);
    let jpg = write_image(&dir, "seed.jpg", kition_photo_codecs::Format::Jpeg);
    let mut h = workspace(&dir);
    let refused = |h: &mut Headless, params: Value| {
        let e = err(h, "doc.save", params);
        assert!(e.contains("pass `path`"), "{e}");
    };

    // A flat file, edited or not, is left unchanged.
    ok(&mut h, "doc.open", json!({"path": "seed.png"}));
    run(&mut h, "layer.newAdjustmentLayer.curves", json!({"points": [[0, 0], [128, 170], [255, 255]]}));
    refused(&mut h, json!({}));
    assert_eq!(std::fs::read(dir.join("seed.png")).unwrap(), png);
    ok(&mut h, "doc.open", json!({"path": "seed.jpg"}));
    refused(&mut h, json!({}));
    assert_eq!(std::fs::read(dir.join("seed.jpg")).unwrap(), jpg);

    // An explicit path, even the opened file's own, still writes and reports what was lost.
    let r = ok(&mut h, "doc.save", json!({"path": "seed.jpg"}));
    assert!(r["warnings"].to_string().contains("lossy"), "{r}");

    // A layered file saves in place in its own format, but not converted over itself.
    ok(&mut h, "doc.select", json!({"index": 0}));
    ok(&mut h, "doc.save", json!({"path": "layered.psd"}));
    ok(&mut h, "doc.open", json!({"path": "layered.psd"}));
    let psd = std::fs::read(dir.join("layered.psd")).unwrap();
    refused(&mut h, json!({"format": "png"}));
    assert_eq!(std::fs::read(dir.join("layered.psd")).unwrap(), psd);
    assert_eq!(ok(&mut h, "doc.save", json!({}))["path"], "layered.psd");
    assert!(kition_photo_io::is_psd(&std::fs::read(dir.join("layered.psd")).unwrap()));

    // Once saved as .kphoto, a flat-born document saves in place there.
    ok(&mut h, "doc.select", json!({"index": 0}));
    ok(&mut h, "doc.save", json!({"path": "work.kphoto"}));
    assert_eq!(ok(&mut h, "doc.save", json!({}))["path"], "work.kphoto");
    assert_eq!(std::fs::read(dir.join("seed.png")).unwrap(), png);

    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn filesystem_policy_rejects_absolute_and_escaping_paths_before_effects() {
    let base = tmp("filesystem-policy");
    let root = base.join("workspace");
    let outside = base.join("outside");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    write_image(&root, "inside.png", kition_photo_codecs::Format::Png);
    let mut h = workspace(&root);

    ok(&mut h, "doc.open", json!({"path": "inside.png"}));
    let absolute = outside.join("absolute.png");
    let e = err(&mut h, "doc.save", json!({"path": absolute.to_string_lossy()}));
    assert!(e.contains("automation path rejected"), "{e}");
    assert!(!absolute.exists());

    for path in ["../outside/traversal.png", "..\\outside\\mixed.png", "C:/outside/prefix.png", ""] {
        err(&mut h, "doc.save", json!({"path": path}));
    }
    assert!(!outside.join("traversal.png").exists());
    assert!(!outside.join("mixed.png").exists());

    let e = run_err(&mut h, "layer.objectLayers.exportContents", json!({"path": "outside.bin"}));
    assert!(e.contains("ambient filesystem paths"), "{e}");
    drop(h);
    std::fs::remove_dir_all(base).unwrap();
}

/// The template workflow stays in memory, including saving nested contents back to the parent.
#[test]
fn embedded_object_layers_can_be_edited_saved_and_unpacked_without_file_authority() {
    let mut h = Headless::new();
    ok(&mut h, "doc.new", json!({"width": 16, "height": 12, "background": "white"}));
    run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}));
    let outer = run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}))["layer"].clone();
    // An explicit target works even with a regular pixel layer selected.
    run(&mut h, "layer.new.layer", json!({"name": "Other layer"}));
    assert_eq!(run(&mut h, "layer.objectLayers.editContents", json!({"layer": outer}))["document"], 1);
    assert_eq!(run(&mut h, "layer.objectLayers.editContents", json!({}))["document"], 2);
    run(&mut h, "layer.setProps", json!({"name": "Edited photo", "opacity": 0.5}));
    assert_eq!(run(&mut h, "layer.objectLayers.saveContents", json!({}))["updated"], true);
    ok(&mut h, "doc.close", json!({}));
    run(&mut h, "layer.objectLayers.saveContents", json!({}));
    ok(&mut h, "doc.close", json!({}));
    assert_eq!(ok(&mut h, "session.list", json!({}))["documents"].as_array().unwrap().len(), 1);

    // Reopening the saved nested source proves both in-memory parent updates survived closing.
    run(&mut h, "layer.objectLayers.editContents", json!({"layer": outer}));
    run(&mut h, "layer.objectLayers.editContents", json!({}));
    let doc = ok(&mut h, "doc.inspect", json!({}));
    assert_eq!(doc["layers"][0]["name"], "Edited photo");
    assert_eq!(doc["layers"][0]["opacity"], 0.5);
    ok(&mut h, "doc.close", json!({}));
    ok(&mut h, "doc.close", json!({}));
    let unpacked = run(&mut h, "layer.objectLayers.convertToLayers", json!({"layer": outer}))["layer"].clone();
    run(&mut h, "layer.objectLayers.convertToLayers", json!({"layer": unpacked}));
    let doc = ok(&mut h, "doc.inspect", json!({}));
    assert!(doc["layers"].as_array().unwrap().iter().all(|l| l["kind"] == "raster"));
}

#[test]
fn object_layer_commands_refuse_real_linked_files_without_changing_the_session() {
    use kition_photo_engine::doc::{LayerContent, SmartSource};

    let dir = tmp("linked-object-layer");
    let original = write_image(&dir, "external.png", kition_photo_codecs::Format::Png);
    let mut session = kition_photo_engine::Session::new();
    session.execute("file.new", json!({"width": 16, "height": 8, "background": "white"})).unwrap();
    let layer = session.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap()["layer"].clone();
    let state = session.active_mut().unwrap();
    let LayerContent::Smart(smart) = &mut std::sync::Arc::make_mut(&mut state.doc).layers[0].content else { panic!("object layer") };
    smart.source = SmartSource::Linked { path: dir.join("external.png").to_string_lossy().into_owned() };
    std::fs::write(dir.join("parent.kphoto"), kition_photo_engine::object_layer_cmds::encode_source(&state.doc).unwrap()).unwrap();
    let mut h = workspace(&dir);
    ok(&mut h, "doc.open", json!({"path": "parent.kphoto"}));
    let before = ok(&mut h, "doc.inspect", json!({}));
    for id in ["layer.objectLayers.editContents", "layer.objectLayers.convertToLayers"] {
        let e = run_err(&mut h, id, json!({"layer": layer}));
        assert!(e.contains("ambient filesystem paths"), "{e}");
        assert_eq!(ok(&mut h, "doc.inspect", json!({})), before);
        assert_eq!(ok(&mut h, "session.list", json!({}))["documents"].as_array().unwrap().len(), 1);
    }
    assert_eq!(std::fs::read(dir.join("external.png")).unwrap(), original);
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Closing the changed contents of an object layer saves them into the layer, also when they were saved as a
/// file before; when the layer is gone, they stay open. A .kphoto file of their own has all of them while it is as
/// it was saved, and a PSD does not.
#[test]
fn closing_object_contents_keeps_what_cannot_go_into_the_layer() {
    let dir = tmp("object-contents");
    let mut h = workspace(&dir);
    let shown = |h: &mut Headless| decode_render(&ok(h, "doc.render", json!({"index": 0, "maxSide": 0}))).to_rgba8()[..4].to_vec();
    ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
    cover(&mut h, "#ff0000");
    let layer = run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}))["layer"].clone();
    run(&mut h, "layer.objectLayers.editContents", json!({}));
    cover(&mut h, "#0000ff");
    ok(&mut h, "doc.save", json!({"path": "contents.kphoto"}));
    cover(&mut h, "#00ff00");
    assert_eq!(shown(&mut h), [255, 0, 0, 255]);
    ok(&mut h, "doc.close", json!({"index": 1}));
    assert_eq!(shown(&mut h), [0, 255, 0, 255]);

    // A selection that floats is where it was moved to: it shows what is below the place it left.
    run(&mut h, "layer.objectLayers.editContents", json!({"layer": layer}));
    cover(&mut h, "#ffff00");
    cover(&mut h, "#0000ff");
    run(&mut h, "select.rect", json!({"x": 0, "y": 0, "width": 1, "height": 1}));
    run(&mut h, "select.float", json!({"dx": 1}));
    ok(&mut h, "doc.close", json!({"index": 1}));
    assert_eq!(shown(&mut h), [255, 255, 0, 255]);

    for (file, now) in [("own.kphoto", [255, 255, 0, 255]), ("own.psd", [255, 0, 255, 255])] {
        run(&mut h, "layer.objectLayers.editContents", json!({"layer": layer}));
        cover(&mut h, "#ff00ff");
        ok(&mut h, "doc.save", json!({"path": file}));
        ok(&mut h, "doc.close", json!({"index": 1}));
        assert_eq!(shown(&mut h), now, "{file}");
    }

    run(&mut h, "layer.objectLayers.editContents", json!({"layer": layer}));
    cover(&mut h, "#0000ff");
    ok(&mut h, "doc.select", json!({"index": 0}));
    run(&mut h, "layer.delete", json!({"layer": layer}));
    let before = ok(&mut h, "session.list", json!({}));
    assert_eq!(before["documents"].as_array().unwrap().len(), 2);
    for error in [err(&mut h, "doc.close", json!({"index": 1})), run_err(&mut h, "file.close", json!({"document": 1}))] {
        assert!(error.contains("nothing was closed: the changes of document 1 ") && error.contains("the layer was deleted"), "{error}");
        assert!(error.contains("save a copy of the document as a .kphoto file (file.saveCopy, or doc.save in automation)"), "{error}");
        assert_eq!(ok(&mut h, "session.list", json!({})), before);
    }
    ok(&mut h, "doc.save", json!({"index": 1, "path": "copy.psd"}));
    let gone = |h: &mut Headless| {
        let error = err(h, "doc.close", json!({"index": 1}));
        assert!(error.contains("nothing was closed: the changes of document 1 ") && error.contains("the layer was deleted"), "{error}");
    };
    gone(&mut h);
    // As the error says; another document takes the file, then it is gone.
    let save = |h: &mut Headless, index: usize| ok(h, "doc.save", json!({"index": index, "path": "copy.kphoto"}));
    save(&mut h, 1);
    save(&mut h, 0);
    gone(&mut h);
    save(&mut h, 1);
    std::fs::remove_file(dir.join("copy.kphoto")).unwrap();
    gone(&mut h);
    save(&mut h, 1);
    ok(&mut h, "doc.close", json!({"index": 1}));
    assert_eq!(ok(&mut h, "session.list", json!({}))["documents"].as_array().unwrap().len(), 1);
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Contents of a linked layer that were saved as a PSD count as saved, and closing does not embed them: they stay
/// open and the layer stays linked, whether its file is there or not. They close once they are saved as a .kphoto
/// file, with the layer still linked, or into the layer, which embeds them.
#[test]
fn contents_of_a_linked_layer_saved_as_a_psd_stay_open() {
    let dir = tmp("linked-contents");
    let at = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let file = at("Card.kphoto");
    let linked = SmartSource::Linked { path: file.clone() };
    for embed in [false, true] {
        let mut h = Headless::trusted_local();
        ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
        cover(&mut h, "#ff0000");
        let layer = run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}))["layer"].as_u64().unwrap();
        run(&mut h, "layer.objectLayers.convertToLinked", json!({"path": file}));
        run(&mut h, "layer.objectLayers.editContents", json!({}));
        cover(&mut h, "#0000ff");
        ok(&mut h, "doc.save", json!({"index": 1, "path": at("copy.psd")}));
        std::fs::rename(&file, at("away")).unwrap();
        stays_open(&mut h, 1);
        assert_eq!(source(&h, layer), linked);
        std::fs::rename(at("away"), &file).unwrap();
        stays_open(&mut h, 1);
        assert_eq!(source(&h, layer), linked);
        if embed {
            run(&mut h, "layer.objectLayers.saveContents", json!({}));
        } else {
            ok(&mut h, "doc.save", json!({"index": 1, "path": at("copy.kphoto")}));
        }
        ok(&mut h, "doc.close", json!({"index": 1}));
        assert_eq!((h.session.documents().len(), source(&h, layer) == linked), (1, !embed));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Contents of a layer that is linked to a file close once they were saved to that file, a PSD too, and the layer stays
/// linked. A copy beside it is not the layer's. A flat image has not all of them: they are saved into the layer as well.
#[test]
fn contents_saved_to_the_file_of_their_layer_close() {
    let dir = tmp("linked-own-file");
    let at = |name: &str| dir.join(name).to_str().unwrap().to_string();
    for (name, stays_linked) in [("Card.psd", true), ("Card.png", false)] {
        let linked = SmartSource::Linked { path: at(name) };
        let mut h = Headless::trusted_local();
        ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
        cover(&mut h, "#ff0000");
        ok(&mut h, "doc.save", json!({"path": at(name)}));
        let layer = run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}))["layer"].as_u64().unwrap();
        run(&mut h, "layer.objectLayers.relinkToFile", json!({"path": at(name)}));
        assert_eq!(source(&h, layer), linked);
        run(&mut h, "layer.objectLayers.editContents", json!({}));
        cover(&mut h, "#0000ff");
        if stays_linked {
            ok(&mut h, "doc.save", json!({"index": 1, "path": at("copy.psd")}));
            stays_open(&mut h, 1);
        }
        ok(&mut h, "doc.save", json!({"index": 1, "path": at(name)}));
        ok(&mut h, "doc.close", json!({"index": 1}));
        assert_eq!((h.session.documents().len(), source(&h, layer) == linked), (1, stays_linked), "{name}");
        run(&mut h, "layer.objectLayers.editContents", json!({"layer": layer}));
        assert_eq!(middle(&mut h, 1), [0, 0, 255, 255], "{name}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A change of one frame of a video layer is saved into the layer the contents are in when they close at another frame,
/// also when a file of their own has them as they were before it.
#[test]
fn a_change_of_another_video_frame_is_saved_when_contents_close() {
    let dir = tmp("video-contents");
    for own in [false, true] {
        let mut h = Headless::trusted_local();
        ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
        cover(&mut h, "#ff0000");
        let layer = run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}))["layer"].as_u64().unwrap();
        run(&mut h, "layer.objectLayers.editContents", json!({}));
        run(&mut h, "timeline.add", json!({"duration": 3}));
        run(&mut h, "layer.videoLayers.newBlankVideoLayer", json!({}));
        if own {
            ok(&mut h, "doc.save", json!({"index": 1, "path": dir.join("Card.kphoto")}));
        } else {
            run(&mut h, "layer.objectLayers.saveContents", json!({}));
        }
        run(&mut h, "timeline.setFrame", json!({"frame": 1}));
        run(&mut h, "edit.fill", json!({"color": {"rgb": "#0000ff"}}));
        run(&mut h, "timeline.setFrame", json!({"frame": 0}));
        assert_eq!(middle(&mut h, 1), [255, 0, 0, 255]);
        ok(&mut h, "doc.close", json!({"index": 1}));
        assert_eq!(h.session.documents().len(), 1);
        run(&mut h, "layer.objectLayers.editContents", json!({"layer": layer}));
        assert_eq!(middle(&mut h, 1), [255, 0, 0, 255]);
        run(&mut h, "timeline.setFrame", json!({"frame": 1}));
        assert_eq!(middle(&mut h, 1), [0, 0, 255, 255], "own file: {own}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Card is linked, and Badge in it is changed, saved as a PSD and closed, twice: it goes into Card. Nothing in Card is
/// unsaved by that, so closing Card does not embed it, as closing both at once does not, also after an undo and a
/// redo, or with a selection when the history is cleared. A change of Card itself is unsaved, and closing Card saves it
/// into the layer.
#[test]
fn saved_contents_closed_into_a_linked_object_do_not_embed_it() {
    let dir = tmp("linked-chain");
    let at = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let linked = SmartSource::Linked { path: at("Card.kphoto") };
    let mut h = Headless::trusted_local();
    ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
    cover(&mut h, "#ff0000");
    run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}));
    let card = run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}))["layer"].as_u64().unwrap();
    run(&mut h, "layer.objectLayers.convertToLinked", json!({"path": at("Card.kphoto")}));
    run(&mut h, "layer.objectLayers.editContents", json!({}));
    let badge = h.session.active().unwrap().doc.layers[0].id.0;
    for (color, now) in [("#0000ff", [0, 0, 255, 255]), ("#00ff00", [0, 255, 0, 255])] {
        run(&mut h, "layer.objectLayers.editContents", json!({"layer": badge}));
        cover(&mut h, color);
        ok(&mut h, "doc.save", json!({"index": 2, "path": at("Badge.psd")}));
        ok(&mut h, "doc.close", json!({"index": 2}));
        assert_eq!(middle(&mut h, 1), now);
        stays_open(&mut h, 1);
    }
    assert!(h.session.undo());
    assert_eq!(middle(&mut h, 1), [0, 0, 255, 255]);
    stays_open(&mut h, 1);
    assert!(h.session.redo());
    stays_open(&mut h, 1);
    run(&mut h, "select.rect", json!({"x": 0, "y": 0, "width": 4, "height": 4}));
    stays_open(&mut h, 1);
    run(&mut h, "edit.purge.histories", json!({}));
    stays_open(&mut h, 1);
    assert_eq!((middle(&mut h, 0), source(&h, card)), ([255, 0, 0, 255], linked.clone()));

    run(&mut h, "edit.deselectAll", json!({}));
    cover(&mut h, "#ffff00");
    ok(&mut h, "doc.close", json!({"index": 1}));
    assert_eq!((h.session.documents().len(), middle(&mut h, 0)), (1, [255, 255, 0, 255]));
    assert_ne!(source(&h, card), linked);
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// An image with a file of its own takes the saved contents of its object when they close, and is unsaved then.
#[test]
fn an_image_that_takes_saved_contents_is_unsaved() {
    let dir = tmp("contents-into-a-file");
    let mut h = workspace(&dir);
    ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
    cover(&mut h, "#ff0000");
    run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}));
    ok(&mut h, "doc.save", json!({"path": "Card.kphoto"}));
    run(&mut h, "layer.objectLayers.editContents", json!({}));
    cover(&mut h, "#0000ff");
    ok(&mut h, "doc.save", json!({"index": 1, "path": "Badge.psd"}));
    assert!(!h.session.documents()[0].is_dirty());
    ok(&mut h, "doc.close", json!({"index": 1}));
    assert_eq!((h.session.documents()[0].is_dirty(), middle(&mut h, 0)), (true, [0, 0, 255, 255]));
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The object of a PSD that has its file in it is no linked one: its contents, saved as a PSD, close into the layer.
#[test]
fn contents_of_an_object_inside_a_psd_close_into_it() {
    let dir = tmp("object-inside-a-psd");
    let mut h = workspace(&dir);
    ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
    cover(&mut h, "#ff0000");
    run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}));
    ok(&mut h, "doc.save", json!({"path": "Sheet.psd"}));
    ok(&mut h, "doc.close", json!({}));
    ok(&mut h, "doc.open", json!({"path": "Sheet.psd"}));
    let layer = h.session.documents()[0].doc.layers.last().unwrap().id.0;
    // By the id that the file has in the PSD.
    assert!(matches!(source(&h, layer), SmartSource::Linked { .. }));
    run(&mut h, "layer.objectLayers.editContents", json!({"layer": layer}));
    cover(&mut h, "#0000ff");
    ok(&mut h, "doc.save", json!({"index": 1, "path": "Card.psd"}));
    ok(&mut h, "doc.close", json!({"index": 1}));
    assert_eq!((h.session.documents().len(), middle(&mut h, 0)), (1, [0, 0, 255, 255]));
    assert!(matches!(source(&h, layer), SmartSource::Embedded { .. }));
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The answer to a save says what the PSD does not have of the image, as the check does; a `.kphoto` has it.
#[test]
fn a_save_says_what_a_psd_does_not_keep() {
    let dir = tmp("save-not-kept");
    let mut h = workspace(&dir);
    ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
    run(&mut h, "layer.new.layer", json!({"name": "Ink"}));
    let said = "A PSD does not keep more than one Outer Glow effect of layer \"Ink\": save the image as a Kition Image (.kphoto) to keep it.";
    for glows in 1..=2 {
        run(&mut h, "layer.layerStyle.outerGlow", json!({"add": true}));
        for (params, told) in [
            (json!({"path": "ink.psd"}), glows == 2),
            (json!({"path": "ink.psb"}), glows == 2),
            (json!({"path": "ink.copy", "format": "psd"}), glows == 2),
            (json!({"path": "ink.kphoto"}), false),
        ] {
            let warnings = ok(&mut h, "doc.save", params.clone())["warnings"].clone();
            assert_eq!(warnings.as_array().unwrap().contains(&json!(said)), told, "{glows} glows, {params}: {warnings}");
        }
    }
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Where it may only write, the session knows whether its own file is still as it wrote it: contents close with that,
/// as they always did, and stay open once another program replaced it. A client is given nothing of the file.
#[test]
fn object_contents_saved_where_only_writing_is_granted_close_while_the_file_is_theirs() {
    let dir = tmp("object-contents-write-only");
    let mut h = Headless::with_workspace(AuthorizedWorkspace::new(None, Some(dir.as_path())).unwrap());
    ok(&mut h, "doc.new", json!({"width": 16, "height": 8, "background": "white"}));
    cover(&mut h, "#ff0000");
    let layer = run(&mut h, "layer.objectLayers.convertToObjectLayer", json!({}))["layer"].clone();
    run(&mut h, "layer.objectLayers.editContents", json!({}));
    cover(&mut h, "#0000ff");
    ok(&mut h, "doc.select", json!({"index": 0}));
    run(&mut h, "layer.delete", json!({"layer": layer}));
    ok(&mut h, "doc.save", json!({"index": 1, "path": "copy.kphoto"}));
    std::fs::write(dir.join("copy.kphoto"), b"of another program").unwrap();
    let error = err(&mut h, "doc.close", json!({"index": 1}));
    assert!(error.contains("nothing was closed: the changes of document 1 ") && error.contains("the layer was deleted"), "{error}");
    ok(&mut h, "doc.save", json!({"index": 1, "path": "copy.kphoto"}));
    ok(&mut h, "doc.close", json!({"index": 1}));
    assert_eq!(ok(&mut h, "session.list", json!({}))["documents"].as_array().unwrap().len(), 1);
    assert!(err(&mut h, "doc.open", json!({"path": "copy.kphoto"})).contains("read authority is absent"));
    drop(h);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn previews_preserve_document_indices() {
    let mut h = Headless::new();
    ok(&mut h, "doc.new", json!({"width": 12, "height": 6, "background": "white"}));
    ok(&mut h, "doc.new", json!({"width": 6, "height": 12, "background": "black"}));
    for (args, dimensions, pixel) in
        [(json!({"index": 0, "maxSide": 6}), (6, 3), [255, 255, 255, 255]), (json!({"maxSide": 6}), (3, 6), [0, 0, 0, 255])]
    {
        let image = decode_render(&ok(&mut h, "doc.render", args));
        assert_eq!(image.dimensions(), dimensions);
        assert!(image.to_rgba8().as_chunks::<4>().0.iter().all(|actual| actual[..] == pixel[..]));
    }
    assert_eq!(ok(&mut h, "session.list", json!({}))["active"], 1);
}

/// Agents can open the clipboard as a document of its own.
#[test]
fn new_from_clipboard_opens_the_copy_as_a_document() {
    let mut h = Headless::new();
    ok(&mut h, "doc.new", json!({"width": 40, "height": 30}));
    let r = ok(
        &mut h,
        "batch",
        json!({"steps": [
            {"command": "select.rect", "params": {"x": 5, "y": 5, "width": 12, "height": 7}},
            {"command": "edit.copy"},
            {"command": "file.newFromClipboard"}
        ]}),
    );
    assert_eq!(r["completed"], 3, "{r}");
    let doc = ok(&mut h, "doc.inspect", json!({}));
    assert_eq!((doc["width"].as_u64(), doc["height"].as_u64()), (Some(12), Some(7)), "{doc}");
    assert_eq!(ok(&mut h, "session.list", json!({}))["documents"].as_array().unwrap().len(), 2);
}

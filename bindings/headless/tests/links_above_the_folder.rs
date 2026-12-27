//! An object layer's link counts from the document's folder, and may lead above it: `../` at the
//! start is the host's to follow, as far as the workspace (KHP A29, A42). This is the boundary, so
//! most of it is what stays refused: a link that leaves the workspace, by its steps or through a
//! symbolic link, a hidden file, an absolute path, a URL, a drive, a backslash, a step up in the
//! middle. The link stays in the document as it is, and one that is refused reads as one whose file
//! is not there, so nothing tells whether a file outside the workspace exists.
//!
//! The host is the SDK's own (`kition_headless::HostFolder`), over documents in a subfolder.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::{Path, PathBuf};

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::{Origin, ScreenshotScope, base64};
use kition_kit_server::{KitBackend, OpenRequest, ScreenshotRequest};
use kition_photo_engine::Session;
use kition_photo_engine::doc::{LayerContent, SmartSource};
use kition_photo_kit::PhotoDocument;
use serde_json::{Map, Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");
/// The picture a link may show, and the one no link may.
const SHOWN_RGB: [u8; 3] = [201, 40, 160];
const SECRET_RGB: [u8; 3] = [17, 233, 71];
/// The link every other missing one is compared with: a file that is not there.
const GONE: &str = "../assets/gone.png";

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn png(rgb: [u8; 3]) -> Vec<u8> {
    let mut doc = PhotoDocument::create("pixel.png", 16, 16).unwrap();
    doc.execute("edit.selectAll", json!({})).unwrap();
    doc.execute("edit.fill", json!({ "color": {"rgb": format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])} })).unwrap();
    doc.save(Some("pixel.png")).unwrap()
}

/// `said` without the link it speaks of, in whatever quoting.
fn without(said: &str, link: &str) -> String {
    let quoted = |text: &str| serde_json::to_string(text).unwrap().trim_matches('"').to_owned();
    let once = quoted(link);
    said.replace(&quoted(&once), "<link>").replace(&once, "<link>").replace(link, "<link>")
}

fn shows(rgba: &[u8], rgb: [u8; 3]) -> bool {
    rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 0 && (0..3).all(|c| px[c].abs_diff(rgb[c]) <= 8))
}

/// A 40 x 40 `.kphoto` with one object layer that links to `link` and has no saved preview, so it
/// shows only what its source gives.
fn linked(placed: &Path, link: &str) -> Vec<u8> {
    let mut session = Session::new();
    session.execute("file.new", json!({ "width": 40, "height": 40, "background": "white", "name": "linked.kphoto" })).unwrap();
    session.execute("file.placeLinked", json!({ "path": placed.to_string_lossy(), "fit": false })).unwrap();
    let state = session.active_mut().unwrap();
    let doc = std::sync::Arc::make_mut(&mut state.doc);
    let layer = doc.layers.iter_mut().find(|layer| matches!(layer.content, LayerContent::Smart(_))).unwrap();
    let LayerContent::Smart(smart) = &mut layer.content else { panic!("an object layer") };
    smart.source = SmartSource::Linked { path: link.to_owned() };
    smart.cache = None;
    kition_photo_engine::kdm_model::kphoto::save(doc, None).unwrap()
}

/// The link of the one object layer of the `.kphoto` in `bytes`.
fn link_in(bytes: &[u8]) -> Option<String> {
    let doc = kition_photo_engine::kdm_model::kphoto::open_document(bytes).unwrap();
    doc.layers.iter().find_map(|layer| match &layer.content {
        LayerContent::Smart(smart) => match &smart.source {
            SmartSource::Linked { path } => Some(path.clone()),
            SmartSource::Embedded { .. } => None,
        },
        _ => None,
    })
}

struct Kit {
    kit: Headless<PhotoDocument>,
    folder: HostFolder,
}

impl Kit {
    fn open(&mut self, name: &str) -> String {
        self.kit.open(OpenRequest { file: &self.folder.file(name).unwrap(), read_only: false, create: None }).unwrap().id
    }

    fn run(&mut self, id: &str, command: &str, value: Value) -> Result<Value, String> {
        self.kit.execute(id, command, params(value), Origin::Agent).map(|done| done.result.unwrap_or(Value::Null)).map_err(|e| format!("{e:?}"))
    }

    /// The agent's way to place a picture of the workspace.
    fn place(&mut self, id: &str, path: &str) -> Result<Value, String> {
        self.run(id, "layer.add", json!({ "kind": "raster", "path": path }))
    }

    fn picture(&mut self, id: &str) -> Vec<u8> {
        let shot = self.kit.screenshot(id, &ScreenshotRequest { scope: ScreenshotScope::Canvas, max_size: 64, scale: 1.0, target: None }).unwrap();
        kition_photo_codecs::decode(&shot.png).unwrap().to_rgba8()
    }

    /// What the check says of the object layer whose link is `link`, without the link itself:
    /// nothing when its source is there.
    fn missing(&mut self, id: &str, link: &str) -> Vec<String> {
        let found = self.kit.check(id).unwrap();
        let list = found.get("diagnostics").unwrap_or(&found).as_array().unwrap();
        let said = list.iter().filter(|finding| finding["code"] == "photo.missing-object-source");
        said.map(|finding| without(finding["message"].as_str().unwrap(), link)).collect()
    }
}

/// `workspace/` with documents in `docs/`, pictures beside and above them, and links out of it;
/// `outside/` with the picture no document may show.
fn plant(root: &Path) -> PathBuf {
    let _ = std::fs::remove_dir_all(root);
    for dir in ["workspace/docs/near", "workspace/assets", "workspace/.kept", "outside"] {
        std::fs::create_dir_all(root.join(dir)).unwrap();
    }
    let root = std::fs::canonicalize(root).unwrap();
    let workspace = root.join("workspace");
    let (shown, secret) = (png(SHOWN_RGB), png(SECRET_RGB));
    for name in ["docs/near/a.png", "assets/a.png", "top.png"] {
        std::fs::write(workspace.join(name), &shown).unwrap();
    }
    for name in ["workspace/.kept/a.png", "workspace/assets/.kept.png", "outside/secret.png"] {
        std::fs::write(root.join(name), &secret).unwrap();
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.join("outside/secret.png"), workspace.join("assets/way-out.png")).unwrap();
        std::os::unix::fs::symlink(root.join("outside/nothing.png"), workspace.join("assets/way-to-nothing.png")).unwrap();
        std::os::unix::fs::symlink(root.join("outside"), workspace.join("assets/out")).unwrap();
        std::os::unix::fs::symlink(workspace.join(".kept/a.png"), workspace.join("assets/to-hidden.png")).unwrap();
    }
    root
}

#[test]
fn a_link_reaches_the_workspace_above_the_document_and_no_further() {
    let root = plant(&std::env::temp_dir().join(format!("kition-photo-links-above-{}", std::process::id())));
    let workspace = root.join("workspace");
    let absolute = root.join("outside/secret.png").to_string_lossy().into_owned();
    let inside = workspace.join("assets/a.png").to_string_lossy().into_owned();
    // The files of the workspace, however far above the document's folder.
    let read = ["near/a.png", "./near/a.png", "../assets/a.png", "../top.png", "../docs/near/a.png", "../assets/./a.png"];
    // Out of the workspace, whether something is there or not, by the steps or a symbolic link.
    let mut refused: Vec<String> = [
        "../../outside/secret.png",
        "../../outside/nothing.png",
        "../../workspace/assets/a.png",
        "../../../../../../../../../../../../etc/hosts",
        "../../secret.png",
        // Hidden files, inside and above.
        "../.kept/a.png",
        "../assets/.kept.png",
        ".kept.png",
        // A step up anywhere but at the start, also where it would end inside.
        "near/../near/a.png",
        "near/../../assets/a.png",
        "../docs/../assets/a.png",
        "./../assets/a.png",
        "..",
        "../",
        "../..",
        // No path relative to the document.
        "/assets/a.png",
        "//assets/a.png",
        "..//assets/a.png",
        "~/a.png",
        "../~/a.png",
        "..\\assets\\a.png",
        "../assets\\a.png",
        "C:/a.png",
        "../C:/a.png",
        "http://127.0.0.1:1/a.png",
        "../assets/a.png\n",
    ]
    .map(str::to_owned)
    .to_vec();
    #[cfg(unix)]
    refused.extend(
        ["../assets/way-out.png", "../assets/way-to-nothing.png", "../assets/out/secret.png", "../assets/out/nothing.png", "../assets/to-hidden.png"]
            .map(str::to_owned),
    );
    refused.extend([format!("file://{absolute}"), format!("file://{inside}"), absolute, inside]);

    let links: Vec<String> = [GONE].into_iter().chain(read).map(str::to_owned).chain(refused.iter().cloned()).collect();
    for (n, link) in links.iter().enumerate() {
        std::fs::write(workspace.join(format!("docs/{n}.kphoto")), linked(&workspace.join("assets/a.png"), link)).unwrap();
    }
    std::fs::write(workspace.join("docs/plain.kphoto"), linked(&workspace.join("assets/a.png"), "near/a.png")).unwrap();

    kition_photo_kit::gate_commands(kition_photo_automation::workspace::authorize_engine_step);
    kition_kit::host::set_hosting(kition_kit::host::Hosting { files_only: true });
    let info = KitInfo::from_manifest(MANIFEST, kition_photo_kit::SANDBOXED, kition_photo_kit::EDITOR_STATE).unwrap();
    let mut kit = Kit { kit: Headless::with_kdm_state_port(info), folder: HostFolder::new(&workspace).unwrap() };
    kit.kit.set_host(kit.folder.host());

    let mut wrong = Vec::new();
    let mut gone = Vec::new();
    for (n, link) in links.iter().enumerate() {
        let id = kit.open(&format!("docs/{n}.kphoto"));
        let missing = kit.missing(&id, link);
        // What draws the object layer from its source.
        let _ = kit.run(&id, "layer.selectTop", json!({}));
        let _ = kit.run(&id, "filter.blur.gaussianBlur", json!({ "radius": 0.5 }));
        let picture = kit.picture(&id);
        if link == GONE {
            assert_eq!(missing.len(), 1, "a link to no file is missing");
            gone.clone_from(&missing);
        }
        let there = read.contains(&link.as_str());
        if there && (!missing.is_empty() || !shows(&picture, SHOWN_RGB)) {
            wrong.push(format!("{link:?} is a file of the workspace and is not shown: {missing:?}"));
        }
        if !there && missing != gone {
            wrong.push(format!("{link:?} reads otherwise than a link to no file: {missing:?}, not {gone:?}"));
        }
        if shows(&picture, SECRET_RGB) || (!there && shows(&picture, SHOWN_RGB)) {
            wrong.push(format!("{link:?} was read"));
        }
        let saved = kit.kit.model("model.save", json!({ "documentId": id, "format": "photo" })).unwrap();
        let bytes = base64::decode(saved["data"].as_str().unwrap()).unwrap();
        if link_in(&bytes).as_ref() != Some(link) {
            wrong.push(format!("{link:?} is not the link the saved document holds: {:?}", link_in(&bytes)));
        }
    }
    // The agent places by the same rule: what is refused says what a file that is not there says.
    let id = kit.open("docs/plain.kphoto");
    let refusal = without(&kit.place(&id, GONE).unwrap_err(), GONE);
    for link in read {
        if let Err(error) = kit.place(&id, link) {
            wrong.push(format!("placing {link:?}: {error}"));
        }
    }
    for link in &refused {
        match kit.place(&id, link) {
            Ok(done) => wrong.push(format!("placing {link:?}: {done}")),
            // A name that ends as no picture does is refused for its form, whatever is there.
            Err(error) if link.ends_with(".png") && without(&error, link) != refusal => {
                wrong.push(format!("placing {link:?} says {error}, a file that is not there {refusal}"));
            }
            Err(_) => {}
        }
    }
    if shows(&kit.picture(&id), SECRET_RGB) {
        wrong.push("a picture outside the workspace was placed".to_owned());
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
    let _ = std::fs::remove_dir_all(&root);
}

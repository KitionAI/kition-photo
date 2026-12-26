//! # kition-photo-kit
//!
//! The Photo engine for Kition's in-page editor. Kition draws the whole editor (menus, tools,
//! panels) in its own interface and renders the canvas into a `<canvas>` element; this crate is
//! the engine behind it, compiled to WebAssembly: open a file's bytes, render any part of the
//! image at any scale, run engine commands, inspect the document, and save it.
//!
//! [`PhotoDocument`] implements the Kition SDK's [`KitDocument`] contract and is exported with
//! [`kition_kit::export_kit_document!`]; the native tests check it with
//! [`kition_kit::testing::check_contract`]. Photo's own extras (`selectionOutline`, and the panels'
//! `layerThumbnail`, `maskThumbnail`, `channelThumbnails`, `patternThumbnail`, `selectionThumbnail`,
//! `maskTargetCommands`, `histogram`,
//! `navigatorImage`, `viewState`, the person's view for the host's `view-state` store, and the
//! canvas's live strokes `strokeBegin`, `strokePush`, `strokePushTimed`, `strokeEnd`, `strokeCancel` and `omitLayer`,
//! see [`stroke`], its dragged moves `dragShow` and `dragEnd`, see [`drag`], `addFace`, the Type tool's fonts loaded on demand, and `savePackage`, a
//! `.kphoto` with its assets' bytes for a process no host keeps them for) sit in [`web`].
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod acts;
pub mod agent;
mod channel_view;
mod collab;
mod comments;
mod content;
mod context;
pub mod described;
pub mod document_text;
mod drag;
pub mod export;
pub mod files;
mod fonts;
mod glimpse;
mod kept;
mod mutates;
mod names;
mod outline;
mod panels;
pub mod params;
pub mod place;
mod point;
mod proof;
mod render;
mod resource_rests;
mod rests;
mod stroke;

use kition_kit::{KitCommand, KitDocument, MAX_RENDER_SIDE};
use kition_photo_engine::{Session, command_specs};
use kition_photo_geom::Rect;
use serde_json::{Value, json};

/// Commands a headless kit (`kition-photo`'s SANDBOXED) lists for the agent although a parameter
/// names a file: `file.export`, whose `path` the binding itself refuses to anyone but a person in an
/// ungated native session ([`EXPORT`]); without `path` the bytes come back in the answer.
pub const SANDBOXED: &[&str] = &[EXPORT, "file.placeEmbedded", "layer.add"];

pub use context::EDITOR_STATE;
pub use kition_photo_text::package::fonts_from_package;

/// The gate every document's session runs each command through ([`gate_commands`]).
static COMMAND_GATE: std::sync::OnceLock<fn(&str, &Value) -> kition_photo_engine::Result<()>> = std::sync::OnceLock::new();

/// Gates every command every document runs from now on, including the ones a command runs on its
/// own behalf and `action.play` steps ([`Session::authorize`]): a headless kit (`kition-photo`) sets
/// the automation engine's check for commands that reach the file system on their own, before it
/// opens a document. Documents gated this way leave the commands the gate always refuses (with no
/// parameters) out of [`KitDocument::commands`]. The page's editor sets none.
pub fn gate_commands(gate: fn(&str, &Value) -> kition_photo_engine::Result<()>) {
    let _ = COMMAND_GATE.set(gate);
}

/// A new editing session, behind the gate when one is set. Anyone but a person runs no command
/// that names files ([`files::refuse_for_agent`]). When the SDK says a host owns every file
/// (`kition_kit::host::hosting`, set by `kition-headless` before it opens anything), the session
/// reaches no file by path from the start, so nothing is read by path while the file opens
/// ([`Session::set_host_files_only`]); [`KitDocument::hosted`] says the same once it is open.
pub(crate) fn new_session() -> Session {
    let mut session = Session::new();
    session.authorize = COMMAND_GATE.get().copied();
    session.agent_gate = Some(files::refuse_for_agent);
    if kition_kit::host::hosting().files_only {
        session.set_host_files_only(lend);
    }
    session
}

/// A file a document links to (a linked object layer's source), read through the host: the path
/// is resolved inside the workspace, against the document's folder, and refused outside it.
fn lend(path: &str) -> Option<Vec<u8>> {
    kition_kit::host::read(path).ok()
}

/// One open image and its editing session.
pub struct PhotoDocument {
    session: Session,
    name: String,
    /// The editor states answered to hosts, for putting one back ([`context`]).
    kept: std::sync::Mutex<context::Kept>,
    pick_snapshots: std::sync::Mutex<point::Snapshots>,
    /// The SDK returns this captured view immediately after an ordered receive.
    received_view: Option<Value>,
    /// The stroke being drawn and the layer a drag leaves out ([`stroke`]).
    strokes: stroke::LiveState,
    /// The move being dragged, shown at the pointer ([`drag`]).
    dragged: Option<drag::Dragged>,
    /// A dialog's values shown without running its command, and what the next ones start from
    /// ([`glimpse`]).
    glimpse: Option<glimpse::Glimpse>,
    reduced: Option<glimpse::Reduced>,
    /// The tiles still to encode before an edit records them ([`PhotoDocument::encode_ahead`]).
    ahead: Option<kition_photo_engine::ahead::Ahead>,
    /// The assets [`PhotoDocument::new_assets`] has listed (the editor keeps them in the host's store).
    listed_assets: std::cell::RefCell<std::collections::HashSet<String>>,
    /// How the canvas's pixels reach the screen under Proof Colors and Gamut Warning ([`proof`]).
    display_table: proof::DisplayTable,
    /// What the canvas was given last ([`kept`]).
    kept_picture: kept::KeptPicture,
}

impl PhotoDocument {
    /// The image `session` holds, saved to `name`: a `.psd` or `.psb` keeps every value as the
    /// file stores it (`DocState::psd_values`), so what an agent reads of it is what the file
    /// opens as.
    pub(crate) fn saved_as(mut session: Session, name: &str) -> Self {
        let lower = name.to_ascii_lowercase();
        if let Some(state) = session.active_mut() {
            state.psd_values = lower.ends_with(".psd") || lower.ends_with(".psb");
        }
        Self {
            session,
            name: name.to_owned(),
            received_view: None,
            kept: std::sync::Mutex::new(context::Kept::of(name)),
            pick_snapshots: Default::default(),
            strokes: Default::default(),
            dragged: None,
            glimpse: None,
            reduced: None,
            ahead: None,
            listed_assets: Default::default(),
            display_table: Default::default(),
            kept_picture: Default::default(),
        }
    }

    /// The image as the bytes of another file, named `target`, in that name's format (Save As, Save
    /// as Kition Image, Export as PSD); the document and its name are unchanged. A file that
    /// carries its own pixels is refused while some have not arrived
    /// ([`kition_photo_engine::loading`]): a copy that lacks them would never get them. Under the
    /// name of its own file one that was not read whole is refused, as a save of it is.
    pub fn bytes_as(&self, target: &str) -> Result<Vec<u8>, String> {
        let state = self.state()?;
        if self.names_its_file(target) {
            state.keeps_file(target).map_err(|error| error.to_string())?;
        }
        let native = kition_photo_engine::kition_photo_bridge::is_kition_photo_name;
        if native(target) && !native(&self.name) {
            state.draws_its_objects().map_err(|error| error.to_string())?;
        }
        if !native(target) || state.saves_a_package() {
            state.has_all_pixels().map_err(|error| error.to_string())?;
        }
        self.written_as(target)
    }

    /// The image as it is now as the bytes of a file named `target`: pixels that have not arrived
    /// are not in it. The document's own file is written so ([`KitDocument::save`]): what is
    /// missing never keeps the rest of the person's work from being saved, and the KDM state goes
    /// on naming it, so the save after it arrives has it.
    pub(crate) fn written_as(&self, target: &str) -> Result<Vec<u8>, String> {
        let state = self.state()?;
        if kition_photo_engine::kition_photo_bridge::is_kition_photo_name(target) {
            return state.save_kphoto().map_err(|error| error.to_string());
        }
        let lower = target.to_ascii_lowercase();
        if lower.ends_with(".psd") || lower.ends_with(".psb") {
            return state.psd_bytes(target).map_err(|error| error.to_string());
        }
        let exported = kition_photo_io::export(&state.doc, target, &kition_photo_io::ExportOptions::default()).map_err(|error| error.to_string())?;
        Ok(exported.bytes)
    }

    /// Whether `name` is that of the document's own file, however it is written: many disks hold
    /// `Scan.PSD` and `scan.psd` as one file.
    fn names_its_file(&self, name: &str) -> bool {
        name.to_lowercase() == self.name.to_lowercase()
    }

    /// What a copy named `target` leaves out of the image, as `inspect` lists what its own file
    /// does not keep; `null` for nothing ([`kition_photo_engine::DocState::not_kept_in`]).
    pub fn not_kept_in(&self, target: &str) -> Result<Value, String> {
        Ok(kition_photo_engine::inspect::losses(&self.state()?.not_kept_in(target)))
    }

    /// Whether the document's file carries its own pixels: a `.psd`, or a `.kphoto` that is a
    /// package. Any other `.kphoto` names them, and the host keeps them.
    pub fn carries_pixels(&self) -> bool {
        !kition_photo_engine::kition_photo_bridge::is_kition_photo_name(&self.name) || self.state().is_ok_and(|state| state.saves_a_package())
    }

    /// Notes what of its file the image lacks ([`kition_photo_engine::DocState::unread`]).
    pub(crate) fn hold_unread(&mut self, unread: &[kition_photo_io::Loss]) {
        if let Some(state) = self.session.active_mut() {
            state.unread = unread.to_vec();
        }
    }

    fn state(&self) -> Result<&kition_photo_engine::DocState, String> {
        self.session.active().ok_or_else(|| "no document is open".to_owned())
    }

    /// `area` of `doc` reduced to `width` × `height`, as the canvas shows it.
    fn canvas_pixels(&self, doc: &kition_photo_engine::doc::Document, area: Rect, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let mut pixels = if self.recolored(doc) {
            self.on_canvas(doc, &kition_photo_compose::render_reduced_rect(doc, area, width, height))?
        } else {
            self.kept_picture.picture(doc, area, width, height)
        };
        let grid = channel_view::Grid { area, width: width as usize, height: height as usize };
        channel_view::show(self.state()?, doc, grid, &mut pixels);
        Ok(pixels)
    }

    /// Whether the session's gate, if any, lets the command run at all (with no parameters).
    fn admitted(&self, id: &str) -> bool {
        self.session.authorize.is_none_or(|gate| gate(id, &json!({})).is_ok())
    }

    /// The selection's outline inside the area (`x0`, `y0`)–(`x1`, `y1`), traced every `step`
    /// pixels, as flat segment coordinates `[ax, ay, bx, by, …]`; empty with no selection. The
    /// canvas draws these as marching ants.
    pub fn selection_outline(&self, x0: i32, y0: i32, x1: i32, y1: i32, step: u32) -> Result<Vec<i32>, String> {
        let doc = &self.state()?.doc;
        let Some(mask) = doc.selection.as_ref() else { return Ok(Vec::new()) };
        let bounds = mask.content_bounds().intersect(&Rect::new(x0, y0, x1, y1));
        Ok(outline::outline(mask, bounds, step).into_iter().flat_map(|([ax, ay], [bx, by])| [ax, ay, bx, by]).collect())
    }
}

impl PhotoDocument {
    /// Every command as the person's editor lists it, or (`agent`) with the agent's forms of the
    /// commands an agent is offered.
    fn listed(&self, agent: bool) -> Vec<KitCommand> {
        let mut commands: Vec<KitCommand> = command_specs()
            .iter()
            .filter(|spec| self.admitted(spec.id))
            .map(|spec| {
                KitCommand {
                    id: spec.id.to_owned(),
                    title: spec.label.to_owned(),
                    menu: (!spec.menu.is_empty()).then(|| spec.menu.iter().map(|part| (*part).to_owned()).collect()),
                    shortcut: spec.shortcut.map(str::to_owned),
                    params: Some(spec.params.to_owned()),
                    mutates: mutates::changes_document(spec),
                    enabled: self.session.is_enabled(spec.id),
                    ..Default::default()
                }
                .with_kit_schema()
            })
            .collect();
        // The agent's `<prefix>_export` (kit.json `agent.export`): the bytes in the answer, so no
        // path reaches the engine and it runs headless.
        commands.push(KitCommand {
            id: EXPORT.to_owned(),
            title: "Export…".to_owned(),
            menu: Some(vec!["File".to_owned()]),
            params: Some(
                r##"{"format": "png|jpg|tiff|webp|mp4", "sourceAudio": bool? (mp4), "audio": [cue]? (mp4), "path": str? (absent: the bytes in the answer), "ids": [layer id]? (one layer alone, trimmed to its pixels), "scale": number? (1 is the image's size), "width": px?, "height": px? (one side keeps the aspect ratio), "quality": 1..100? (jpg, lossy webp), "lossless": bool=false (webp), "background": "transparent"|colour object? (jpg takes no transparent)} → {data: base64, mime, bytes, width, height}"##
                    .to_owned(),
            ),
            schema: serde_json::from_str(EXPORT_SCHEMA).ok(),
            mutates: false,
            enabled: self.state().is_ok(),
            ..Default::default()
        });
        commands.extend(render::commands(self.state().is_ok()));
        comments::declare(&mut commands);
        described::fill(&mut commands);
        agent::declare(&mut commands, agent);
        kition_kit::files::declare(&mut commands, files::FILES);
        params::declare(&mut commands);
        acts::declare(&mut commands);
        names::declare(&mut commands);
        agent::finish(&mut commands);
        if agent {
            agent::as_agents_call(&mut commands, self.session.takes_edits());
        }
        commands.extend(kition_kit::comments::navigation_commands());
        commands
    }

    /// The image as a `.kphoto` package: the file a save writes, with the bytes of every asset its
    /// content names (`assets/<sha256>`), for a process that has no host to keep them (a test's
    /// input, a sample), refused while some have not arrived. Nothing is marked saved.
    pub fn save_package(&self) -> Result<Vec<u8>, String> {
        let state = self.state()?;
        state.has_all_pixels().map_err(|error| error.to_string())?;
        state.save_kphoto_package().map_err(|error| error.to_string())
    }

    /// Runs `command` for the local person (`origin` `None`) or for `origin`: the binding's own
    /// commands (export, the agent's preview and measurements), and an agent's command with what
    /// its call gave of the state it reads, for that call only ([`context`]).
    pub(crate) fn run(&mut self, command: &str, params: Value, origin: Option<&kition_photo_engine::Origin>) -> Result<Value, String> {
        // An agent runs only the agent's set (an allow-list, [`agent::refuse_outside`]), in the
        // agent's form: in a process that serves agents (the headless kit) however the call
        // reaches it, and through the person's editor when the call says it is an agent's (a step
        // with an agent origin, on the document or on the agent's draft: kition-sdk 8dfc553).
        let for_agent = origin.is_some_and(|origin| origin.kind == kition_kit::kdm::OriginKind::Agent);
        let served_agent = for_agent || (agent::serves_agents() && self.is_agent());
        if served_agent {
            agent::refuse_outside(command, &params)?;
            // Threads and comments by their typed ids, layers in an anchor too ([`agent::comment_call`]).
            if agent::AGENT_COMMENTS.contains(&command) {
                let label = origin.and_then(|origin| origin.label.as_deref());
                let call = agent::comment_call(self.state()?, command, &params, label)?;
                let answer = self.run_unchecked(command, call, origin)?;
                return Ok(agent::comment_answer(self.state()?, command, answer));
            }
        }
        // The editor's commands an agent keeps, written in the agent's form ([`agent::translate`]).
        // Kition's agent tools refuse an agent the editor's own form (`agent.editorOnly`).
        // An agent's call of one in any form, answered with typed ids.
        if agent::KEPT_EDITOR.contains(&command) && (served_agent || agent::agent_form(command, &params)) {
            return self.run_kept(command, &params, origin);
        }
        if kition_kit::comments::NAVIGATION.contains(&command) {
            let listed = self.run_unchecked("comment.list", json!({}), origin)?;
            return kition_kit::comments::navigate(command, &params, &listed).map_err(|error| error.to_string());
        }
        self.run_unchecked(command, params, origin)
    }

    /// The editor's calls of an agent's call of a kept editor command, as one step: a failure
    /// takes back what the call changed. The answer names layers by their typed ids.
    fn run_kept(&mut self, command: &str, params: &Value, origin: Option<&kition_photo_engine::Origin>) -> Result<Value, String> {
        let calls = agent::translate(command, params)?;
        // One origin from the first call to the last: a gesture never spans two undo scopes, so
        // going back to the person's between two calls would make each a step of its own.
        let previous = origin.map(|origin| self.session.set_origin(Some(origin.clone())));
        let done = self.run_calls(command, calls, origin);
        if let Some(previous) = previous {
            self.session.set_origin(previous);
        }
        done.map(agent::typed_answer)
    }

    fn run_calls(&mut self, command: &str, calls: Vec<agent::Call>, origin: Option<&kition_photo_engine::Origin>) -> Result<Value, String> {
        let key = (calls.len() > 1).then(|| format!("{command}#agent#{}", self.revision()));
        let start = self.session.begin_step().ok();
        let done = calls.into_iter().try_fold(Value::Null, |_, call| {
            let mut step = call.params;
            if let Some(key) = &key {
                step["coalesce"] = json!(key);
            }
            self.run_unchecked(&call.command, step, origin)
        });
        match (done, start) {
            (Ok(last), Some(start)) => self.session.end_step(start).map(|()| last).map_err(engine_error),
            (Err(error), Some(start)) => {
                self.session.take_back(start);
                Err(error)
            }
            (done, None) => done,
        }
    }

    fn run_unchecked(&mut self, command: &str, params: Value, origin: Option<&kition_photo_engine::Origin>) -> Result<Value, String> {
        params::check(command, &params)?;
        if command == EXPORT {
            let agent = self.is_agent() || origin.is_some_and(|origin| origin.kind == kition_kit::kdm::OriginKind::Agent);
            return self.export_command(&params, agent);
        }
        if command == render::RENDER {
            return self.render_view(&params);
        }
        if command == render::MEASURE {
            return self.measure(&params);
        }
        if command == RESTORE_VIEW_STATE {
            return self.restore_view_state_command(&params, origin);
        }
        let agent = self.is_agent() || origin.is_some_and(|origin| origin.kind == kition_kit::kdm::OriginKind::Agent);
        let engine = move |doc: &mut Self, params: Value| {
            let was_open = doc.session.active().is_some();
            // A person's Brush or Pencil commit takes the live stroke's pixels (`stroke.rs`).
            let offered = !agent && doc.offer_live_stroke(command);
            let result = match origin {
                Some(origin) => doc.session.execute_as(command, params, origin).map_err(engine_error),
                None => doc.session.execute(command, params).map_err(engine_error),
            };
            if offered {
                doc.withdraw_live_stroke();
            }
            let result = result?;
            Ok(if was_open && doc.session.active().is_none() { json!({"closed":true}) } else { result })
        };
        // The engine reads a command's `layer` as an id only, and takes any other value for the
        // active layer: a name or `"#n"` names a layer only for a command that reads the active
        // one, which resolves it below or in `given`.
        if !acts::reads_of(command).active
            && let Some(value) = params.get("layer").filter(|value| !value.is_null() && !value.is_u64())
        {
            return Err(context::invalid(format!(
                "`layer` is {value}: `{command}` takes a layer by its id as inspect lists it, not by a name or a place in the stack"
            )));
        }
        // The agent's own commands say what they act on and hold the editor's state themselves.
        if agent && !context::moves_the_editor(command) && !kition_photo_engine::agent_cmds::COMMANDS.contains(&command) {
            let mut params = params;
            let given = self.given(command, &mut params)?;
            return self.bracketed(given, |doc| engine(doc, params));
        }
        // `layer` given as "#n" or a name names that layer for anyone, never the active one.
        let mut params = params;
        if acts::reads_of(command).active
            && let Some(text) = params.get("layer").and_then(Value::as_str).map(str::to_owned)
        {
            let doc = &self.state()?.doc;
            let id = place::layer_value(doc, &Value::String(text))?;
            params["layer"] = json!(id.0);
        }
        engine(self, params)
    }
}

/// The editor's own command that puts back the view the host kept for this person
/// (`{state, bytes: base64}`, [`PhotoDocument::view_state`]'s), run once the image opens. Not in
/// the command list and refused to agents: a person's view is theirs.
pub const RESTORE_VIEW_STATE: &str = "photo.restoreViewState";

impl PhotoDocument {
    /// This person's view of the image as the host's `view-state` store keeps it
    /// ([`kition_photo_engine::DocState::view_state`]): `[json length u32 LE][json][bytes]`, the
    /// JSON `null` when there is nothing to keep.
    pub fn view_state(&self) -> Result<Vec<u8>, String> {
        let view = self.state()?.view_state();
        let json = match &view.state {
            Some(state) => serde_json::to_vec(state).map_err(|error| error.to_string())?,
            None => b"null".to_vec(),
        };
        let len = u32::try_from(json.len()).map_err(|_| "the view state is too large".to_owned())?;
        let mut out = Vec::with_capacity(4 + json.len() + view.bytes.len());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&json);
        out.extend_from_slice(&view.bytes);
        Ok(out)
    }

    /// Puts back a view [`PhotoDocument::view_state`] answered (its JSON and bytes): no edit, the
    /// document stays as clean as it was. `null` changes nothing.
    pub fn restore_view_state(&mut self, state: &Value, bytes: &[u8]) -> Result<(), String> {
        if state.is_null() {
            return Ok(());
        }
        self.session.active_mut().ok_or_else(|| "no document is open".to_owned())?.put_view_state(state, bytes).map_err(engine_error)
    }

    fn restore_view_state_command(&mut self, params: &Value, origin: Option<&kition_photo_engine::Origin>) -> Result<Value, String> {
        if self.is_agent() || origin.is_some_and(|origin| origin.kind == kition_kit::kdm::OriginKind::Agent) {
            return Err(context::disabled(format!("`{RESTORE_VIEW_STATE}` puts back the person's own view; it is not the agent's")));
        }
        let state = params.get("state").cloned().unwrap_or(Value::Null);
        let bytes = match params.get("bytes") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::String(text)) => base64_decode(text).ok_or_else(|| context::invalid("`bytes` is not base64"))?,
            Some(other) => return Err(context::invalid(format!("`bytes` is base64 text, not {other}"))),
        };
        self.restore_view_state(&state, &bytes)?;
        Ok(json!({}))
    }
}

/// `file.export {format, path, scale, width, height, quality, lossless, background}` (KitCommon
/// CM-F1, CM-F2): the image flattened to PNG, JPEG, TIFF or WebP ([`export`]). Without `path` its
/// bytes are in the answer (base64 `data`), for the agent's `<prefix>_export` (KHP A41) and the
/// editor's Export dialog; with `path` it is written there. The document is unchanged.
const EXPORT: &str = "file.export";

/// `file.export`'s parameters, each naming the formats it applies to (KitCommon CM-F3).
const EXPORT_SCHEMA: &str = r##"{
"format":{"type":"string","enum":["png","jpg","tiff","webp","mp4"],"required":true,"description":"The file format: png, jpg, tiff, webp or mp4 (the timeline with sound)."},
"path":{"type":"string","description":"Where to write the file. Absent: the bytes come back in the answer as base64 `data`. Refused for an agent and in a kit whose host owns the files."},
"ids":{"type":"array","items":{"type":"string"},"description":"Formats: png, jpg, tiff, webp. Only this layer, by its id as file.inspect lists it: the layer alone, trimmed to its pixels. Absent: the whole image. One layer per call."},
"scale":{"type":"number","description":"The size as a factor of the image's own, 1 being its size (0.5 half, 2 double). Not with `width` or `height`."},
"width":{"type":"integer","minimum":1,"maximum":30000,"description":"The width in pixels; alone, the height keeps the aspect ratio. Not with `scale`."},
"height":{"type":"integer","minimum":1,"maximum":30000,"description":"The height in pixels; alone, the width keeps the aspect ratio. Not with `scale`."},
"quality":{"type":"integer","minimum":1,"maximum":100,"default":90,"description":"Formats: jpg, webp. The quality, 1–100 (default 90); webp takes it only when not `lossless`."},
"sourceAudio":{"type":"boolean","title":"Include original sound","default":true,"description":"Formats: mp4. Include the original sound from the document."},
"audio":{"type":"array","items":{"type":"object","additionalProperties":true},"description":"Formats: mp4. Sound cues with base64 data and optional name, at, offset, duration, gain, loop, fadeIn and fadeOut. Times in seconds. Export tools accept a workspace path in place of data."},
"lossless":{"type":"boolean","default":false,"description":"Formats: webp. Lossless instead of `quality`."},
"background":{"oneOf":[{"type":"string","enum":["transparent"]},{"type":"object","additionalProperties":true}],"description":"\"transparent\" keeps transparent pixels (png, tiff, webp; their default), or a colour object ({\"rgb\": \"#RRGGBB\"}) they are flattened onto (jpg and mp4 default to white and take no \"transparent\")."}
}"##;

/// The layer `file.export`'s `ids` names: one layer id as `file.inspect` lists it, a number or its
/// digits as text.
fn export_layer_id(ids: &Value) -> Result<kition_photo_engine::doc::LayerId, String> {
    let list = ids.as_array().ok_or_else(|| context::invalid(format!("`ids` must be a list of layer ids, not {ids}")))?;
    let [id] = list.as_slice() else {
        return Err(context::invalid(format!("`ids` names {} layers: Photo exports one layer per call", list.len())));
    };
    let number = match id {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse::<u64>().ok(),
        _ => None,
    };
    number
        .map(kition_photo_engine::doc::LayerId)
        .ok_or_else(|| context::invalid(format!("`ids` takes a layer's id as file.inspect lists it, not {id}")))
}

impl PhotoDocument {
    /// `file.export` for the local person or the agent (`agent`): the answer of [`export::answer`],
    /// or, with `path`, the file written there and `{path, mime, bytes, width, height}`.
    fn export_command(&self, params: &Value, agent: bool) -> Result<Value, String> {
        let path = match params.get("path") {
            None | Some(Value::Null) => None,
            Some(Value::String(path)) if !path.is_empty() => Some(path.as_str()),
            Some(other) => return Err(context::invalid(format!("`path` must be a file path, not {other}"))),
        };
        if path.is_some() && (agent || COMMAND_GATE.get().is_some() || kition_kit::host::hosting().files_only) {
            return Err(context::disabled(format!(
                "`{EXPORT}` writes no file by path here: the host writes files. Leave `path` out and the bytes come back"
            )));
        }
        let state = self.state()?;
        state.has_all_pixels().map_err(engine_error)?;
        let whole = &state.doc;
        let layer = match params.get("ids") {
            None | Some(Value::Null) => None,
            Some(ids) => Some(export_layer_id(ids)?),
        };
        if layer.is_some() && params.get("format").and_then(Value::as_str) == Some("mp4") {
            return Err(context::invalid("MP4 takes the entire timeline, omit `ids`"));
        }
        let alone = match layer {
            Some(id) => Some(kition_photo_engine::layer_menu_cmds::layer_document(whole, id).map_err(engine_error)?),
            None => None,
        };
        let doc = alone.as_ref().unwrap_or(whole);
        let options = export::options(params, doc.size.width, doc.size.height)?;
        let exported = export::export(doc, &options)?;
        match path {
            None => Ok(export::answer(&exported, options.mime, base64_encode)),
            Some(path) => {
                write_export(path, &exported.bytes)?;
                Ok(json!({ "path": path, "mime": options.mime, "bytes": exported.bytes.len(), "width": exported.width, "height": exported.height }))
            }
        }
    }

    /// The engine's clipboard (what Copy, Copy Merged or Cut took) as PNG `{data, width, height}`,
    /// or `null` when it is empty: the editor puts it on the system clipboard too.
    pub fn clipboard_image(&self) -> Result<Value, String> {
        let Some(doc) = export::clipboard_document(&self.session) else { return Ok(Value::Null) };
        let options = export::options(&json!({"format": "png"}), doc.size.width, doc.size.height)?;
        let exported = export::export(&doc, &options)?;
        Ok(export::answer(&exported, options.mime, base64_encode))
    }

    /// The document's guides as `{horizontal: [px…], vertical: [px…]}`, in the order
    /// `view.moveGuide` and `view.deleteGuide` count them: the editor draws them, moves them and
    /// snaps to them. Reading them changes nothing.
    pub fn guides(&self) -> Result<Value, String> {
        let guides = &self.state()?.doc.guides;
        let horizontal: Vec<f32> = guides.horizontal.iter().map(|guide| guide.position).collect();
        let vertical: Vec<f32> = guides.vertical.iter().map(|guide| guide.position).collect();
        Ok(json!({ "horizontal": horizontal, "vertical": vertical }))
    }
}

impl kition_kit::session::BlobSource for PhotoDocument {
    fn get(&self, hash: &str) -> Option<std::sync::Arc<[u8]>> {
        self.pick_snapshots
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(hash)
            .or_else(|| kition_kit::session::BlobSource::get(self.state().ok()?.kdm()?.blobs(), hash))
    }
}

/// An engine error as a typed failure (`kition_kit::failure`): what the host answers as
/// `command_not_found`, `command_disabled` or `invalid_params` without reading the wording.
pub(crate) fn engine_error(error: kition_photo_engine::EngineError) -> String {
    use kition_kit::failure::{CommandFailure, failure};
    use kition_photo_engine::EngineError;
    let reason = match &error {
        EngineError::UnknownCommand(_) => CommandFailure::NotFound,
        EngineError::BadParams { .. } | EngineError::NoLayer(_) => CommandFailure::InvalidParams,
        EngineError::Disabled(..) | EngineError::NoDocument | EngineError::Cancelled => CommandFailure::Disabled,
        EngineError::Other(_) => return error.to_string(),
    };
    failure(reason, error)
}

/// Standard base64 with padding.
/// Writes an export to `path` (a person's native session only: [`PhotoDocument::export_command`]).
#[cfg(not(target_arch = "wasm32"))]
fn write_export(path: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(path, bytes).map_err(|error| format!("cannot write {path}: {error}"))
}

#[cfg(target_arch = "wasm32")]
fn write_export(path: &str, _bytes: &[u8]) -> Result<(), String> {
    Err(format!("cannot write {path}: no file system on the web; leave `path` out and the bytes come back"))
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let at = |i: usize| u32::from(chunk.get(i).copied().unwrap_or(0));
        let n = (at(0) << 16) | (at(1) << 8) | at(2);
        for k in 0..4 {
            let digit = TABLE.get(((n >> (18 - 6 * k)) & 63) as usize).copied().unwrap_or(b'A');
            out.push(if k <= chunk.len() { char::from(digit) } else { '=' });
        }
    }
    out
}

/// Reads standard base64 (padding optional); `None` for anything else.
fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let digit = |c: u8| -> Option<u32> {
        Some(u32::from(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        }))
    };
    let body = text.trim_end_matches('=').as_bytes();
    if text.len() - body.len() > 2 || body.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3 + 2);
    for chunk in body.chunks(4) {
        let mut n = 0u32;
        for (i, c) in chunk.iter().enumerate() {
            n |= digit(*c)? << (18 - 6 * i);
        }
        let [_, a, b, c] = n.to_be_bytes();
        out.extend_from_slice([a, b, c].get(..chunk.len().saturating_sub(1))?);
    }
    Some(out)
}

impl KitDocument for PhotoDocument {
    fn batch_settler(&self) -> Option<kition_kit::BatchSettler> {
        let psd = self.state().is_ok_and(|state| state.psd_values);
        Some(Box::new(move |tx| {
            kition_photo_engine::kdm_model::settle_batch(tx, psd).map_err(|error| error.to_string())?;
            // The engine stores f32; PSD stores layer fractions as bytes as well.
            for (ty, fields) in [("Image", &["dpi"][..]), ("Layer", &["opacity", "fillOpacity"][..])] {
                for id in tx.objects_of_type(ty) {
                    for field in fields {
                        let value = tx.get(&id, field).map_err(|error| error.to_string())?;
                        let number = value.as_f64().ok_or_else(|| format!("{ty}.{field} must be a number"))? as f32;
                        let stored = if psd && ty == "Layer" {
                            kition_photo_io::stored::psd_fraction(number)
                        } else if psd && ty == "Image" {
                            // PSD ResolutionInfo is 16.16 fixed point (the schema caps it at 30,000).
                            ((f64::from(number) * 65536.0).round() / 65536.0) as f32
                        } else {
                            number
                        };
                        let stored = json!(stored);
                        if stored != value {
                            tx.set(&id, field, stored).map_err(|error| error.to_string())?;
                        }
                    }
                }
            }
            Ok(())
        }))
    }

    /// Opens a PSD, PSB, `.kphoto`, or flat image from its bytes. `name` picks the format. A
    /// `.kphoto` opens its KDM state, so the document keeps its collaboration identity across
    /// saves.
    fn open(name: &str, bytes: &[u8]) -> Result<Self, String> {
        let mut session = new_session();
        session.open_file(name, bytes).map_err(|error| error.to_string())?;
        Ok(Self::saved_as(session, name))
    }

    fn create(name: &str, width: u32, height: u32) -> Result<Self, String> {
        let mut session = new_session();
        // Named after its file, as an opened document is.
        session
            .execute("file.new", json!({ "width": width, "height": height, "background": "white", "name": name }))
            .map_err(|error| error.to_string())?;
        // A new document is a document from the start: its identity is in its first save.
        if let Some(state) = session.active_mut() {
            state.name_new_document();
        }
        Ok(Self::saved_as(session, name))
    }

    fn width(&self) -> u32 {
        self.state().map_or(0, |state| state.doc.size.width)
    }

    fn height(&self) -> u32 {
        self.state().map_or(0, |state| state.doc.size.height)
    }

    /// Size, color mode, bit depth, and how many layers.
    fn summary(&self) -> String {
        self.state().map_or_else(
            |_| "no image".to_owned(),
            |state| {
                let doc = &state.doc;
                format!("{} x {} px, {:?}, {}-bit, {} layers", doc.size.width, doc.size.height, doc.mode, doc.depth.bits(), doc.walk().len())
            },
        )
    }

    fn revision(&self) -> u64 {
        self.state().map_or(0, |state| state.revision)
    }

    fn dirty(&self) -> bool {
        self.state().is_ok_and(kition_photo_engine::DocState::is_dirty)
    }

    /// Draws what the canvas shows: with a live stroke so far, without a layer a drag leaves out
    /// ([`stroke`]); the document itself otherwise. View › Proof Colors, Gamut Warning and 32-bit
    /// Preview Options show in it ([`proof`]), and so do the Quick Mask, the channels and the layer
    /// mask the person looks at ([`channel_view`]).
    fn render(&self, x: f64, y: f64, scale: f64, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let shown = self.shown()?;
        let doc: &kition_photo_engine::doc::Document = &shown;
        let (width, height) = (width.clamp(1, MAX_RENDER_SIDE), height.clamp(1, MAX_RENDER_SIDE));
        let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
        let x0 = x.floor() as i32;
        let y0 = y.floor() as i32;
        let span_x = ((f64::from(width) / scale).ceil() as i32).max(1);
        let span_y = ((f64::from(height) / scale).ceil() as i32).max(1);
        let area = Rect::new(x0, y0, x0.saturating_add(span_x), y0.saturating_add(span_y));
        if let Some((small, k @ 2..)) = self.glimpsed_document() {
            return self.enlarged(small, k, area, width, height);
        }
        if scale <= 1.0 {
            return self.canvas_pixels(doc, area, width, height);
        }
        // Enlarge exact pixels: render the small area once, then repeat each pixel.
        let source = kition_photo_compose::render(doc, area);
        let (sw, sh) = (source.rect.width() as usize, source.rect.height() as usize);
        let grid = channel_view::Grid { area: source.rect, width: sw, height: sh };
        let mut source = self.on_canvas(doc, &source)?;
        channel_view::show(self.state()?, doc, grid, &mut source);
        let mut out = vec![0u8; width as usize * height as usize * 4];
        let fx = x - f64::from(x0);
        let fy = y - f64::from(y0);
        for row in 0..height as usize {
            let sy = ((row as f64 / scale) + fy).floor() as usize;
            if sy >= sh {
                break;
            }
            for col in 0..width as usize {
                let sx = ((col as f64 / scale) + fx).floor() as usize;
                if sx >= sw {
                    break;
                }
                let from = (sy * sw + sx) * 4;
                let to = (row * width as usize + col) * 4;
                if let (Some(dst), Some(src)) = (out.get_mut(to..to + 4), source.get(from..from + 4)) {
                    dst.copy_from_slice(src);
                }
            }
        }
        Ok(out)
    }

    fn render_area(&self, x0: i32, y0: i32, x1: i32, y1: i32, width: u32, height: u32) -> Result<Vec<u8>, String> {
        let shown = self.shown()?;
        let doc: &kition_photo_engine::doc::Document = &shown;
        let (width, height) = (width.clamp(1, MAX_RENDER_SIDE), height.clamp(1, MAX_RENDER_SIDE));
        let area = Rect::new(x0, y0, x1.max(x0.saturating_add(1)), y1.max(y0.saturating_add(1)));
        if let Some((small, k @ 2..)) = self.glimpsed_document() {
            return self.enlarged(small, k, area, width, height);
        }
        self.canvas_pixels(doc, area, width, height)
    }

    fn execute(&mut self, command: &str, params: Value) -> Result<Value, String> {
        self.run(command, params, None)
    }

    fn package_resources(&self) -> Vec<String> {
        kition_kit::resources::paths(kition_kit::resources::FONTS, kition_photo_text::package::wanted())
    }

    /// The fonts of a drawing's text, which becomes outlines when it opens.
    fn package_resources_to_open(name: &str, bytes: &[u8]) -> Vec<String> {
        if kition_photo_io::opens_as_svg(name, bytes) {
            kition_photo_io::svg::want_fonts(bytes);
        }
        kition_kit::resources::paths(kition_kit::resources::FONTS, kition_photo_text::package::wanted())
    }

    fn add_package_resource(path: &str, bytes: Vec<u8>) -> bool {
        kition_kit::resources::file_of(kition_kit::resources::FONTS, path).is_some_and(|file| {
            let key = face_key(&bytes);
            let families = kition_photo_text::package::add(file, bytes);
            let added = families.len();
            if added > 0 {
                given_faces().insert(key, families);
            }
            added > 0
        })
    }

    fn font_families(&self) -> Vec<kition_kit::fonts::FontUse> {
        self.fonts_named()
    }

    /// A type command keeps what it measured in the image, so it waits for the fonts it is set in.
    fn command_fonts(&self, command: &str, params: &Value) -> Vec<kition_kit::fonts::FontUse> {
        self.fonts_for_command(command, params)
    }

    fn add_fonts(files: Vec<kition_kit::fonts::FontFile>) -> usize {
        kition_photo_text::lent::add(files.into_iter().map(|file| (file.bytes, file.indices)).collect())
    }

    fn set_font_families(families: &[kition_kit::fonts::FontFamilyEntry]) {
        kition_photo_text::lent::set_lendable(families.iter().map(|family| (family.font_family.clone(), family.local_name.clone())));
    }

    fn resources_came(&mut self) {
        self.draw_waiting_type();
    }

    /// A host that owns every file (KHP A29, section 10.6): from now on the engine reaches no file
    /// by path, starts no program and scans no font folder ([`Session::set_host_files_only`]).
    fn hosted(&mut self, hosting: &kition_kit::host::Hosting) {
        if hosting.files_only {
            self.session.set_host_files_only(lend);
        }
    }

    fn editor_state(&self) -> Value {
        self.take_editor_state()
    }

    fn restore_editor_state(&mut self, saved: &Value) -> Result<(), String> {
        if self.received_view.take().as_ref() == Some(saved) {
            // follow_kdm already retained the personal view and selected a surviving neighbour.
            return Ok(());
        }
        self.put_back(saved)
    }

    fn carry_kdm_state_objects(&mut self, previous: &Self) -> Result<(), String> {
        previous.take_editor_state();
        self.kept = std::sync::Mutex::new(previous.kept.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
        self.pick_snapshots = std::sync::Mutex::new(previous.pick_snapshots.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone());
        Ok(())
    }

    fn reconcile_reread(&mut self, fresh: &Self) -> Result<bool, String> {
        let saved = self.take_editor_state();
        self.session.reconcile_reread(&fresh.state()?.doc).map_err(|error| error.to_string())?;
        self.hold_unread(&fresh.state()?.unread);
        self.put_back(&saved)?;
        Ok(true)
    }

    fn fork_for_premises(&self) -> Result<Self, String> {
        // A fork for planning is the live KDM state's own (its snapshot, on the same line and at the
        // same version), whatever the file's format: a PSD reopened from its bytes would be a new
        // KDM state, in which a plan's step cannot say which object it made (an agent's `as`).
        let state = self.state()?;
        let mut fork = match state.kdm() {
            Some(kdm) => {
                let mut session = new_session();
                session
                    .open_snapshot(&kdm.snapshot().map_err(|error| error.to_string())?, kdm.blobs().clone(), &self.name)
                    .map_err(|error| error.to_string())?;
                if let Some(opened) = session.active_mut() {
                    opened.path.clone_from(&state.path);
                }
                Self::saved_as(session, &self.name)
            }
            _ => Self::open(&self.name, &self.bytes_as(&self.name)?)?,
        };
        if let Some(opened) = fork.session.active_mut() {
            opened.unread.clone_from(&state.unread);
            opened.keep_rendered(&state.doc);
        }
        fork.carry_kdm_state_objects(self)?;
        fork.restore_editor_state(&self.editor_state())?;
        Ok(fork)
    }

    fn blob_source(&self) -> Option<&dyn kition_kit::session::BlobSource> {
        self.state().ok()?.kdm()?;
        Some(self)
    }

    fn set_context(&mut self, context: &kition_kit::CallContext) -> Result<(), String> {
        self.set_call_context(context)
    }

    fn under(&self, command: &str, params: &Value) -> Result<Option<kition_kit::Under>, String> {
        let under = self.under_call(command, params)?;
        // Served to agents, a layer is its tool id `layer:<n>` (the model's `toolId`), as the
        // guard reads others' changes.
        Ok(if agent::serves_agents() { under.map(agent::typed_under) } else { under })
    }

    /// What an agent's step depends on, asked of the person's editor (`ai/premise`): answered as the
    /// headless `kition-photo` answers it, the comments' premises and the derived values too.
    fn as_agent<T>(&self, read: impl FnOnce(&Self) -> T) -> T {
        agent::for_agent(|| read(self))
    }

    fn covered(&self, command: &str, params: &Value, objects: &[kition_kit::CoveredAsk]) -> Result<Option<kition_kit::CoveredAt>, String> {
        let at = self.covered_at(command, params, objects)?;
        Ok(if agent::serves_agents() { at.map(agent::typed_covered) } else { at })
    }

    fn content_at(&self, ask: &kition_kit::ContentAsk, history: &dyn kition_kit::HistoricalBlobs) -> Result<Option<bool>, String> {
        content::changed(self, ask, history)
    }

    fn covered_at(
        &self,
        command: &str,
        params: &Value,
        objects: &[kition_kit::CoveredAsk],
        history: &dyn kition_kit::HistoricalBlobs,
    ) -> Result<Option<kition_kit::CoveredAt>, String> {
        let at = self.covered_with_history(command, params, objects, history)?;
        // Served to agents, a layer is its tool id, as in `under`.
        Ok(if agent::serves_agents() { at.map(agent::typed_covered) } else { at })
    }

    fn derived(&self, ids: &[Value], names: &[String]) -> Result<Vec<kition_kit::DerivedValues>, String> {
        let values = self.derived_values(ids, names)?;
        // Served to agents, keyed by the tool id change sets name a layer by.
        Ok(if agent::serves_agents() { agent::typed_derived(values) } else { values })
    }

    /// The document as JSON: size, mode, depth, layers, history, selection.
    fn inspect(&self) -> Result<Value, String> {
        if agent::serves_agents() {
            return self.agent_inspect();
        }
        Ok(kition_photo_engine::inspect::document(self.state()?))
    }

    /// The image as an agent reads it, in the headless kit and through the person's editor alike
    /// ([`agent::inspect`]): layers by their typed ids, every value in the form the commands write it.
    fn agent_inspect(&self) -> Result<Value, String> {
        Ok(agent::inspect(self.state()?))
    }

    fn commands(&self) -> Vec<KitCommand> {
        self.listed(agent::serves_agents())
    }

    /// The commands an agent is offered, in the headless kit and through the person's editor
    /// alike: the agent's set ([`agent::allowed`], an allow-list) in the agent's forms.
    fn agent_commands(&self) -> Vec<KitCommand> {
        let mut commands = self.listed(true);
        commands.retain(|command| agent::allowed(&command.id));
        commands
    }

    /// A premise read (`ai/premise` of the person's editor, the guard of the headless kit) is only
    /// ever asked for an agent's write: its layers are named by their tool ids wherever the image
    /// is served.
    fn under_step(&self, command: &str, params: &Value, _step: &kition_kit::PremiseStep) -> Result<Option<kition_kit::Under>, String> {
        Ok(self.under_call(command, params)?.map(agent::typed_under))
    }

    fn covered_step(
        &self,
        command: &str,
        params: &Value,
        objects: &[kition_kit::CoveredAsk],
        history: &dyn kition_kit::HistoricalBlobs,
        _step: &kition_kit::PremiseStep,
    ) -> Result<Option<kition_kit::CoveredAt>, String> {
        Ok(self.covered_with_history(command, params, objects, history)?.map(agent::typed_covered))
    }

    /// The commands that cannot run now, without building the full list and its schemas: what
    /// Kition asks after every change for menu and shortcut states.
    fn disabled_commands(&self) -> Vec<String> {
        command_specs().iter().filter(|spec| self.admitted(spec.id) && !self.session.is_enabled(spec.id)).map(|spec| spec.id.to_owned()).collect()
    }

    /// The image as a file in the format of `name`'s extension (PSD by default). A `.kphoto` holds
    /// the document's content as its KDM state holds it (one made for the save if the document
    /// has none yet): `content.json`, the state alone (kition-sdk data model 7.4), so reopening it
    /// keeps the same document identity and object ids, and an unchanged document saves the same
    /// bytes. It holds no asset bytes (the host keeps them) unless the document was opened from a
    /// package or has made no KDM state yet ([`PhotoDocument::save_package`]). Under its own name it
    /// is refused while the image lacks some of what the file holds
    /// ([`kition_photo_engine::DocState::keeps_file`]). Pixels that have not arrived do not keep it
    /// from being written; a file of another name is refused then ([`PhotoDocument::bytes_as`]).
    fn save(&self, name: Option<&str>) -> Result<Vec<u8>, String> {
        let target = name.unwrap_or(&self.name);
        if self.names_its_file(target) {
            self.state()?.keeps_file(target).map_err(|error| error.to_string())?;
            return self.written_as(target);
        }
        self.bytes_as(target)
    }

    /// The host (KHP A41) and `file.export` expose the same formats. MP4 requires a timeline.
    fn exports() -> Vec<&'static str> {
        vec!["png", "jpg", "tiff", "webp", "mp4"]
    }

    /// The flattened image or composited timeline, with `file.export`'s options (quality, size,
    /// background; [`export::options`]); the document is unchanged.
    fn export(&self, format: &str, options: &Value) -> Result<Vec<u8>, String> {
        if !Self::exports().contains(&format) {
            return Err(format!("Photo exports png, jpg, tiff, webp or mp4, not {format}"));
        }
        let state = self.state()?;
        state.has_all_pixels().map_err(|error| error.to_string())?;
        let doc = &state.doc;
        let mut params = if options.is_object() { options.clone() } else { json!({}) };
        params["format"] = json!(format);
        let options = export::options(&params, doc.size.width, doc.size.height)?;
        Ok(export::export(doc, &options)?.bytes)
    }

    /// A file as a new document (`KitTemplates 1.0` TI1): a `.kphoto` holds a copy of its KDM
    /// state under a new id, a PSD naming its document names the new one; any other file is
    /// unchanged. The container functions the headless executable's `file.fork` uses.
    fn fork_file(bytes: &[u8], _format: &str) -> Result<Vec<u8>, String> {
        use kition_kit::session::KitModel;
        use kition_photo_engine::kition_photo_bridge::{embedded_kdm_state, replace_kdm_state};
        kition_kit::session::fork_embedded(bytes, kition_photo_engine::kdm_model::PhotoModel::schema(), embedded_kdm_state, replace_kdm_state)
    }

    /// A template as a new document (TI5): Photo's formats keep no times, revision or
    /// properties and have no template format, so only the comments the file holds change: left
    /// out unless the caller keeps them (`kition_photo_bridge::without_comments`).
    fn instantiate_format(
        bytes: &[u8],
        format: &str,
        params: &kition_kit::template::InstantiateFormatParams,
    ) -> Result<kition_kit::template::InstantiatedFormat, kition_kit::template::TemplateError> {
        use kition_kit::template::{InstantiatedFormat, TemplateComments};
        if params.comments == TemplateComments::Keep {
            return Ok(InstantiatedFormat::unchanged(bytes, format));
        }
        let bytes = kition_photo_engine::kition_photo_bridge::without_comments(bytes).map_err(|error| error.to_string())?;
        Ok(InstantiatedFormat::unchanged(&bytes, format))
    }

    /// What is wrong with the image (KHP A21): see [`kition_photo_engine::check`].
    fn check(&self) -> Vec<kition_kit::diagnostics::Diagnostic> {
        if agent::serves_agents() {
            return self.agent_check();
        }
        self.state().map(kition_photo_engine::check::check_state).unwrap_or_default()
    }

    /// What is wrong with the image as an agent reads it, in the headless kit and through the
    /// person's editor alike: each fix a step an agent runs as it is, naming layers by their typed
    /// ids ([`agent::agent_fix`]).
    fn agent_check(&self) -> Vec<kition_kit::diagnostics::Diagnostic> {
        let found = self.state().map(kition_photo_engine::check::check_state).unwrap_or_default();
        found.into_iter().map(agent::agent_fix).collect()
    }

    /// `document.text` (KitText 1.0): the visible type layers' words, a part per layer, top
    /// first (see [`document_text`]). It changes nothing.
    fn text(&self, limit: usize) -> Result<kition_kit::text::DocumentText, String> {
        Ok(document_text::document_text(&self.state()?.doc, limit))
    }

    fn mark_saved(&mut self) {
        let target = self.name.clone();
        if let Some(state) = self.session.active_mut() {
            state.saved_to(target);
        }
    }
}

kition_kit::export_kit_document!(PhotoDocument as "PhotoDocument");
kition_kit::export_comment_members!(__kition_kit_export::WebDocument as "PhotoDocument");

/// The scripts a face added with [`add_font`] stands in for, when the kit's fonts lack them.
const FALLBACK_SCRIPTS: [&str; 4] = ["Hans", "Hant", "Jpan", "Kore"];

/// Adds a font file's faces for type the kit's fonts do not cover, in a native program (a page
/// reads the files of the kit's package, [`fonts`]): the faces join the text engine, and the first
/// becomes the fallback for Chinese, Japanese, and Korean, as a served font listed for those
/// scripts does (`kition_photo_text::served`). Returns the faces added.
pub fn add_font(bytes: &[u8]) -> usize {
    let mut text = kition_photo_text::shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let families = text.fonts.register_font_data(bytes.to_vec());
    given_faces().insert(face_key(bytes), families.clone());
    if let Some(family) = families.first() {
        kition_photo_text::served::add_fonts(&[kition_photo_text::served::ServedFont {
            family: family.clone(),
            file: String::new(),
            scripts: FALLBACK_SCRIPTS.iter().map(|script| (*script).to_owned()).collect(),
            integrity: None,
        }]);
        // Registration refreshed the font database before this family's script coverage was
        // known. Refresh again now, so the first Chinese layout uses it rather than tofu.
        text.fonts.refresh_generics();
    }
    families.len()
}

/// Adds a font file's faces for type to choose by name (the editor's served fonts, loaded when a
/// person picks a family or a document uses it), unlike [`add_font`]
/// without making it a script's fallback. Every open document of this engine can use them at
/// once. Returns the families added (none for bytes that are not a font).
pub fn add_face(bytes: &[u8]) -> Vec<String> {
    add_new_face(bytes).0
}

/// [`add_face`], and whether the engine lacked these bytes. A file the engine already has (fonts of
/// the kit's package are also served by family) is not registered again, and type drawn in it
/// needs no redraw: a redraw would change the image's revision under a save in progress.
pub fn add_new_face(bytes: &[u8]) -> (Vec<String>, bool) {
    let key = face_key(bytes);
    if let Some(families) = given_faces().get(&key) {
        return (families.clone(), false);
    }
    let mut text = kition_photo_text::shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let families = text.fonts.register_font_data(bytes.to_vec());
    drop(text);
    given_faces().insert(key, families.clone());
    kition_photo_text::package::came(&families, bytes);
    (families, true)
}

/// The font files given to the engine, by content ([`face_key`]), with the families each added.
type GivenFaces = std::collections::HashMap<(usize, u64), Vec<String>>;

fn given_faces() -> std::sync::MutexGuard<'static, GivenFaces> {
    static GIVEN: std::sync::OnceLock<std::sync::Mutex<GivenFaces>> = std::sync::OnceLock::new();
    GIVEN.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn face_key(bytes: &[u8]) -> (usize, u64) {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    (bytes.len(), hasher.finish())
}

impl PhotoDocument {
    /// Draws again the type layers of the open image that name one of `families` (fonts that
    /// arrived after they were drawn, `add_face`): no history step, and a clean image stays clean
    /// (the engine's `refresh_type_layers`). Answers how many layers it drew.
    pub fn refresh_type_in(&mut self, families: &[String]) -> usize {
        let Some(st) = self.session.active() else { return 0 };
        let doc_id = st.doc.id;
        let names = |t: &kition_photo_engine::doc::TextLayer| {
            families.contains(&t.font_family) || t.runs.iter().any(|run| families.contains(&run.style.font_family))
        };
        let layers: Vec<_> = st
            .doc
            .walk()
            .into_iter()
            .filter_map(|(_, _, layer)| match &layer.content {
                kition_photo_engine::doc::LayerContent::Text(t) if names(t) => Some((doc_id, layer.id)),
                _ => None,
            })
            .collect();
        if layers.is_empty() {
            return 0;
        }
        let busy = self.session.refresh_type_layers(&layers);
        layers.len().saturating_sub(busy.len())
    }
}

/// Photo's own additions to the exported class.
#[cfg(target_arch = "wasm32")]
pub mod web {
    use kition_kit::wasm_bindgen::prelude::*;
    use serde_json::json;

    use crate::__kition_kit_export::WebDocument;

    fn error(message: String) -> JsError {
        JsError::new(&message)
    }

    /// An origin in the KDM's commit form, the JSON array `[kind, principal, label]`.
    fn origin_of(origin: &str) -> Result<kition_photo_engine::Origin, JsError> {
        kition_photo_engine::Origin::decode(origin).ok_or_else(|| error(format!("origin is not [kind, principal, label]: {origin}")))
    }

    #[wasm_bindgen(js_class = "PhotoDocument", wasm_bindgen = kition_kit::wasm_bindgen)]
    impl WebDocument {
        #[wasm_bindgen(js_name = selectionOutline)]
        pub fn selection_outline(&self, x0: i32, y0: i32, x1: i32, y1: i32, step: u32) -> Result<Vec<i32>, JsError> {
            self.0.selection_outline(x0, y0, x1, y1, step).map_err(error)
        }

        /// Begins a live stroke of `command` with `params` (JSON, with the points so far): answers
        /// `{stroke, area, seed}` as JSON ([`crate::PhotoDocument::stroke_begin`]).
        #[wasm_bindgen(js_name = strokeBegin)]
        pub fn stroke_begin(&mut self, command: &str, params: &str) -> Result<String, JsError> {
            let params = kition_kit::parse_params(params).map_err(error)?;
            self.0.stroke_begin(command, params).map(|answer| answer.to_string()).map_err(error)
        }

        /// Appends `[x, y, pressure, …]` to stroke `stroke`; answers the changed `[x0, y0, x1, y1]`.
        #[wasm_bindgen(js_name = strokePush)]
        pub fn stroke_push(&mut self, stroke: u32, points: &[f64]) -> Result<Vec<i32>, JsError> {
            self.0.stroke_push(stroke, points).map(Vec::from).map_err(error)
        }

        /// Appends `[x, y, pressure, time]` quadruples (milliseconds since the press) to stroke `stroke`: an airbrush paints on while the pointer rests.
        #[wasm_bindgen(js_name = strokePushTimed)]
        pub fn stroke_push_timed(&mut self, stroke: u32, points: &[f64]) -> Result<Vec<i32>, JsError> {
            self.0.stroke_push_timed(stroke, points).map(Vec::from).map_err(error)
        }

        /// Ends stroke `stroke`: one history step, the command's answer as JSON.
        #[wasm_bindgen(js_name = strokeEnd)]
        pub fn stroke_end(&mut self, stroke: u32) -> Result<String, JsError> {
            self.0.stroke_end(stroke).map(|answer| answer.to_string()).map_err(error)
        }

        /// Drops stroke `stroke`; answers the `[x0, y0, x1, y1]` to draw again.
        #[wasm_bindgen(js_name = strokeCancel)]
        pub fn stroke_cancel(&mut self, stroke: u32) -> Vec<i32> {
            Vec::from(self.0.stroke_cancel(stroke))
        }

        /// Leaves layer `layer` out of the canvas's renders until the document changes; a negative
        /// `layer` puts it back.
        /// The engine's clipboard as PNG `{data, width, height}` (JSON), or `null` when it is empty
        /// ([`crate::PhotoDocument::clipboard_image`]).
        #[wasm_bindgen(js_name = clipboardImage)]
        pub fn clipboard_image(&self) -> Result<String, JsError> {
            self.0.clipboard_image().map(|answer| answer.to_string()).map_err(error)
        }

        /// The document's guides `{horizontal, vertical}` (JSON) ([`crate::PhotoDocument::guides`]).
        pub fn guides(&self) -> Result<String, JsError> {
            self.0.guides().map(|answer| answer.to_string()).map_err(error)
        }

        /// Adds a font file's faces for type to choose by name ([`crate::add_face`]), and draws again
        /// the open image's type layers that name them ([`crate::PhotoDocument::refresh_type_in`]):
        /// answers `{families, refreshed}` as JSON (no families for bytes that are not a font).
        #[wasm_bindgen(js_name = addFace)]
        pub fn add_face(&mut self, bytes: &[u8]) -> String {
            let (families, new) = crate::add_new_face(bytes);
            let refreshed = if new { self.0.refresh_type_in(&families) } else { 0 };
            if new {
                self.0.draw_waiting_type();
            }
            json!({ "families": families, "refreshed": refreshed }).to_string()
        }

        /// Shows a dragged move (`request` as JSON) at (`dx`, `dy`); answers the
        /// `[x0, y0, x1, y1]` to draw again ([`crate::PhotoDocument::drag_show`]).
        #[wasm_bindgen(js_name = dragShow)]
        pub fn drag_show(&mut self, request: &str, dx: i32, dy: i32) -> Result<Vec<i32>, JsError> {
            let request = kition_kit::parse_params(request).map_err(error)?;
            self.0.drag_show(&request, dx, dy).map(Vec::from).map_err(error)
        }

        /// Ends the dragged move's preview; answers the `[x0, y0, x1, y1]` to draw again.
        #[wasm_bindgen(js_name = dragEnd)]
        pub fn drag_end(&mut self) -> Vec<i32> {
            Vec::from(self.0.drag_end())
        }

        /// Shows what a dialog's commands would leave (`request` as JSON), the document staying
        /// as it is; answers how many image pixels one of the copy's stands for
        /// ([`crate::PhotoDocument::glimpse_show`]). The caller draws the canvas again.
        #[wasm_bindgen(js_name = glimpseShow)]
        pub fn glimpse_show(&mut self, request: &str) -> Result<u32, JsError> {
            let request = kition_kit::parse_params(request).map_err(error)?;
            self.0.glimpse_show(&request).map_err(error)
        }

        /// Shows the document again; `kept`: the command runs next, on the pixels it was shown with.
        #[wasm_bindgen(js_name = glimpseEnd)]
        pub fn glimpse_end(&mut self, kept: bool) {
            self.0.glimpse_end(kept);
        }

        /// Encodes a few of the tiles the next edit records, for an editor nobody is using just
        /// now; whether any are left ([`crate::PhotoDocument::encode_ahead`]).
        #[wasm_bindgen(js_name = encodeAhead)]
        pub fn encode_ahead(&mut self, tiles: u32, again: bool) -> bool {
            self.0.encode_ahead(tiles as usize, again)
        }

        #[wasm_bindgen(js_name = omitLayer)]
        pub fn omit_layer(&mut self, layer: i32) -> Result<(), JsError> {
            self.0.omit_layer(u32::try_from(layer).ok()).map_err(error)
        }

        /// The person's view of the image for the host's `view-state` store:
        /// `[json length u32 LE][json][bytes]` ([`crate::PhotoDocument::view_state`]); the editor
        /// puts it back with the `photo.restoreViewState` command.
        #[wasm_bindgen(js_name = viewState)]
        pub fn view_state(&self) -> Result<Vec<u8>, JsError> {
            self.0.view_state().map_err(error)
        }

        /// Layer `layer`'s thumbnail on the canvas: `[width u32 LE][height u32 LE]` then RGBA.
        #[wasm_bindgen(js_name = layerThumbnail)]
        pub fn layer_thumbnail(&self, layer: u32, max: u32) -> Result<Vec<u8>, JsError> {
            self.0.layer_thumbnail(layer, max).map_err(error)
        }

        /// Layer `layer`'s mask thumbnail, encoded like `layerThumbnail`.
        #[wasm_bindgen(js_name = maskThumbnail)]
        pub fn mask_thumbnail(&self, layer: u32, max: u32) -> Result<Vec<u8>, JsError> {
            self.0.mask_thumbnail(layer, max).map_err(error)
        }

        /// The Channels panel's thumbnails, all from one render: a count, then each encoded like `layerThumbnail`.
        #[wasm_bindgen(js_name = channelThumbnails)]
        pub fn channel_thumbnails(&self, max: u32) -> Result<Vec<u8>, JsError> {
            self.0.channel_thumbnails(max).map_err(error)
        }

        /// Pattern `key`'s picture, encoded like `layerThumbnail`.
        #[wasm_bindgen(js_name = patternThumbnail)]
        pub fn pattern_thumbnail(&self, key: &str, max: u32) -> Result<Vec<u8>, JsError> {
            self.0.pattern_thumbnail(key, max).map_err(error)
        }

        /// The selection in gray, encoded like `layerThumbnail`.
        #[wasm_bindgen(js_name = selectionThumbnail)]
        pub fn selection_thumbnail(&self, max: u32) -> Result<Vec<u8>, JsError> {
            self.0.selection_thumbnail(max).map_err(error)
        }

        /// The commands a targeted layer mask aims, and those of them that cannot run so aimed, as JSON.
        #[wasm_bindgen(js_name = maskTargetCommands)]
        pub fn mask_target_commands(&self) -> String {
            self.0.mask_target_commands().to_string()
        }

        /// Each layer's KDM object id by its local id, as JSON `{ "<layer>": "<objectId>" }`.
        #[wasm_bindgen(js_name = collaborationScene)]
        pub fn collaboration_scene(&mut self) -> Result<String, JsError> {
            self.0.collaboration_scene().map(|v| v.to_string()).map_err(error)
        }

        #[wasm_bindgen(js_name = layerObjectIds)]
        pub fn layer_object_ids(&self) -> String {
            self.0.layer_object_ids().to_string()
        }

        /// The composite's 256 histogram bins of `rgb`, `red`, `green`, `blue`, or `luminosity`.
        pub fn histogram(&self, channel: &str) -> Result<Vec<u32>, JsError> {
            self.0.histogram(channel).map_err(error)
        }

        /// The Navigator's image of the composite, reduced, encoded like `layerThumbnail`.
        #[wasm_bindgen(js_name = navigatorImage)]
        pub fn navigator_image(&self, max: u32) -> Result<Vec<u8>, JsError> {
            self.0.navigator_image(max).map_err(error)
        }

        // the collaboration members (engine contract 2). Shapes mirror
        // `kition-sdk`'s `session::web` (`export_kit_session!` does not apply here; see
        // `crate::collab`).

        pub fn version(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.version().map_err(error)
        }

        #[wasm_bindgen(js_name = exportChanges)]
        pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, JsError> {
            self.0.export_changes(since).map_err(error)
        }

        #[wasm_bindgen(js_name = importChanges)]
        pub fn import_changes(&mut self, bytes: &[u8]) -> Result<String, JsError> {
            self.0.import_changes(bytes).map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned())).map_err(error)
        }

        pub fn snapshot(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.snapshot().map_err(error)
        }

        pub fn undo(&mut self) -> Result<String, JsError> {
            self.0.undo().map(|(done, damage)| json!({ "done": done, "damage": damage }).to_string()).map_err(error)
        }

        pub fn redo(&mut self) -> Result<String, JsError> {
            self.0.redo().map(|(done, damage)| json!({ "done": done, "damage": damage }).to_string()).map_err(error)
        }

        #[wasm_bindgen(js_name = canUndo)]
        pub fn can_undo(&self) -> bool {
            self.0.can_undo()
        }

        #[wasm_bindgen(js_name = canRedo)]
        pub fn can_redo(&self) -> bool {
            self.0.can_redo()
        }

        /// `origin` is the KDM's commit form, the JSON array `[kind, principal, label]`.
        #[wasm_bindgen(js_name = executeAs)]
        pub fn execute_as(&mut self, command: &str, params: &str, origin: &str) -> Result<String, JsError> {
            let params = kition_kit::parse_params(params).map_err(error)?;
            let origin =
                kition_photo_engine::Origin::decode(origin).ok_or_else(|| error(format!("origin is not [kind, principal, label]: {origin}")))?;
            self.0.execute_as(command, params, &origin).map(|value| value.to_string()).map_err(error)
        }

        /// A draft's changes taken in as one undo step of the person, recorded with `origin`
        /// (`[kind, principal, label]`): `{"damage", "summary", "scope"}`. A refusal fails with
        /// the KDM's message.
        #[wasm_bindgen(js_name = mergeChanges)]
        pub fn merge_changes(&mut self, changes: &[u8], origin: &str) -> Result<String, JsError> {
            let origin = origin_of(origin)?;
            self.0.merge_changes(changes, &origin).map(|answer| answer.to_string()).map_err(error)
        }

        /// What merging a draft's changes would change now, as `StateDiff` JSON; changes nothing.
        #[wasm_bindgen(js_name = compareChanges)]
        pub fn compare_changes(&self, changes: &[u8]) -> Result<String, JsError> {
            self.0.compare_changes(changes).map(|answer| answer.to_string()).map_err(error)
        }

        /// `origin` is the KDM's commit form, `[kind, principal, label]`; answers the damage JSON
        /// (Kit UI protocol `kdmState/restore`).
        #[wasm_bindgen(js_name = restoreState)]
        pub fn restore_state(&mut self, snapshot: &[u8], origin: &str) -> Result<String, JsError> {
            let origin = origin_of(origin)?;
            self.0.restore_state(snapshot, &origin).map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned())).map_err(error)
        }

        /// What changed since the version `since` (a receipt): `{"changes": StateDiff}`, or
        /// `{"changes": null, "unavailable"}` when the KDM state's log does not hold it.
        #[wasm_bindgen(js_name = changesSince)]
        pub fn changes_since(&self, since: &[u8]) -> String {
            self.0.changes_since(since).to_string()
        }

        /// An agent's reply (JSON text) with its object ids named as the tool interface names them.
        #[wasm_bindgen(js_name = modelReply)]
        pub fn model_reply(&self, value: &str) -> Result<String, JsError> {
            self.0.model_reply(value).map_err(error)
        }

        /// `model/describe` (the object model) as JSON text.
        #[wasm_bindgen(js_name = modelDescribe)]
        pub fn model_describe(&mut self) -> Result<String, JsError> {
            self.0.model_describe().map(|answer| answer.to_string()).map_err(error)
        }

        /// `model/batch`: the request and the answer as JSON text.
        #[wasm_bindgen(js_name = modelBatch)]
        pub fn model_batch(&mut self, request: &str) -> Result<String, JsError> {
            self.0.model_batch(request).map(|answer| answer.to_string()).map_err(error)
        }

        /// The blobs a change needs: none (an empty bundle); the image's tiles are the host's assets.
        pub fn blobs(&mut self) -> Result<Vec<u8>, JsError> {
            self.0.blobs().map_err(error)
        }

        /// Takes asset bytes a host hands over beside changes (an agent's draft, a checkpoint),
        /// each checked against its hash; changes themselves carry none.
        #[wasm_bindgen(js_name = addBlobs)]
        pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), JsError> {
            self.0.add_blobs(bytes).map_err(error)
        }

        /// The blobs newly needed since `since`: none, an empty bundle.
        #[wasm_bindgen(js_name = blobsSince)]
        pub fn blobs_since(&mut self, since: &[u8]) -> Result<Vec<u8>, JsError> {
            self.0.blobs_since(since).map_err(error)
        }

        /// The image as a file named `name` in that name's format (a `.kphoto` beside an open PSD,
        /// a PSD beside an open `.kphoto`), for File's Save as Kition Image and Export as PSD; the
        /// document and its name are unchanged.
        #[wasm_bindgen(js_name = bytesAs)]
        pub fn bytes_as(&self, name: &str) -> Result<Vec<u8>, JsError> {
            self.0.bytes_as(name).map_err(error)
        }

        /// What a file named `name` leaves out of the image (JSON list of `{kind, name, text}`, as
        /// `notKept` in the image's state; `null` for nothing), told before the copy is written.
        #[wasm_bindgen(js_name = notKeptIn)]
        pub fn not_kept_in(&self, name: &str) -> Result<String, JsError> {
            self.0.not_kept_in(name).map(|lost| lost.to_string()).map_err(error)
        }

        /// The image as a `.kphoto` package: the file with the bytes of every asset its content
        /// names beside it, for a process no host keeps assets for (a test's input, a sample);
        /// nothing is marked saved ([`crate::PhotoDocument::save_package`]).
        #[wasm_bindgen(js_name = savePackage)]
        pub fn save_package(&self) -> Result<Vec<u8>, JsError> {
            self.0.save_package().map_err(error)
        }

        /// The assets the image names that this call has not listed before, as JSON asset
        /// references `[{"asset", "mime", "size"}]`: the editor keeps each in the host's store.
        #[wasm_bindgen(js_name = newAssets)]
        pub fn new_assets(&self) -> String {
            self.0.new_assets().to_string()
        }

        /// The assets the bytes of a `.kphoto` name without carrying them, as `newAssets` lists
        /// them, with the `size` of those the engine has.
        #[wasm_bindgen(js_name = assetsNamed)]
        pub fn assets_named(&self, file: &[u8]) -> Result<String, JsError> {
            self.0.assets_named(file).map(|named| named.to_string()).map_err(error)
        }

        /// Whether the document's file carries its own pixels (a PSD, a packaged `.kphoto`).
        #[wasm_bindgen(js_name = carriesPixels)]
        pub fn carries_pixels(&self) -> bool {
            self.0.carries_pixels()
        }

        /// Puts assets the editor could not keep (JSON list of references) back on `newAssets`.
        #[wasm_bindgen(js_name = assetsNotKept)]
        pub fn assets_not_kept(&self, references: &str) {
            let references: Vec<String> = serde_json::from_str(references).unwrap_or_default();
            self.0.assets_not_kept(&references);
        }

        /// The bytes of the asset `reference` names, when the engine has them (else empty).
        #[wasm_bindgen(js_name = assetBytes)]
        pub fn asset_bytes(&self, reference: &str) -> Vec<u8> {
            self.0.asset_bytes(reference)
        }

        /// The references of the assets the image shows without their bytes, as JSON: the
        /// editor reads them from the host's store.
        #[wasm_bindgen(js_name = wantedAssets)]
        pub fn wanted_assets(&self) -> String {
            serde_json::to_string(&self.0.wanted_assets()).unwrap_or_else(|_| "[]".into())
        }

        /// Gives the engine many assets' bytes at once (`(hex hash, u64 LE length, bytes) * N`),
        /// read from the host's store; not an edit. Answers the damage as JSON.
        #[wasm_bindgen(js_name = addAssets)]
        pub fn add_assets(&mut self, bundle: &[u8]) -> Result<String, JsError> {
            self.0.add_assets(bundle).map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned())).map_err(error)
        }

        /// Gives the engine one asset's bytes read from the host's store; not an edit. Answers the
        /// damage as JSON (`null` when nothing on screen changed).
        #[wasm_bindgen(js_name = addAsset)]
        pub fn add_asset(&mut self, reference: &str, bytes: &[u8]) -> Result<String, JsError> {
            self.0.add_asset(reference, bytes).map(|damage| serde_json::to_string(&damage).unwrap_or_else(|_| "null".to_owned())).map_err(error)
        }

        /// The document's KDM identity (`undefined` before it has made a KDM state).
        #[wasm_bindgen(getter, js_name = docId)]
        pub fn doc_id(&self) -> Option<String> {
            self.0.doc_id()
        }

        #[wasm_bindgen(js_name = kdmResets)]
        pub fn kdm_resets(&self) -> u32 {
            self.0.kdm_resets()
        }

        /// Opens a file with the KDM state a host stored for it (the Kit UI protocol's `kdm-state`
        /// capability); a KDM state that does not open is ignored and the file opens plainly.
        /// `fileUnchanged`: the file is as it was when the KDM state was stored, so the KDM state's
        /// comments (a commenter's among them) stay.
        #[wasm_bindgen(js_name = openWithKdmState)]
        pub fn open_with_kdm_state(
            name: &str,
            bytes: &[u8],
            snapshot: &[u8],
            blobs: &[u8],
            file_unchanged: Option<bool>,
        ) -> Result<WebDocument, JsError> {
            crate::PhotoDocument::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, file_unchanged == Some(true)).map(Self).map_err(error)
        }

        /// Whether the document has made its KDM state yet (it makes one on the first shared edit).
        #[wasm_bindgen(getter, js_name = hasKdmState)]
        pub fn has_kdm_state(&self) -> bool {
            self.0.has_kdm_state()
        }
    }
}

impl PhotoDocument {
    /// `context.covered` with the image's history: what a place named at `basis`, the layers by
    /// their stored numbers ([`KitDocument::covered_at`] types them for agents).
    fn covered_with_history(
        &self,
        command: &str,
        params: &Value,
        objects: &[kition_kit::CoveredAsk],
        history: &dyn kition_kit::HistoricalBlobs,
    ) -> Result<Option<kition_kit::CoveredAt>, String> {
        if command == "channel.rename" {
            let now = self.derived_values(&[json!(place::IMAGE)], &["channelContents".to_owned()])?;
            return Ok(now
                .first()
                .and_then(|v| v.values.get("channelContents"))
                .and_then(|now| resource_rests::channel_covered(params.get("channel").unwrap_or(&Value::Null), true, objects, now)));
        }
        if matches!(command, "layerComp.rename" | "path.rename" | "view.moveGuide") {
            let state = self.state()?;
            let Some(kdm) = state.kdm() else { return Ok(None) };
            let id = kition_kit::kdm::ObjectId::from_string(place::IMAGE.to_owned());
            let guides: serde_json::Map<String, Value> = kdm.kdm_state().map_entries(&id, "guides").map_err(|e| e.to_string())?.into_iter().collect();
            let mut contents = self
                .derived_values(&[json!(place::IMAGE)], &["compContents".to_owned(), "pathContents".to_owned()])?
                .into_iter()
                .next()
                .map(|values| values.values)
                .unwrap_or_default();
            contents.insert("guides".to_owned(), Value::Object(guides));
            return Ok(resource_rests::address_covered(command, params, objects, &Value::Object(contents)));
        }
        let answer = point::covered(self, command, params, objects, history)?;
        resource_rests::sources_covered(self, command, params, objects, answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_kit::testing::check_contract;

    fn fixture() -> Vec<u8> {
        let dir = std::env::temp_dir().join(format!("kition-photo-kit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("fixture.kphoto");
        let mut engine = kition_photo_automation::Headless::trusted_local();
        engine.command_run("file.new", json!({ "width": 64, "height": 40, "background": "white" })).unwrap();
        engine.command_run("layer.new.layer", json!({ "name": "Ink" })).unwrap();
        engine.save(None, Some(&path), Some("kphoto"), &kition_photo_io::ExportOptions::default()).unwrap();
        std::fs::read(path).unwrap()
    }

    fn stroke(doc: &mut PhotoDocument, points: Value, color: &str) -> Result<(), String> {
        doc.execute("paint.stroke", json!({ "points": points, "size": 6, "color": {"rgb": color} })).map(|_| ())
    }

    #[test]
    fn keeps_the_kit_sdk_contract() {
        check_contract::<PhotoDocument>(&fixture(), "fixture.kphoto", |doc| {
            stroke(doc, json!([[4, 4, 1], [30, 20, 1]]), "#ff0000")?;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn opens_renders_edits_and_saves() {
        let mut doc = PhotoDocument::open("fixture.kphoto", &fixture()).unwrap();
        assert_eq!((doc.width(), doc.height()), (64, 40));
        let full = doc.render(0.0, 0.0, 1.0, 64, 40).unwrap();
        assert_eq!(&full[..4], &[255, 255, 255, 255], "white background");
        stroke(&mut doc, json!([[4, 4, 1], [30, 20, 1]]), "#ff0000").unwrap();
        assert_eq!(doc.inspect().unwrap()["width"], 64);
    }

    #[test]
    fn renders_zoomed_in_and_out() {
        let doc = PhotoDocument::create("new.psd", 100, 50).unwrap();
        assert_eq!(doc.render(0.0, 0.0, 0.25, 25, 13).unwrap().len(), 25 * 13 * 4);
        let zoomed = doc.render(10.0, 10.0, 4.0, 40, 40).unwrap();
        assert_eq!(zoomed.len(), 40 * 40 * 4);
        assert_eq!(&zoomed[..4], &[255, 255, 255, 255]);
        assert!(doc.render(0.0, 0.0, f64::NAN, 10, 10).is_ok());
    }

    #[test]
    fn renders_an_exact_area() {
        let mut doc = PhotoDocument::create("new.psd", 100, 50).unwrap();
        doc.execute("paint.stroke", json!({ "points": [[0, 0, 1], [99, 49, 1]], "size": 4, "color": {"rgb": "#000000"} })).unwrap();
        let full = doc.render(0.0, 0.0, 1.0, 100, 50).unwrap();
        let exact = doc.render_area(20, 5, 24, 9, 4, 4).unwrap();
        for row in 0..4 {
            let from = ((5 + row) * 100 + 20) * 4;
            assert_eq!(&exact[row * 16..row * 16 + 16], &full[from..from + 16]);
        }
    }

    #[test]
    fn takes_a_fallback_font_for_chinese() {
        assert_eq!(add_font(b"not a font"), 0);
        let font =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../kition-resources/fonts/droid-sans-fallback/DroidSansFallbackFull.ttf");
        let Ok(bytes) = std::fs::read(font) else { return };
        assert!(add_font(&bytes) > 0);
        assert!(kition_photo_text::served::script_fallback_families().iter().any(|family| family == "Droid Sans Fallback"));
    }

    #[test]
    fn takes_a_face_to_choose_by_name_without_a_fallback() {
        assert!(add_face(b"not a font").is_empty());
        let font = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../kition-resources/fonts/lora/Lora-Variable.ttf");
        let Ok(bytes) = std::fs::read(font) else { return };
        assert_eq!(add_face(&bytes), ["Lora"]);
        assert!(!kition_photo_text::served::script_fallback_families().iter().any(|family| family == "Lora"));
        let mut doc = PhotoDocument::create("new.psd", 200, 80).unwrap();
        let families = doc.execute("text.fonts", json!({})).unwrap();
        assert!(families["families"].as_array().unwrap().iter().any(|family| family == "Lora"), "{families}");
        // A type layer that names it is drawn again with it, with no history step.
        doc.execute("text.add", json!({ "x": 10, "y": 50, "text": "Lora", "fontSize": 30, "fontFamily": "Lora" })).unwrap();
        let steps = doc.inspect().unwrap()["history"].as_array().unwrap().len();
        assert_eq!(doc.refresh_type_in(&["Lora".to_owned()]), 1);
        assert_eq!(doc.refresh_type_in(&["Tinos".to_owned()]), 0);
        assert_eq!(doc.inspect().unwrap()["history"].as_array().unwrap().len(), steps);
    }

    #[test]
    fn traces_the_selection() {
        let mut doc = PhotoDocument::create("new.psd", 100, 50).unwrap();
        assert!(doc.selection_outline(0, 0, 100, 50, 1).unwrap().is_empty());
        doc.execute("select.rect", json!({ "x": 10, "y": 5, "width": 20, "height": 10 })).unwrap();
        let segments = doc.selection_outline(0, 0, 100, 50, 1).unwrap();
        assert_eq!(segments.len(), 4 * 4, "{segments:?}");
        assert!(segments.chunks(4).any(|s| s == [10, 5, 30, 5]));
    }

    #[test]
    fn commands_carry_menus_and_shortcuts() {
        let doc = PhotoDocument::create("new.psd", 10, 10).unwrap();
        let commands = doc.commands();
        let layer = commands.iter().find(|c| c.id == "layer.new.layer").unwrap();
        assert_eq!(layer.menu.as_deref().and_then(<[String]>::first).map(String::as_str), Some("Layer"));
        assert!(layer.enabled);
        assert_eq!(commands.iter().find(|c| c.id == "edit.undo").and_then(|c| c.shortcut.as_deref()), Some("Cmd+Z"));
    }

    #[test]
    fn mutates_means_the_command_changes_the_document() {
        let doc = PhotoDocument::create("new.psd", 10, 10).unwrap();
        let commands = doc.commands();
        let mutates = |id: &str| commands.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("{id} is listed")).mutates;
        for id in [
            "layer.new.layer",
            "paint.stroke",
            "edit.undo",
            "edit.redo",
            "file.new",
            "view.newGuide",
            "select.saveSelection",
            "action.play",
            "timeline.nextFrame",
        ] {
            assert!(mutates(id), "{id} changes the document");
        }
        for id in [
            "edit.selectAll",
            "select.rect",
            "edit.deselectAll",
            "layer.selectAbove",
            "tool.swapColors",
            "channel.target",
            "edit.copy",
            "file.close",
            "file.print",
            "file.saveCopy",
            "session.inspect",
            "timeline.info",
        ] {
            assert!(!mutates(id), "{id} does not change the document");
        }
    }

    /// Every command flagged as not changing the document that runs on a sample document leaves
    /// its KDM state where it was.
    #[test]
    fn commands_that_do_not_mutate_leave_the_kdm_state() {
        let doc = PhotoDocument::create("new.psd", 10, 10).unwrap();
        let mut moved = Vec::new();
        for command in doc.commands().into_iter().filter(|command| !command.mutates && command.id != "test.panic") {
            let mut doc = PhotoDocument::create("new.psd", 40, 30).unwrap();
            doc.execute("layer.new.layer", json!({ "name": "A" })).unwrap();
            stroke(&mut doc, json!([[0, 0, 1], [39, 29, 1]]), "#000000").unwrap();
            doc.execute("select.rect", json!({ "x": 2, "y": 2, "width": 20, "height": 10 })).unwrap();
            let before = doc.version().unwrap();
            if doc.execute(&command.id, json!({})).is_err() {
                continue;
            }
            if doc.version().is_ok_and(|after| after != before) {
                moved.push(command.id);
            }
        }
        assert!(moved.is_empty(), "these moved the KDM state: {moved:?}");
    }
}

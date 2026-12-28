# Kition Photo Architecture

> **Last reviewed:** 2026-12-03 · **Last updated:** 2026-12-03 · **Target:** the parity list in `docs/parity/`

This document describes the kit as built (engine, `bindings/`, React editor in `web/`); sections 5, 6, 8 and 9 are design sketches.

This plan sets out:
- the Cargo workspace,
- the rules that keep the engine independent of the editor,
- the interface the editor and the headless program use,
- how the PSD, compositing, history and automation parts fit together.

---

## 1. Goals and principles

**Goals**
- A fully open-source layered image editor, roughly matching a professional raster editor's feature surface over time (`docs/parity/`). It ships as Kition's `kit.photo` kit: the engine, a React editor (`web/`) that a host shows in an iframe, and a headless program (`bindings/headless`) that agents drive.
- **The engine does not depend on the editor.** The editor reaches it only through `bindings/wasm`, and the headless program through `automation`.
- **The core compiles to `wasm32`**: that is how the editor runs it.
- PSD read and write lives in its **own crate that can be published separately.**

**Principles**

1. **Engine-first, headless-first.** Every feature is reachable without the editor: from tests and from the headless program. The editor is one client of the engine.
2. **Everything is a command.** Each user-visible action has a stable command id (such as `filter.blur.gaussianBlur`) with JSON parameters. The editor's menus, the headless program and its automation all dispatch the same commands.
3. **Data describes the UI; toolkits draw it.** Tools produce *overlay primitives* (lines, handles, marching-ants paths) as data. Filter and adjustment dialogs are generated from *parameter schemas*. A new toolkit implements one renderer for each, not about 150 bespoke dialogs.
4. **One algorithm, one implementation.** Every algorithm has one CPU implementation (Rust + rayon, deterministic). There is no GPU path, and we never keep hand-synced copies of an algorithm in several languages.
5. **Immutable snapshots, copy-on-write tiles.** Pixel data is stored in `Arc`-shared 256² tiles. Taking a document snapshot is O(layers), which makes undo, background jobs, autosave and UI reads cheap and lock-free.
6. **Determinism.** The same input gives the same output across thread counts, and between preview and export. Noise is hashed from document coordinates.
7. **Pure Rust by default.** C/C++ dependencies are allowed only behind Cargo features, in I/O-edge crates (for example an optional LibRaw).
8. **Nothing from other vendors' products.** Nothing is read, disassembled or copied from another vendor's product (Rust, WGSL, C++ or JS source included, even where it ships as readable source), and no GPL, AGPL or LGPL code is copied. Specs come from public format docs (Adobe PSD spec, ISO/ICC) and academic papers (PatchMatch, Poisson blending, ARAP).

### 1.1 Depth, colour and layer kinds are data

An image editor that bakes pixel depth, colour model or "a layer is a pixel buffer" into its core
as assumptions pays for it later: every feature that touches them then needs a rewrite of
everything built on top (high bit depth, non-destructive filters, CMYK, faithful PSD import).
Kition Photo treats these properties as data from the start.

**Rules we adopt from day one** (cheap now, and each would force a rewrite later):

| Property | Rule | Where |
|---|---|---|
| **Bit depth** | Every surface carries a runtime `PixelFormat { depth: U8\|U16\|F16\|F32, model, alpha }`. Algorithms are written generically over a `Sample` trait and monomorphized per depth, or run on f32 working buffers and convert at tile edges. No `u8` pixel type appears in any public engine API. CI runs the gating tests at 8, 16 and 32f. | `raster`, `color`, `algo` |
| **Colour model** | `ColorMode` (RGB, Gray, CMYK, Lab, Indexed, Bitmap, plus multichannel/spot) is in `doc` from the start. Channel count is dynamic (1–N plus alpha plus spot). Only RGB/Gray *rendering* ships first, but the storage, PSD round-trip and conversion paths never assume 3 or 4 channels. | `doc`, `raster`, `psd` |
| **Colour management** | Every document has an ICC profile. The compositor takes a working-space descriptor. The display transform is a separate final stage. Blending space (gamma vs linear) is a per-document option. | `color`, `compose` |
| **Non-destructive by construction** | `LayerContent` is an enum that includes Adjustment, Fill, Text, Shape and Smart from v1, with editable filters as a stack on any layer. The compositor evaluates a *graph*, not a list of flattened buffers. Destructive ops are just "apply and bake". | `doc`, `compose` |
| **File formats** | Formats plug in through `trait ImageDecoder/Encoder` plus a registry with capability flags (depths, modes, layers, alpha, metadata, ICC). Adding a format is one crate feature. It must never need a change in core types. Lossless PSD round-trip preserves unknown blocks. | `codecs`, `io`, `psd` |
| **Size** | Tiled, sparse storage behind a `TileStore` trait, with 64-bit coordinates for PSB-scale canvases (300k × 300k). Nothing assumes a document fits in one allocation or one GPU texture. | `raster` |
| **Editor** | The engine never depends on a UI toolkit (§3–§4); the editor can be replaced without touching the engine. | layering rule 2 |

The test is simple: **adding 64-bit float, a new colour model, or a new file format should touch a leaf crate, not the foundation.** We check this by adding a (hidden) CMYK and a 32f code path early, even before they are exposed in the UI.

In code this means: never introduce a `u8`-only pixel path in a public API, never assume sRGB
(colour conversions go through `kition-photo-cms`: `Transform`, `transform::cached`), and test at
several depths.

### 1.2 Never crash

People trust Kition Photo with their work, and a crash loses it. A malformed file, a bad command
parameter, a corrupt settings file, an odd keystroke or a full disk must produce an error the user
or agent can act on, never a panic. This outranks feature work: a feature does not ship by adding a
panic path, and a crash is fixed before anything is built on top of it.

- **Non-test code never panics.** No `unwrap()`, `expect()`, `panic!`, `unreachable!`, `todo!` or
  `unimplemented!`. Return the crate's error type and propagate with `?`; use `ok_or(..)?`,
  `let .. else { return Err(..) }`, `if let`, or `unwrap_or*` where a fallback is truly correct
  (never one that silently corrupts a document). Unfinished features return an "unsupported" error.
  The only exception is a provably infallible literal: `#[allow(clippy::expect_used)]` plus
  `.expect("why it can't fail")`.
- **No `unsafe`.** The workspace sets `unsafe_code = "forbid"` with no exceptions.
- **Input-derived numbers are hostile.** Use `get()` rather than `[i]`/`[a..b]` for indices from
  files, params, selections or arithmetic on them; slice strings only at char boundaries; use
  `checked_*`/`saturating_*` for lengths, offsets and counts; guard division by zero and NaN/inf
  casts; cap allocations sized by input.
- **Bound recursion** with depth limits or seen-sets (documents can be deep or cyclic).
- **Don't cascade.** Handle lock poisoning (`lock().unwrap_or_else(PoisonError::into_inner)`) and
  treat thread joins as `Result`s.
- **Commands never panic on input.** A command's `run` closure and anything it calls returns `Err`,
  never a panic, for any params or document state: validate params, check bounds before indexing or
  dividing, and reject absurd sizes before allocating. New commands come with a graceful-failure
  test (empty, out-of-range or wrong-type params give `Err`). The `panic_hunt` integration test
  fuzzes every command with adversarial params
  (`cargo test -p kition-photo-engine --test panic_hunt -- --ignored`; it is not part of the CI run,
  so run it when you add or change commands).
- **Last-resort guard.** Command dispatch (`crates/engine/engine/src/jobs.rs`) and the automation
  server (`crates/engine/automation/src/rpc.rs`) catch an escaped panic, report it as an error and
  keep the document. It is a safety net, not a licence to panic.
- **Prove it.** Every crash fix comes with a small synthetic regression test that panicked before
  the fix.
- **Enforced by clippy.** `.clippy.toml` allows `unwrap`/`expect`/`panic`/indexing in tests only.
  Clean crates carry `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic,
  clippy::unimplemented, clippy::todo, clippy::unreachable)]` in their crate root; new crates start
  with it.

### 1.3 Tests and performance

- **Tests are the gate.** Every change comes with tests. Format crates use round-trip,
  synthetic-generator, oracle and fuzz tests, and the PSD corpus results do not regress
  (`cargo xtask test-corpus` when psd, io, codecs, compose, text or format change;
  [development.md](development.md#test-corpora)).
- **Performance is a feature.** Heavy operations are benchmarked on a 24–36 MP image in release.
  Work runs per tile in parallel (rayon), skips empty tiles, and never scans a full surface per
  frame (cache per revision).

---

## 2. Workspace layout

```text
kition-photo/
├─ Cargo.toml                  # [workspace], shared deps, lints, profiles
├─ kit.json                    # the kit manifest
├─ crates/
│  ├─ support/                 ── foundation ──
│  │  ├─ geom/                 kition-photo-geom      points, rects, affine/perspective, tile coords, bezier
│  │  ├─ cms/                  kition-photo-cms       pure-Rust ICC colour management: profiles, transforms, intents, BPC, soft proof, 3D LUTs
│  │  ├─ color/                kition-photo-color     pixel formats, color spaces, blend-mode math (scalar reference); conversions via cms
│  │  └─ text/                 kition-photo-text      font DB, shaping + layout (parley/skrifa/harfrust), text-layer rasterization
│  ├─ render/
│  │  └─ raster/               kition-photo-raster    tiled COW surfaces, masks, mip pyramids, damage regions, pixel iterators
│  ├─ engine/                  ── document, algorithms, façade ──
│  │  ├─ doc/                  kition-photo-doc       document model: layer tree, masks, effects, channels, paths, guides, metadata (pure data + serde)
│  │  ├─ ops/                  kition-photo-ops       reversible operations on a doc + transactions + history/undo
│  │  ├─ algo/                 kition-photo-algo      adjustments, filters, selection, inpaint/heal, warp/transform, resampling
│  │  ├─ paint/                kition-photo-paint     brush engine: dabs, dynamics, stroke smoothing, brush presets
│  │  ├─ vector/               kition-photo-vector    shapes, paths, strokes → coverage
│  │  ├─ compose/              kition-photo-compose   the CPU compositor
│  │  ├─ plugins/              kition-photo-plugins   sandboxed WebAssembly filter plug-ins (wasmi host, limits, ABI v1, registry)
│  │  ├─ engine/               kition-photo-engine    Session: open docs, command registry + dispatch, jobs, preferences
│  │  └─ automation/           kition-photo-automation  automation session (documents, workspace file I/O, JSON lines) over the command registry
│  ├─ formats/                 ── I/O ──
│  │  ├─ psd/                  kition-photo-psd       PSD/PSB read + write; its OWN format-level model; depends on nothing in this workspace
│  │  ├─ codecs/               kition-photo-codecs    flat raster decode/encode at format-supported depths; AVIF encode only (feature `avif`), HEIF/HEIC decode only (feature `heif`); no JPEG XL
│  │  ├─ heif/                 kition-photo-heif      optional HEIF/HEIC decoder (heic-rs, pure Rust); used only by codecs behind its `heif` feature (standalone)
│  │  ├─ affinity/             kition-photo-affinity  native Affinity documents to layers, vectors, text and pixels, over kition-base's `kition-affinity` (standalone; read only)
│  │  ├─ raw/                  kition-photo-raw       raw camera file decode (DNG, CR2, TIFF/EP) + develop pipeline (standalone, like psd)
│  │  ├─ format/               kition-photo-format    the .kphoto file (kition-container), packages, the tile codec, the host's files
│  │  └─ io/                   kition-photo-io        import/export orchestration; doc ⇄ PSD mapping
│  └─ kdm/
│     └─ kdm-model/            kdm-model              bridges the document to a kit.photo KDM state
├─ bindings/
│  ├─ wasm/                    kition-photo-kit       the engine behind Kition's `KitDocument` contract, compiled to WebAssembly for the editor
│  └─ headless/                kition-photo           the headless kit executable that agents drive
├─ web/                        the kit's editor (React, on `@kition/base/editor`)
├─ assets/                     the font compiled in and the spelling dictionary
├─ cases/                      gating tests (see `docs/quality.md`)
└─ tools/
   ├─ xtask/                   build tasks: layers, wasm, ci, stats, corpus, test-corpus, version, eval
   └─ scripts/                 corpus fetch wrapper, layered-TIFF fixture writer
```

This is the layout as it is today. Fuzz targets live next to the format crates (`crates/formats/*/fuzz`).

**Crate granularity:** start with the crates above. Split `algo` into `-adjust`, `-filters`, `-select`, `-inpaint` and `-warp` once any module passes about 10k lines, or once compile times hurt. Its internal module boundaries should already follow those lines.

**Naming:** directories are short and packages are prefixed `kition-photo-`. `kition-photo-psd` gets a neutral, publishable name (such as `psd-rw`) if we release it to crates.io.

---

## 3. Dependency layering (enforced)

```text
 L7  bindings/* · xtask             (binaries and tooling: exempt from the rules)
 L6  automation
 L5  kdm-model · engine
 L4  io · plugins
 L3  compose · format
 L2  ops · algo · paint · text · vector
 L1  doc
 L0  geom · cms · color · raster           psd, codecs, heif, raw, affinity (standalone, no workspace deps)
```

**Rules** (checked by `cargo xtask layers` in CI, which parses `cargo metadata`):

1. A crate may depend only on crates in **lower** layers. No cycles and no sideways dependencies, except where listed.
2. **Nothing below L6 may depend on a UI toolkit or windowing crate** (`UI_CRATES` in `tools/xtask/src/layers.rs`). No crate in the workspace does today: the editor is the React app in `web/`.
3. **`kition-photo-psd` depends on no workspace crate.** The doc ⇄ PSD mapping lives in `io`. This keeps the PSD crate publishable and reusable by other projects. The same holds for every standalone crate, with one documented exception: `codecs` → `heif` (both standalone and publishable; `STANDALONE_EXCEPTIONS` in `tools/xtask/src/layers.rs`).
4. **wasm gate:** `cargo xtask wasm` runs `cargo check --target wasm32-unknown-unknown` on every crate of the wasm set.
5. **C dependencies** (optional LibRaw, pdfium) only behind features, only in `codecs`, `raw` or `io`, and never on by default for the web target.

---

## 4. The engine/editor seam (the most important interface)

Every frontend goes through one entry point. Keeping it small and data-oriented is what keeps the editor replaceable.

### 4.1 `Session`: commands in, JSON out

```rust
// kition-photo-engine
impl Session {
    /// Run a command by id with JSON params. Returns a JSON result.
    pub fn execute(&mut self, id: &str, params: Value) -> Result<Value>;
}
```

### 4.2 The command registry: the menu and automation catalogue

Each command is a `CommandSpec` (`crates/engine/engine/src/commands.rs`) with the following:
- `id` (`"filter.blur.gaussianBlur"`), `label`, `menu` (`["Filter","Blur"]`), and a default `shortcut`.
- `params`: a human- and agent-readable description of the parameters.
- `enabled`: whether the command can run in the session's current state, with the reason when it cannot.
- `run`: the implementation.
- `journal`: whether the command is recorded in the session journal (false for queries).

**Consumers:**
- The editor (`web/`) dispatches commands by id from its menus, options bar, tools and panels.
- `automation` serves the registry to agents through the headless kit.

### 4.3 The editor

- `web/` is a React app on `@kition/base/editor`. It loads the engine as the WebAssembly module `kition_photo_kit` (class `PhotoDocument`, built from `bindings/wasm`; see `web/src/engine.ts` and `kit.json`).
- Menus are in `web/src/menus/`, the options bar in `web/src/options/`, the canvas tools in `web/src/tools/canvas/`, and the panels in `web/src/panels/`.
- The editor holds only view state. All document edits go through the engine's commands, by id.

**Litmus test for the seam:** the headless program must be able to do *everything* the editor does.

---

## 5. Document model (`kition-photo-doc`)

```rust
pub struct Document {
    pub id: DocId, pub size: Size, pub resolution_dpi: f32,
    pub mode: ColorMode /* Rgb | Gray | Cmyk | Lab | Bitmap | Indexed */, pub depth: Depth /* U8 | U16 | F32 */,
    pub profile: IccProfileRef,
    pub root: LayerGroup,            // tree
    pub channels: Vec<AlphaChannel>, // saved selections/spot
    pub paths: Vec<NamedPath>, pub guides: Guides, pub slices: .., pub metadata: Metadata /* XMP, EXIF */,
    pub selection: Option<Mask>,     // current selection (a raster mask + optional vector outline)
}
```

The session's own parts of `Document` are in no KDM state, no file and no view state: `id` and
`name` (this view's handle and title), the selection and the quick mask (`crates/kdm/kdm-model/src/lib.rs`).
The KDM state holds the rest: an auto-named type layer stores an empty name, which every read
derives from its text (`kdm_model::type_layer_name`, H12), so two people typing in one layer both
see the merged text's name; a name a person gives is stored. Every binary is a `kition-asset:`
reference (see Live co-editing, Assets).

```rust
pub struct Layer { pub id: LayerId, pub name: String, pub visible: bool, pub locks: Locks,
                   pub blend: BlendMode, pub opacity: f32, pub fill_opacity: f32, pub clipped: bool,
                   pub mask: Option<RasterMask>, pub vector_mask: Option<VectorMask>,
                   pub effects: Effects, pub blend_if: BlendIf, pub content: LayerContent }

pub enum LayerContent {
    Raster(TiledSurface),
    Group(LayerGroup /* children, pass-through or isolated */),
    Adjustment(Adjustment /* Curves, Levels, HueSat, … as params */),
    Fill(Fill /* solid | gradient | pattern */),
    Text(TextLayer /* runs, paragraph styles, warp; cached raster */),
    Shape(ShapeLayer /* vector paths + fill/stroke */),
    Smart(ObjectLayer /* embedded or linked source + transform + editable filters */),
}
```

- **Pixels.** `raster::TiledSurface<F>` is a sparse map from `TileCoord` to `Arc<Tile<F>>`, with 256×256 tiles. Missing tiles are transparent, or take a fill value. Mutation calls `Arc::make_mut`, so it is copy-on-write.
- **Mip pyramids** are derived lazily per layer, for zoomed-out views.
- **Big documents.** The tile store is behind a `TileStore` trait: in-memory now, disk-spilling ("scratch disk") later, with LRU eviction under a global memory budget.
- **The engine supports RGB and Gray, at 8/16/32f.** CMYK and Lab are modelled in the types from day one (so PSD round-trips don't lose them) but are rendered by converting to RGB until later phases.

---

## 6. Operations and history (`kition-photo-ops`)

- **Every mutation is an `Op`**, such as `SetLayerProps`, `PaintTiles{layer, tiles_before, tiles_after}`, `AddLayer`, `MoveLayer` or `ApplyFilter`.
- **A command produces a `Transaction` of ops** with a label ("Gaussian Blur").
- **History stores transactions.** Because tiles are `Arc`-shared, "before" states cost only the tiles that actually changed. Undo means swapping `Arc`s, so no pixel copies are made.
- **Each state remembers its targeted layers** (the active layer and the layer selection, as they were when the state was created: when the document was opened, or right after the step that made it). Selecting layers is not a step and doesn't change any state's target, but undo and redo target the restored state's layers again.
- **Brush strokes** accumulate into one transaction per stroke. Tiles are published incrementally with damage regions, so the viewport updates live.
- **Snapshots for readers.** After each committed op the engine publishes a new `Arc<DocSnapshot>` through `arc-swap`. The UI, background jobs (filters, AI inference, export) and autosave read snapshots without locks.
- **Background jobs** compute from snapshot N and commit as a transaction. If the doc changed meanwhile, the job rebases, meaning it re-targets the same layer id if it still exists, or reports a conflict.
- **History features:** a history panel, a memory cap with oldest-first eviction, and named snapshots. The history brush comes later, reading tiles from a past state.

---

## 7. Rendering

### 7.1 Planner (`compose`)

`plan(&DocSnapshot, region) -> Vec<DrawOp>` flattens the layer tree into a linear instruction stream:
- `PushGroup{isolated, blend, opacity}` / `PopGroup`
- `BeginClipBase` / `Clipped`
- `DrawTiles{layer, blend, opacity, mask}`
- `Adjust{program}`
- `Effect{kind, params}`
- `Fill{...}`

The compositor consumes this plan. This is the only place that encodes PSD layer semantics: pass-through groups, clipping groups, fill vs opacity, blend-if and knockout.

### 7.2 Backend

- **CPU (`compose`).** The only compositor, done per tile with rayon. The editor (through `bindings/wasm`), the headless program, export and tests all use it. There is no GPU backend.

### 7.3 Color

- Blending happens in document space by default, as PSD files expect. A per-document "linear light blending" option is also available.
- **Display transform** (`crates/engine/engine/src/display_color.rs`): document profile → monitor profile (relative colorimetric + BPC), cached per (document profile, mode, monitor). When the document profile matches the monitor (sRGB on sRGB) there is no transform. CMYK documents are read through their embedded CMYK profile (`kition_photo_color::convert::with_cmyk_space`, entered by the compositors and composite exports).
- **Monitor profile:** the `edit.colorSettings` Monitor Profile is `auto`, a built-in RGB profile or an `.icc` path. `auto` uses a display's profile when the embedding program supplies one, and sRGB otherwise; neither `bindings/` nor `web/` supplies one. `ColorState::monitor_status_for` says what is applied per display: `auto`, `manual`, or `fallback` to sRGB with the reason (missing, unreadable, non-RGB or unusable as a destination); `edit.colorSettings` returns it (`monitorStatus`, `displays`).
- **HDR/EDR output** (an `rgba16float` surface with an extended-range colorspace) is a later-phase feature. The interfaces already carry `f32` pixels.

### 7.4 Oracle

**PSD files contain their own merged composite.** Running our compositor on a PSD's layers and diffing against its embedded composite gives a free, large conformance test suite. `crates/formats/io/tests/corpus.rs` runs this over the PSD corpora. The corpora are fetched at pinned commits into `corpus/` (never committed) by `cargo xtask corpus --all`; our own authored oracles (`corpus/authored`) are the maintainers' private corpus, not distributed (see `docs/development.md` › Test corpora).

---

## 8. `kition-photo-psd`: standalone PSD/PSB crate

**Scope:** faithful, format-level read and write of PSD (v1) and PSB (v2, 64-bit lengths). It has no dependency on our document model.

```text
psd/src/
  header.rs         color mode, depth, size
  color_mode_data.rs
  resources/        image resources (1005 resolution, 1036 thumbnail, 1039 ICC, 1060 XMP, 1058 EXIF, slices, guides, …)
  layers/           layer records, channel image data (raw | RLE/PackBits | ZIP | ZIP+prediction), masks, blending ranges
  tagged/           additional layer info blocks, one module per key:
                    luni lsct lyid lfx2/lrFX (effects) TySh (text) SoLd/PlLd/lnk2 (object layers) vmsk/vsms/vogk (vector)
                    adjustment keys (curv levl hue2 blnc selc mixr grdm phfl brit thrs post nvrt expA vibA clrL blwh)
                    SoCo GdFl PtFl (fills), Patt, Txt2, …
  descriptor.rs     ActionDescriptor / OSType parser+writer (used by many tagged blocks)
  engine_data.rs    text "EngineData" (PostScript-like) parser+writer
  image_data.rs     merged composite
  write.rs          serializer (+ RLE/ZIP encoders)
```

- **Lossless round-trip.** Unknown or unsupported tagged blocks are kept as raw bytes and re-emitted unchanged. That way files keep features we don't model yet, like 3D or video.
- **Lazy decode.** The parser indexes channel data and decodes it only on request. This makes opening a 2 GB PSB fast and memory-bounded.
- **The merged composite on write is supplied by the caller** as an image buffer. `io` renders it with `compose`, so `psd` never needs a compositor.
- **Mapping lives in `io::psd`.** It converts `psd::File` into `doc::Document` and back, with fidelity levels:
  1. Flattened image.
  2. Raster layers, masks, blend/opacity/fill, visibility, names.
  3. Groups (including pass-through), clipping, blend-if, adjustment and fill layers.
  4. Layer effects (lfx2).
  5. Text layers: shaped with `text`; the original descriptors are kept for round-trip.
  6. Object layers: embedded and linked, live both ways (`io::object_layer_map`). Import reads the
     placed-layer data (`SoLd`: file id, transform quad, warp), the editable filter stack
     (`filterFX`: modelled filters become their Kition Photo command and params; any other filter
     stays verbatim and is listed as not editable) and the filter mask (global `FEid`). Export
     writes `PlLd` + `SoLd`, embeds the source in `lnk2` (a `.kphoto` source becomes a PSB of the
     nested document, written by our own PSD writer) and a filter cache with the unfiltered
     pixels and the mask in `FEid`; unedited imported object layers stay byte-identical.
  7. Vector masks and shape layers.
- **Testing:**
  - Round-trip byte-stability for unmodified files.
  - Open → save → open equality.
  - Composite-oracle diffs (§7.4).
  - `cargo-fuzz` on the parser.
  - A corpus from MIT/BSD-licensed test sets (ag-psd, psd-tools), fetched by `xtask`, not committed.
  - Our own authored oracle PSDs (`corpus/authored`: editable filters, effect shapes, type, adjustments in every mode and depth): the maintainers' private corpus, not distributed, pinned the same way and copied from their clone; its tests are skipped without it.
- **Existing crates:** `psd` (read-only, limited) and the new `ag-psd` Rust port. We evaluate them in spike week 1, then either depend on one, fork it, or write our own. Given how central PSD is, writing our own behind a stable API is likely.

---

## 9. Native file format (`kition-photo-format`)

- **Format:** a `.kphoto` is kition-base's Kition document file (`KitModel` M25 to M27), read and
  written by `kition-container` for Photo's format (`kition_photo_format::PHOTO`): a ZIP of
  `mimetype` (stored, first: `application/vnd.kition.photo+zip`), `meta.json` (`format`
  `kition.photo`, `formatVersion`, `kit` `kit.photo`, and copies of `kdm`, `schemaVersion` and
  `docId`) and `content.json`, the image's KDM content (`KdmState::content_snapshot`, kition-base
  data model 7.4): the state alone, one object per line, no version, no deleted or overwritten
  content, no authors; the same state is the same bytes. The content holds the document's id and
  every object's id, so a byte copy of the file is the same document. Any other entry with a safe
  name is kept byte for byte and written back. The history (undo steps) stays in the session and
  the host's store, never in the file. There is no `manifest.json`, no folder form and no reader of
  an earlier layout: a file of the earlier form is not a Kition Photo file.
  - **Every saved document has a KDM state.** `kdm_model::kphoto` opens and saves the file where the
    KDM state is made: `DocState::save_kphoto` writes the session's KDM state; a document that has made
    none yet saves through a fresh one, under the identity its file carried (a PSD's `kDId`), as a
    package (below). `kition-photo-io`, a layer below, opens and saves a `.kphoto` only through the
    reader and writer its caller passes in (`kition_photo_io::Native`, `kdm_model::kphoto::NATIVE`):
    an import, a `.kphoto` export, and a PSD export whose object layer holds a nested `.kphoto`.
  - **No bytes in the file.** Every tile and every other byte the image names is an asset reference
    (§9.1); the host keeps the bytes (the session's `assets()`, the editor's asset store). A tile's
    asset is its encoded bytes (zstd of its little-endian samples, `encode_tile`), named by their
    SHA-256; any other asset (an ICC profile, EXIF, kept PSD data, an embedded object layer's
    contents) is its bytes, named by their SHA-256.
  - **Packages.** A package is the file with the bytes of every asset its content names beside it,
    as `assets/<sha256>` entries: the copy for a process no host keeps assets for. An embedded
    object layer's contents are a package, so they stand alone wherever the layer goes; the
    headless kit writes every `.kphoto` as one (`kphoto::package_every_file`); samples, fixtures
    and test inputs are packages; a document opened from a package saves as one again. A file
    opened again in the process that saved it finds its bytes there while a session still holds
    them (`kphoto::recall`), as it would in the host's store; what is missing the session asks the
    host for (`wanted_assets`).
  - No thumbnail or preview: the file is not a picture another program opens.
- **Content only.** The KDM state holds no person's view (the selection, the
  quick mask, collapsed groups, the timeline's playhead, the last applied layer comp)
  or the session's document handle and title: two people who open the same file and save it write
  the same bytes. The view goes to the host's `view-state` store in the shape every kit keeps,
  `{v: 1, camera: {x, y, zoom}, …}` with Photo's own fields beside the camera (collapsed groups,
  the playhead, the last applied comp and its Last Document State;
  `kition_photo_format::view_state`, the editor's `web/src/viewState.ts`), written a second after
  the view rests, when the page goes away and after each save. The selection and the quick mask
  are kept nowhere: an image opens with none.
- **Autosave** is the editor frame's (it saves after each edit through the host) and recovery is the host's history; the kit keeps no autosaver or recovery folder of its own.
- **PSD is the interchange format,** and `.kphoto` is the lossless native one. A new image is a PSD (`kit.json` `creates` lists `.psd` first; New Image… in the editor writes one too), and its first save carries the document's identity (the `kDId` block). The `.kphoto` is for an explicit choice (the second `creates` entry, File › Save as Kition Image…) and for Kition One. An image opened from a PSD or PSB is saved in that format, and the editor never asks to convert it; File › Save as Kition Image… writes a `.kphoto` beside it and the host opens it in the same tab (`host/open`, `placement: tab`), and with a `.kphoto` open File › Export as PSD… writes a PSD beside it and stays (`bytesAs`, `web/src/io/copyFormat.ts`). Save As writes the format of the document's name through the host's `file.saveAs`; for a PSD that was not read whole it writes the copy beside it under a copy's name instead, since the host asks for the place only once it has the bytes and offers that very file. What a copy leaves out is worked out for the format the copy is written in (`notKeptIn`) and told before it is written (`web/src/io/copies.ts`).
- **A PSD carries the document's identity** in Kition's private global block `kDId` (`{"docId": …}`, `crates/engine/engine/src/kdm_bridge.rs` `DOC_ID_BLOCK`), apart from `kRId`'s keys, which another program's rewrite invalidates: it is written on every PSD save and read on open, so the KDM state made for the file takes that `docId`; the block is never part of the image's content. It lasts as long as the program that last saved the file kept private blocks. A second copy of the same document opened beside it gets a new identity.

### 9.1 Stored values

What a document's content holds follows kition-base's `KitModel` M28 to M30, and it is the same
JSON that commands take and answer where they name the value, that `inspect` and `text.info`
report and the editor reads (one value, one JSON form). The engine's Rust types keep their own
serde shapes; `kition_photo_doc::stored` (`to_value`, `from_value`) writes and reads any of them in
the stored form, and `crates/kdm/kdm-model` writes every register through it. The `.psd` and other
codecs read and write the Rust values, so their output does not follow from this JSON.

- **Form.** Member names are lower camel case (`fillOpacity`, `fontSize`, `vectorMask`,
  `excludedChannels`, `globalLight`); words are lower camel case (`"passThrough"`, `"linearDodge"`,
  `"rgb"`, `"justify"`, `"allCaps"`). A value of several shapes names its shape by
  `kind`: an adjustment (`{"kind":"curves",…}`, `{"kind":"invert"}`), a fill (`{"kind":"solid",
  "rgb":"#FF8000"}`: every colour is the shared `kdm.Color`), an effect (`{"kind":"dropShadow",…}`), an effect's paint and
  contour, a text frame (`{"kind":"point"}`, `{"kind":"box","x":…}`), a live shape, an object
  layer's source (`{"kind":"embedded","fileName":…,"contents":<asset reference>}`,
  `{"kind":"linked","path":…}`), a video layer's source, an artboard's background, a variable
  (`{"name":…,"layer":…,"kind":"pixelReplacement","method":"asIs",…}`, the form
  `image.variables.define` takes) and a data set's value. A newtype variant's members sit beside
  `kind`, or in `value` when they are not an object. No `null` is written: an unset member is
  left out, an unset register is not in the content, and a reader takes a missing member as unset.
  The `docState` parts are `xmp`, `exif`, `text`, `psdResourcesKept`, `psdGlobalBlocksKept`,
  `globalLight`, `workPath`, `clippingPath`, `colorTable`, `duotone`, `measurement`,
  `textStyles`, `slices`, `variables` and `timeline` (the lease scopes `state:<image>:<part>` name
  them so). A type style's attribute set is keyed by the stored names of the character and
  paragraph style (`{"fontSize":40,"underline":true}`), as `text.characterStyle.*` and
  `text.paragraphStyle.*` take it.
- **Kept members.** What only lets a `.psd` be written back unchanged is a kept member: written
  only when there is something to keep, never read by an editor or an agent, its content the other
  format's own data. They are `psdKept` (a type, shape or object layer's raw descriptor, a layer
  style's `lfx2`, a saved path's path record, the type styles' style sheets, duotone colour-mode
  data, an adjustment this build cannot evaluate), `psdBlocksKept` (a layer's unknown blocks,
  `[{"key":<hex>,"data":<asset reference>}]`), `psdResourcesKept` (`[{"id","name","data"}]`) and
  `psdGlobalBlocksKept` (`[{"signature","key","data"}]`).
- **Assets.** Every byte the image names is an asset reference (`KitModel` M30,
  `{"asset":"kition-asset:<sha256>","mime","size"}`): each tile (`application/x-kition-photo-tile+zstd`),
  the ICC profile, EXIF, an embedded object layer's contents and every kept member's bytes
  (`application/octet-stream`). No byte array is stored in a value.

Units:

| Value | Unit |
| --- | --- |
| A position or a size on the image (the canvas, a layer's tiles and bounds, a guide, a path's knots, a transform's translation, a text box, an artboard, a slice, an effect's distance, size and choke, a mask's feather) | pixels of the image, this kit's domain unit (M29) |
| The resolution (`Image.dpi`) | pixels per inch |
| A text size, leading, baseline shift, indent and paragraph spacing (`fontSize`, `leading`, `baselineShift`, `startIndent`, …) | points |
| Tracking and manual kerning (`tracking`, `manualKerning`) | 1/1000 em, the type convention every font metric uses |
| An angle (an effect's light, the global light, a gradient, a pattern's or a clone source's rotation, a filter's direction, a brush tip) | degrees from 3 o'clock, x+ toward y+ positive (clockwise on screen) in storage, commands and readouts; `.psd` and `.abr` store counter-clockwise degrees and their codecs convert; the editor's dials show the customary counter-clockwise sign (`web/src/angles.ts`). An altitude is in degrees above the image |
| An opacity, a fill opacity, a mask's or a vector mask's density, a spot channel's solidity, an effect's spread, choke, noise, jitter and range, a gradient's stop positions and scale, a type run's horizontal and vertical scale, auto leading (a multiple of the size) | a fraction, 1 being 100 % |
| A colour's components and alpha | fractions of the colour model's range |
| The colour adjustments' amounts (Hue/Saturation's saturation and lightness, Vibrance, Black & White's weights, Selective Color's inks), a warp's bend and distortions | a fraction, 1 being 100 % (signed ones -1 to 1); the dialogs show percent and the `.psd` codec converts |
| Brightness, contrast, colour balance, exposure, gamma | the adjustment's own scales (percent, stops, a factor), as commands, dialogs and the `.psd` give them |
| A Blend If slider, an indexed colour table entry | 0 to 255, the 8-bit levels the sliders and the table are defined in |
| A video layer's and the timeline's rate and length | frames per second, frames |

---

## 10. Algorithms (`algo`, `paint`, `text`, `vector`)

| Area | Contents (first pass) |
|---|---|
| Adjustments | levels, curves, brightness/contrast, exposure, vibrance, hue/sat, color balance, B&W, photo filter, channel mixer, gradient map, selective color, invert/posterize/threshold, 3D LUT |
| Filters | gaussian/box/motion/radial/surface/lens blur, unsharp/smart sharpen, high pass, noise add/reduce/median/dust, distort family (twirl, wave, polar, spherize, displace), stylize, render (clouds, lens flare), pixelate, color to alpha |
| Selection | marquee/lasso geometry → mask, magic wand (flood fill tolerance), color range, quick select (graph cut / superpixels), feather, grow/shrink, edge refine |
| Inpaint/heal | spot heal, healing brush (Poisson), smart fill (PatchMatch + multiscale EM) |
| Warp | free transform (affine/perspective/warp mesh), liquify, pin warp (ARAP), lens correction, resampling (Lanczos/bicubic) |
| Paint (`paint`) | dab generation (hardness, roundness, angle, spacing, scatter), dynamics from pressure/tilt/velocity, smoothing (pulled string / lazy mouse), wet edges, airbrush, eraser, clone/heal sources, blend modes per stroke, `.abr` import |
| Text (`text`) | font database (Inter Regular compiled in, the kit's other fonts, files the host brings: `package.rs`; the installed ones it lends: `lent.rs`), parley layout, per-run styles, paragraph options, warp; renders to a raster cache |
| Vector (`vector`) | shapes, bezier paths, pen tool geometry, strokes (dash, align, caps), boolean ops → coverage via vello_cpu |

**Rules for every algorithm:**
- **Signature:** a pure function `fn(input: &SurfaceView, params: &P, region: Rect, cancel: &CancelToken) -> Surface`.
- **Params:** `P: Pod + JsonSchema + Serialize + Deserialize`.
- **Registration:** registered with the command registry by the engine, not by the algo crate itself, so `algo` stays UI- and engine-agnostic.
- **Tiles:** tile-aware, requesting an input halo of `radius` pixels.
- **Testing:** unit tests in the crate, plus benchmark examples (`crates/engine/algo/examples/`).

---

## 11. Engine runtime model

- **In the editor** the engine is the WebAssembly module built from `bindings/wasm`; the editor calls it through `@kition/base/editor`.
- **In the headless program** (`bindings/headless`) the engine runs in-process behind the `automation` session.
- `Session::execute` runs a command synchronously, including job-capable commands; `Session::start` runs those in the background (`crates/engine/engine/src/jobs.rs`).
- **Cancellation:** `Session::cancel_job` sets a job's flag; the algorithms check it per tile, row band or iteration, and the result is discarded.

---

## 12. Automation and extensibility

- **`automation`:** the automation session (`Headless`) over an in-process engine `Session`.
  The headless kit (`bindings/headless`) serves it to agents (Kition reaches it through its kits
  MCP). Requests use dotted names
  (`doc.open`, `doc.save`, `doc.inspect`, `doc.render`, `engine.execute`, `batch`, …).
  - `AuthorizedWorkspace`, which holds independent read and write directory capabilities. Remote
    paths are validated relative names; engine commands that still require ambient filesystem
    access fail closed at the automation boundary.
- **Actions:** recorded as `Action` steps (`[[id, params], …]`, `crates/engine/engine/src/actions_cmds.rs`), replayable in batch (File → Automate → Batch).
- **Scripting (later):** embed a scripting language over the same registry. Options are Rhai, or Lua via mlua (C). JS via QuickJS is possible if we want a familiar scripting language.
- **Plugins:** sandboxed WebAssembly filter plug-ins (`kition-photo-plugins`, L4) run by `wasmi`, a pure-Rust interpreter, with fuel, memory, stack and wall-time limits and no host imports. They are driven by the `plugin.*` commands and listed under Filter › Plug-ins; the ABI is in [`plugins.md`](features/plugins.md). Native `.8BF`/CEP/UXP plug-in hosting is out of scope (it needs unsafe FFI and can't run on the web). Panel plug-ins are later.

---

## 13. Testing and quality

| Layer | What |
|---|---|
| Unit | per crate; algorithms against small hand-computed fixtures |
| Gating tests | `cases/` (see [quality.md](quality.md)) |
| PSD | round-trip, composite oracle, fuzzing |
| Engine | command-level tests: open fixture → dispatch commands → assert snapshot/render; action replays |
| Editor | Playwright scenarios in `web/tests/` (see [testing/scenarios.md](testing/scenarios.md)) |
| Perf | criterion benches (`crates/engine/compose/benches/`) and benchmark examples (`crates/engine/algo/examples/`) |
| Portability | `cargo xtask wasm` checks the wasm32 build; the CI workflow (`.github/workflows/ci.yml`) runs every test on Linux |

**Performance targets for v1:**
- Stroke-to-pixel within one frame at 120 Hz.
- Pan and zoom at display refresh on a 100 MP / 30-layer document.
- Open a 100 MP JPEG in under 1.5 s.
- 20k×20k 16-bit documents on a 16 GB machine.

---

## 14. Cargo workspace

The workspace manifest is `Cargo.toml`:
- members are `crates/*/*`, `bindings/*` and `xtask`;
- the license is Apache-2.0, the edition 2024 and the minimum Rust version 1.95;
- `unsafe_code = "forbid"`;
- dependencies build at `opt-level = 2` in the dev profile (image code is unusable at `opt-level` 0);
- the release profile uses thin LTO, and the `wasm-release` profile optimizes for size except in the pixel-processing crates.

---

## 15. Roadmap

Open work is listed in [roadmap.md](roadmap.md), from the feature catalogue (`features.yaml`).

---

## 16. Open decisions

1. **Editor.** Decided: the React editor in `web/`, on `@kition/base/editor`.
2. **License.** Decided: Apache-2.0.
3. **Project name.** Decided: `kition-photo`.
4. **PSD crate.** Decided: our own, `kition-photo-psd` (section 8).
5. **Default working depth and blending.** 8-bit + gamma-space blending is what PSD files expect. 16-bit/float + linear is the modern default. The proposal is to blend in gamma space by default and make the other a per-document option.
6. **Scope of native plug-in compatibility.** Decided: no native `.8BF` hosting; a sandboxed WebAssembly plug-in API instead (see [`plugins.md`](features/plugins.md)).

### Live co-editing

The editor negotiates `live-editing` when the host offers it and the engine opens. The SDK document macro routes start, export, receive, acknowledgement and touched-object inspection through the active Photo KDM state. The host starts each editor from the same file, stored snapshot, blobs and ordered sequence. It persists each nonempty submission, acknowledges the exact accepted bytes and delivers the changes and blobs to the other editors in order. Photo sends zero grid axis moves.

| Operation | Scope and duration |
| --- | --- |
| Brush, filter, move, frame or layer appearance | `layer:<Layer ID>` during the gesture or command. A linked move includes the linked layers. |
| Mask, alpha channel or video pixels | `surface:<Surface ID>` for the target mask, channel surface or current video frame. Composite colour channels address their layer. |
| Text | Character edits take no lease: the type tool's typing, `text.edit` with only `text` or `replace` (and `range`, `layer`, `coalesce`), `text.insertText`, `text.pasteLoremIpsum` into an existing layer and the spelling check's `change`/`changeAll`. They address `TextBody.content` and merge by Unicode scalar offset. The layer's box, move, transform, kerning, styles, name and deletion take its layer lease, which does not stop others typing. |
| Layer tree or frame sequence | `order:<parent ID>:layers` or `order:<Layer ID>:frames` protects the affected container's membership and order, not its layers' contents: a new layer or a copy takes only that order, so others keep painting the container's other layers. Moving a layer takes the layer and the orders it leaves and enters; deleting one takes it with all it holds and its container's order; grouping and ungrouping take the layers moved. Merging and flattening rewrite their container and take all of it. |
| Document state | `state:<Image ID>:<part>` for one part of `Image.docState` (a map, one register per part): `global_light`, `work_path`, `clipping_path`, `measurement` (counts), `text_styles`, `slices`; `state:<Image ID>:guides` for the guides. Two people changing two parts both keep their change. |
| Independent list objects | `object:<ID>` identifies an existing comp, path, pattern or channel. Channel structure uses the image's channel order. A newly allocated standalone object needs no existing object lease. |
| Comment threads | `thread:<ID>` for a thread's reply, edit, resolve, move or delete, taken with the comment permission (a person who may only comment has it), also for a comment in it (`comment:<ID>`); a new thread takes none. A thread never holds anything of the image. The commands are kition-base's shared ones (`kition_kit::comments`), for an agent as for a person: the image says where a thread may be (`PhotoAnchors`). Who may change what is KitCommon CM-C12's one rule, by the comment role the editor sets (`setCommentRole`, `Session::comment_role`): a comment's author changes its text, one who may edit deletes and moves any comment or thread, a commenter only their own, one who may only view nothing. A comment keeps the people it mentions (`mentions`, CM-C13; a PSD note holds only its text, and the comments part gives the ids back, `reconcileComments`). |
| Crop, canvas dimensions and colour mode | `*` for the image-wide operation. |
| Pixel selection, quick mask and viewport | Personal. The selection and quick mask are kept nowhere; the camera is in the host's view state. The selected layer IDs and type selection travel as presence. |

The editor (`web/src/leaseScopes.ts`, `web/src/leaseDispatch.ts`) obtains the applicable grants before running a command and releases the grants on completion or refusal. Compound grants use sorted scope strings. Operations on a group also request its members, allowing an equality-based host to arbitrate a race between a group operation and a descendant edit. Every writing command names its scopes or is one that needs none (typed characters, the quick mask, a new comment thread, comp, path or pattern, the application's presets); a writing command for which no scope can be named (no layer to act on) is refused, never run unleased (`tests/scenarios/engine.test.mjs` SC-L4 checks every command the engine lists). A drag takes its grants at the press and a dialog at its first preview; the release and Apply first reconfirm every grant (`reconfirm`), and a command reusing a grant a drag or dialog holds reconfirms it too: when one was lost (it expired while the connection was down and someone else took it), the drag is cancelled or the preview taken away and nothing is written. Every refusal is told: the holder in their colour, that the other editors cannot be reached (`unavailable`), or that the change names nothing to act on.

**Assets (H3, H4).** Every binary the image names is an asset the host keeps, named `kition-asset:<sha256>` in the KDM state (`crates/kdm/kdm-model/src/asset.rs`): each 256×256 tile of a layer, mask, channel, video frame or pattern (its bytes are the tile codec, `application/x-kition-photo-tile+zstd`), the ICC profile, EXIF, the PSD parts kept verbatim (resources, global blocks, a layer's unknown blocks, the raw descriptors of type, shape, smart object and style) and an embedded smart object's source. A reference is kition-kdm's asset reference (`KitModel` M30), `{asset: "kition-asset:<sha256>", mime, size}`, the one form every kit stores; the SDK reads such a value as one blob, so a change shows it changed whole and an agent's premise guard reads an earlier tile through the history's blob reads. A change, a live batch and a snapshot carry references only: `blobs`, `blobsSince` and `addBlobs` answer and take empty bundles, so a filter over a whole 24-megapixel layer sends a batch of a few hundred references, not the tiles. The editor (`web/src/assets.ts`) keeps every asset the engine lists as new (`newAssets`, asset references, then `asset.put`, eight at a time; one the host could not keep goes back on the list, `assetsNotKept`) and hands the engine the bytes of those it shows and lacks (`wantedAssets`, `asset.get`, then `addAssets` with up to 128 at once, so a layer's tiles are read again once; not an edit), asking again a moment later for a tile whose author's put has not landed yet. Before a `.kphoto` is written the host keeps the assets those very bytes name (`assetsNamed`), whatever is edited meanwhile; a file that carries its own pixels (`carriesPixels`: a PSD, a package) needs no store, waits up to 20 seconds for pixels on their way, and is then written without them. Until its bytes arrive a tile reads as the default pixel and painting over it is refused ("the image's pixels are still loading"), so nothing replaces pixels nobody here could see; any other asset reads as a placeholder that is written back as its own reference. A file brings its own bytes: a PSD opened on its stored KDM state decodes them from the file.

The SDK overlay uses Photo's image, layer and owned-object geometry and the type engine's caret segments and line layout. Its coordinates follow canvas pan and zoom. History author outlines use the same locator. The document renderer, layer thumbnails, exports and print pipeline take their pixels from the engine. A remote deletion closes the affected type editor, announces the deletion and drops the stale layer selection.

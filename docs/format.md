# The photo file format

What a Kition Photo file holds. The sections outside the generated part are written by hand; see
kition-base's `docs/platform/kit-format-page.md` for what each holds, and
`docs/platform/data-architecture.md` for the layers they build on.

## The file and its entries

Kition Photo edits two kinds of file (`kit.json` `formats`):

- **`.psd` and `.psb`**, the layered image formats, media type `image/vnd.adobe.photoshop`. A new
  image is a `.psd` (`kit.json` `creates` lists it first), and an image opened from a `.psd` or
  `.psb` is saved in that format. Its first save carries the document's identity in a private
  global block, `kDId` (`{"docId": …}`), so the file opens as the same document every time; the
  block is never part of the image's content. What a `.psd` keeps is under "Round trip".
- **`.kphoto`**, Kition's own image file, media type `application/vnd.kition.photo+zip`, made by
  an explicit choice (the second `creates` entry, File › Save as Kition Image…). It is the Kition
  document file of `KitModel` M25 to M27, read and written by kition-base's `kition-container`
  (`crates/formats/format` holds this format's parameters). A ZIP whose entries are, in this
  order:

  | Entry | Compression | Content |
  | --- | --- | --- |
  | `mimetype` | stored, first, no extra field | `application/vnd.kition.photo+zip` |
  | `meta.json` | DEFLATE | `format` (`kition.photo`), `formatVersion` (1), `kit` (`kit.photo`), `kdm` (1), `schemaVersion` (the document's minimum schema version), `docId` |
  | `content.json` | DEFLATE, level 6 | the image's content in the KDM content encoding: the objects below, their state and nothing else |

  Every entry carries the ZIP's fixed date, so the same content is the same bytes. The file holds
  no history, no person's view (the selection, the quick mask, collapsed groups, the timeline's
  playhead, the last applied layer comp: the host's `view-state` store keeps the view), no preview
  and no pixel or other bytes: every tile, the ICC profile, the EXIF block, an embedded object
  layer's contents and every kept member's bytes are asset references
  (`{"asset": "kition-asset:<sha256>", "mime": …, "size": …}`, `KitModel` M30), and the host keeps
  the bytes. A tile's asset is the tile codec's bytes (`application/x-kition-photo-tile+zstd`: the
  zstd of the tile's little-endian samples, 256 × 256 pixels); any other asset is its bytes as they
  are (`application/octet-stream`). A **package**, a copy that carries its own assets, adds an entry
  `assets/<sha256>` for each asset the content names, holding its bytes: the headless kit writes
  every `.kphoto` as one, an object layer's embedded `.kphoto` is one, and the samples and test
  inputs are; a document opened from a package saves as one again. Any other entry with a safe name
  is kept byte for byte and written back after these.

  A reader refuses a file, opening nothing, with one of three codes: `not-a-photo` (no stored
  `mimetype` first entry naming the image's media type, or a `meta.json` that names another
  format), `too-new` (a newer `formatVersion`, or a minimum schema version newer than the kit's)
  and `damaged` (a missing entry, an unsafe or repeated entry name, encryption, ZIP64, a size or
  count over the limits, a `meta.json` naming another kit or another document than the content, a
  `content.json` that holds a `version`, which is a host's snapshot, or an entry of an earlier layout: `tiles/`, `blobs/`, `manifest.json`).

## The kit's own value types

The values that are not shared types, each described under "Definitions" and the object types
below. Every member is lower camel case and every word value lower camel case (`KitModel` M28); a
member that is not set is left out, and a value of several shapes names its shape by `kind`.

A **layer** is an object of its own: its name, visibility, blend mode, opacities, clipping and
`kind` (`raster`, `group`, `adjustment`, `fill`, `text`, `shape`, `smart`) are fields, its
pixels the `tiles` map, its mask a `Surface`, its layer style one `Style` per effect and its type
a `TextBody`. What its kind holds besides is `data`: an adjustment's or a fill's settings, named
by `kind`, or a type, shape or object layer's content:

```json
{ "kind": "curves", "master": [{ "input": 0, "output": 0 }, { "input": 1, "output": 1 }],
  "perChannel": { "red": [], "green": [], "blue": [] }, "space": "rgb", "black": [] }
{ "kind": "solid", "rgb": "#1A334D", "alpha": 0.9 }
{ "source": { "kind": "embedded", "fileName": "inner.png", "contents": { "asset": "kition-asset:…", "mime": "application/octet-stream", "size": 2000 } },
  "transform": { "a": 0.5, "b": 0, "c": 0, "d": 0.5, "e": 0, "f": 0 }, "editableFilters": [], "filtersEnabled": true }
```

A **colour** is the shared `kdm.Color`: `{"rgb": "#RRGGBB"}` on the 8-bit grid, `{"rgbFloat": [r, g, b]}`
otherwise, `{"gray": level}`, `{"cmyk": [c, m, y, k]}` or `{"lab": [l, a, b]}`, with `alpha` (0 to 1)
only when it is below 1:

```json
{ "rgb": "#FF331A" }
```

A **layer effect** (`Style.effect`), named by `kind`; a shadow's and a glow's members sit beside
`kind`, an effect's paint and contour name their shapes the same way:

```json
{ "kind": "dropShadow", "common": { "hidden": false, "blend": "multiply", "opacity": 0.75 },
  "color": { "rgb": "#000000" }, "angle": -120, "useGlobalLight": true,
  "distance": 5, "spread": 0, "size": 5, "contour": { "kind": "linear" }, "antiAlias": false,
  "noise": 0, "knocksOut": true }
```

A **gradient's stops** are objects naming their two values, never pairs:
`{ "position": 0.5, "color": … }`, `{ "position": 0.5, "opacity": 1 }`. So is each **Blend If** entry,
the layer's own range and the underlying layers':
`{ "thisLayer": { "black": [0, 10], "white": [245, 255] }, "underlying": { "black": [0, 0], "white": [255, 255] } }`.

**Type.** A type layer's `data` holds its frame, first-run summary and anti-aliasing; its
characters are its `TextBody`'s `content`, each character marked with the run it is in: `char`,
the run's whole character style, `paragraph`, its paragraph's style, and `run` and
`paragraphRun`, the runs' places, so two neighbouring runs of one style stay two:

```json
[{ "insert": "Hi", "attributes": { "run": 0, "paragraphRun": 0,
   "char": { "fontFamily": "Inter", "fontStyle": "", "weight": 400, "italic": false, "fontSize": 24, … },
   "paragraph": { "align": "left", "autoLeading": 1.2, … } } }]
```

A **type style** (`docState.textStyles`) sets some members over its basis, by their stored names;
a member it makes automatic over a value its basis sets (the leading, the PostScript name, the
language) is `{ "kind": "auto" }`: `{ "sizePt": 40, "leadingPt": { "kind": "auto" } }`.

**The image's other parts** are the entries of `Image.docState`, one register each, so two people
changing two parts both keep their change: the metadata, the global light, the work and clipping
paths, an indexed image's colour table, a duotone image's inks, the measurement marks, the type
styles, the slices, the variables and data sets and the timeline. **Guides** are the entries of
`Image.guides`, each guide by its key: `{ "axis": "horizontal", "position": 10, "order": 1 }`.

A **comment thread** is the shared `CommentThread` (KitCommon), its anchor the shared
`kdm.CommentAnchor`: the image (`"image"`) or layers by their object ids, and a point in pixels,
`{ "ids": ["image"], "point": { "x": 12, "y": 30 }, "label": "Sky" }`. The kit adds the colour
and popup rectangle a `.psd` note shows it with. A note is one text at a point: what else a thread
has (its layers, area, quote, label, replies apart, and that it is resolved) a `.psd` leaves to the
document's comments part, which names a layer by its number in the file (`anchor.layers`), since a
layer read from a `.psd` gets a new object id. The file decides which threads there are and what
their notes say; the part gives the rest back to a note that is as it was.

Fixed-length arrays of numbers of one meaning, in the order given: a colour's `c`, a transform's
`m` (`[a, b, c, d, e, f]`), a box `[x, y, width, height]` (a live shape) or `[x0, y0, x1, y1]` (a
warp), a point `[x, y]`, a note's popup `[left, top, right, bottom]`, a slice's `outsets`
`[top, left, bottom, right]`, Blend If's `[low, high]` halves, and an adjustment's per-channel
records and sliders in the order its description gives.

## Units

The `KitModel` M29 units where they apply: a type size, leading, baseline shift, indent and
paragraph spacing are in points; an opacity, a fill opacity, a mask's density, a colour's
components and alpha, an effect's spread, choke, noise, jitter and range, a gradient's stop
positions, opacity stops, scale and centre offset, a type run's horizontal and vertical scale, auto
leading (a multiple of the size), a curve's points, and the amounts of the colour adjustments
(Hue/Saturation's saturation and lightness and its ranges', Vibrance, Black & White's weights,
Selective Color's inks; signed ones from -1 to 1) and a warp's bend and distortions are fractions,
1 being 100%. The `.psd` stores the adjustments and the warps in percent and its codec converts.
The kit's own units:

- **Pixels of the image**, this kit's domain unit: the canvas, a tile, a guide, a path's knots, a
  transform's translation, a text box, an artboard, a slice, a live shape, a warp's box and mesh,
  an effect's distance, size and soften, a mask's feather, a measurement's points, a note's popup.
- **Degrees from 3 o'clock, x+ toward y+ positive** (clockwise on screen): an effect's light and
  the global light (the direction a light comes from), a gradient's angle, a pattern's rotation, a
  clone source's rotation. The `.psd` stores them counter-clockwise and its codec converts; the
  editor's dials show them counter-clockwise, so the default light reads 120°. An altitude is in
  degrees above the image; a hue in degrees.
- **The adjustments' own scales**, as their commands and the `.psd` give them, for the
  parameters of a named operation that are not shares of a whole: brightness (-150 to 150),
  contrast and colour balance in percent; exposure in stops; a gamma as a factor.
- **The 8-bit levels**, 0 to 255: Blend If's sliders, an indexed image's colour table and a
  slice's background (`[alpha, red, green, blue]`), the scales those are defined in.
- **1/1000 em** for tracking and manual kerning (`tracking`, `manualKerning`), as every font metric.
- **Frames and frames per second** for a video layer and the timeline.
- **Pixels per inch** for the resolution (`Image.dpi`); screen pixels for a count group's marker
  and label sizes.
- A slice's `horizontalAlign` and `verticalAlign` are the alignment's number as its commands take
  it (0 default, then left, centre, right; top, middle, bottom, baseline).

## Kept members

Members the kit keeps for the `.psd` and writes back unchanged; an editor or an agent never reads
them, they are written only when there is something to keep, and their content is the other
format's own data (its bytes an asset):

| Where | What |
| --- | --- |
| `psdKept` of a type, shape or object layer's `data` | the layer's type, shape or placed-layer descriptor |
| `Layer.styleSettings.psdKept`, a comp's `effects.psdKept` | the layer style's block |
| `Layer.extra.psdBlocksKept` | the layer's blocks the model does not read, `[{ "key": <4 bytes in hexadecimal>, "data": <asset reference> }]` |
| `Path.psdKept` | a saved path's record, written back while it reads as the path |
| an `unsupported` adjustment's `psdKept` | the bytes of an adjustment this build cannot evaluate, with its `psdKey` |
| `docState.textStyles.psdKept` | the type styles' style sheets, as read (JSON) |
| `docState.duotone.psdKept` | the colour mode data of a duotone image |
| `docState.psdResourcesKept` | image resources the model does not read, `[{ "id", "name", "data" }]` |
| `docState.psdGlobalBlocksKept` | global blocks the model does not read, `[{ "signature", "key", "data" }]` |

Not stored at all, and made again when the image opens: a type, shape or object layer's rendered
pixels and a fill layer's, a layer's bounds, a group's expanded state (each person's own) and the
automatic slices.

## What can be linked to

The kit declares no `view` members of its own yet: a link names the image. The objects its tools
name by tool id are layers (`Layer.number`), layer comps (`comp:<number>`), saved paths
(`path:<key>`) and patterns (`pattern:<key>`).

## Round trip

**`.psd` and `.psb`.** Read into the model: the canvas, mode, depth, resolution and ICC profile;
pixel layers with their masks, blend modes, opacities, visibility, names, locks, labels and
clipping; groups and artboards; adjustment and fill layers; layer effects; type layers with their
runs, paragraph styles, warp and the type styles; shape layers and vector masks; object layers,
embedded and linked, with their placement, warp and editable filters (filters the kit models
become its own commands; any other filter is kept as read and listed as not editable) and their
filter mask; alpha and spot channels; Blend If and advanced blending; link groups; video layers;
saved, work and clipping paths; patterns; guides; slices; layer comps; notes (as comment threads);
the colour table, duotone inks, global light, measurement scale and marks, variables and data sets,
and the XMP, EXIF and text metadata. Kept and written back unchanged: everything in "Kept members";
an unedited imported object layer is written byte for byte. Made again on save: the merged
composite and each type, shape and object layer's pixels.

**`.kphoto`.** Everything above, as the content the generated part describes; a `.kphoto` saved
unchanged is the same bytes.

<!-- kition-format:begin (generated by kition-base tools/format-page.mjs from the schema; edit the schema, not this text) -->

## Object types

Generated from the kit's `model/schema.json` (`kit.photo`, schema version 1). The root type is `Image`. A field left out of an object is empty (KitModel M5); a value's kinds are KitModel's field kinds, and a described value has the shape given here (KitModel M31).

### `Image`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `bitDepth` | integer |  | ≥ 8, ≤ 32, Bits per channel: 8, 16 or 32 (32 is floating point). |
| `channels` | list | `Channel` |  |
| `comps` | list | `Comp` |  |
| `docState` | map | entries `xmp`, `exif`, `text`, `psdResourcesKept`, `psdGlobalBlocksKept`, `globalLight`, `workPath`, `clippingPath` and 7 more | The image's other parts, one entry each; a part with no value has no entry. |
| `dpi` | number |  | ≥ 1, ≤ 30000 |
| `guides` | map | every entry [`Guide`](#guide) | The guides by their keys. |
| `height` | integer |  | ≥ 1, ≤ 25600 |
| `icc` | json | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) | optional, The ICC profile. |
| `layers` | tree | `Layer` |  |
| `mode` | enum | one of `bitmap`, `grayscale`, `indexed`, `rgb`, `cmyk`, `lab`, `multichannel`, `duotone` |  |
| `paths` | list | `Path` |  |
| `patterns` | list | `Pattern` |  |
| `width` | integer |  | ≥ 1, ≤ 25600 |

`Image.docState` entries:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `xmp` | string |  |  | The XMP metadata packet. |
| `exif` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The EXIF block. |
| `text` | array of object: `key`, `value` |  |  | Text metadata entries (a PNG's text chunks), keys repeating as the file had them. |
| `psdResourcesKept` | array of object: `id`, `name`, `data` |  |  | The `.psd` image resources the model does not read, kept to write them back. |
| `psdGlobalBlocksKept` | array of object: `signature`, `key`, `data` |  |  | The `.psd` global blocks the model does not read, kept to write them back. |
| `globalLight` | object: `angle`, `altitude` |  | required | The light effects use when they follow the global light. |
| `workPath` | [`VectorPath`](#vectorpath) |  |  | The work path. |
| `clippingPath` | object: `name`, `flatness` |  |  | The path that clips the image on export. |
| `colorTable` | object: `colors`, `transparent` |  |  | An indexed image's colour table. |
| `duotone` | object: `inks`, `psdKept` |  |  | A duotone image's inks. |
| `measurement` | object: `scale`, `countGroups`, `activeCountGroup`, `ruler` |  | required | The measurement scale, the count groups and the ruler. |
| `textStyles` | [`TextStyles`](#textstyles) |  | required |  |
| `slices` | object: `groupName`, `list` |  | required | The slices. |
| `variables` | object: `defs`, `dataSets`, `active` |  | required | The variables and data sets. |
| `timeline` | object: `fps`, `duration`, `current`, `workStart`, `workEnd` |  |  | The timeline. |

`Image.docState.text[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `key` | string |  | required |  |
| `value` | string |  | required |  |

`Image.docState.psdResourcesKept[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer |  | required |  |
| `name` | string |  | required |  |
| `data` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  | required |  |

`Image.docState.psdGlobalBlocksKept[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `signature` | string |  | required | 4 bytes in hexadecimal. |
| `key` | string |  | required | 4 bytes in hexadecimal. |
| `data` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  | required |  |

`Image.docState.globalLight` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `angle` | number | degrees | required | degrees from 3 o'clock, x+ toward y+ positive (clockwise on screen). |
| `altitude` | number | degrees | required |  |

`Image.docState.clippingPath` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required | The saved path, by its name. |
| `flatness` | number |  | required | In device pixels. |

`Image.docState.colorTable` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `colors` | array of [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `transparent` | integer |  |  | The entry shown transparent. |

`Image.docState.duotone` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `inks` | array of object: `name`, `color`, `curve` |  | required |  |
| `psdKept` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The colour mode data of the `.psd`, kept to write it back. |

`Image.docState.measurement` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `scale` | object: `pixelLength`, `logicalLength`, `units` |  | required | `pixelLength` pixels are `logicalLength` `units`. |
| `countGroups` | array of object: `name`, `color`, `markerSize`, `labelSize`, `hidden`, `points` |  | required |  |
| `activeCountGroup` | integer |  | required | The count group new markers go to, by its place. |
| `ruler` | object: `start`, `end`, `protractor` |  |  |  |

`Image.docState.slices` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `groupName` | string |  | required |  |
| `list` | array of [`Slice`](#slice) |  | required |  |

`Image.docState.variables` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `defs` | array of [`VariableDef`](#variabledef) |  | required |  |
| `dataSets` | array of [`DataSet`](#dataset) |  | required |  |
| `active` | integer |  |  | The data set shown, by its place. |

`Image.docState.timeline` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `fps` | number |  | required | Frames per second. |
| `duration` | integer |  | required | In frames. |
| `current` | integer |  | required | Always 0: the playhead is each person's own. |
| `workStart` | integer |  | required | In frames. |
| `workEnd` | integer |  | required | In frames. |

### `Channel`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `name` | string |  |  |
| `surface` | ref | `Surface` | owns |

### `Comment`

tool id `comment:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `author` | string |  |  |
| `body` | text | plain text |  |
| `created` | string |  | optional |
| `mentions` | json | [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions) | optional |
| `name` | string |  | optional |

### `CommentThread`

tool id `thread:` + `$id`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `anchor` | json | [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor); members `area` | The image (`image`) or layers by their object ids, and a point in pixels of the image; on a layer, the point keeps its place in the layer's bounds as the layer moves. `quote` is the words of a type layer the thread is about. |
| `color` | json | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) | optional, The colour of the thread's note in a `.psd`. |
| `comments` | list | `Comment` |  |
| `popup` | json | [`Frame`](#frame) | optional, Where the note's popup opens in a `.psd`, all 0 for its default place. |
| `resolved` | boolean |  | optional |

`CommentThread.anchor` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `area` | object: `x`, `y`, `width`, `height` |  |  | The part of the image the thread is about (a selection's bounds), in pixels of the image. |

`CommentThread.anchor.area` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | pixels | required |  |
| `y` | number | pixels | required |  |
| `width` | number | pixels | required |  |
| `height` | number | pixels | required |  |

### `Comp`

tool id `comp:` + `number`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `applyAppearance` | boolean |  | "applies appearance" |
| `applyPosition` | boolean |  | "applies position" |
| `applyVisibility` | boolean |  | "applies visibility" |
| `comment` | string |  | optional |
| `name` | string |  |  |
| `number` | integer |  | optional, read-only |
| `states` | json | array of object: `layer`, `hidden`, `position`, `appearance` | optional, What the comp records of each layer. |

`Comp.states[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `layer` | string |  | required | The layer, by its object id; empty when the layer was gone. |
| `hidden` | boolean |  |  |  |
| `position` | [integer, integer] |  |  | The top left of the layer's content `[x, y]`. |
| `appearance` | object: `blend`, `opacity`, `fillOpacity`, `effects` |  |  |  |

### `Layer`

tool id `layer:` + `number`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `blend` | enum | one of `passThrough`, `normal`, `dissolve`, `darken`, `multiply`, `colorBurn`, `linearBurn`, `darkerColor`, `lighten`, `screen`, `colorDodge`, `linearDodge` and 16 more |  |
| `clipped` | boolean |  | "clipped" |
| `data` | json | object tagged by `kind`: `brightnessContrast`, `levels`, `curves`, `exposure`, `vibrance`, `hueSaturation`, `colorBalance`, `blackWhite`, `photoFilter`, `channelMixer`, `colorLookup`, `invert` and 8 more | optional, What the layer's `kind` holds beside its pixels: an adjustment's or a fill's settings (named by `kind`), or a pixel layer's default pixel, an artboard, a type, shape or object layer's content. Absent for a plain group and a pixel layer whose untouched pixels are transparent. |
| `extra` | json | members `vectorMask`, `label`, `linkGroup`, `excludedChannels`, `blendIf`, `advanced`, `psdBlocksKept`, `video` | optional, The rest of the layer: labels, links, blending options, kept `.psd` blocks, video. |
| `fillOpacity` | number | fraction | ≥ 0, ≤ 1 |
| `frames` | list | `Surface` |  |
| `hidden` | boolean |  |  |
| `kind` | enum | one of `raster`, `group`, `adjustment`, `fill`, `text`, `shape`, `smart` |  |
| `locks` | json | members `transparentPixels`, `pixels`, `position`, `artboard`, `all` | optional, What the layer's own locks keep from change. |
| `mask` | ref | `Surface` | optional, owns |
| `name` | string |  |  |
| `number` | integer |  | optional, read-only |
| `opacity` | number | fraction | ≥ 0, ≤ 1 |
| `styleSettings` | json | members `hidden`, `psdKept`, `reference` | optional, The layer style's settings; its effects are the layer's `styles`. |
| `styles` | list | `Style` |  |
| `text` | ref | `TextBody` | optional, owns |
| `tiles` | map | every entry [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) | The layer's pixels: each tile by its column and row, `"x,y"` (256 pixels a side), as the tile codec's bytes (`application/x-kition-photo-tile+zstd`). |

`Layer.data` variants:

Told apart by `kind`:
- `brightnessContrast`: [`Adjustment`](#adjustment)
- `levels`: [`Adjustment`](#adjustment)
- `curves`: [`Adjustment`](#adjustment)
- `exposure`: [`Adjustment`](#adjustment)
- `vibrance`: [`Adjustment`](#adjustment)
- `hueSaturation`: [`Adjustment`](#adjustment)
- `colorBalance`: [`Adjustment`](#adjustment)
- `blackWhite`: [`Adjustment`](#adjustment)
- `photoFilter`: [`Adjustment`](#adjustment)
- `channelMixer`: [`Adjustment`](#adjustment)
- `colorLookup`: [`Adjustment`](#adjustment)
- `invert`: [`Adjustment`](#adjustment)
- `posterize`: [`Adjustment`](#adjustment)
- `threshold`: [`Adjustment`](#adjustment)
- `gradientMap`: [`Adjustment`](#adjustment)
- `selectiveColor`: [`Adjustment`](#adjustment)
- `unsupported`: [`Adjustment`](#adjustment)
- `solid`: [`LayerFill`](#layerfill)
- `gradient`: [`LayerFill`](#layerfill)
- `pattern`: [`LayerFill`](#layerfill)
- none of them: object that is one of `defaultPixel`, `artboard`, `fontFamily`, `path`, `source`

`Layer.extra` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `vectorMask` | [`VectorMask`](#vectormask) |  |  |  |
| `label` | one of `none`, `red`, `orange`, `yellow`, `green`, `blue`, `violet`, `gray`, `seafoam`, `indigo`, `magenta`, `fuchsia` |  | required | The colour label. |
| `linkGroup` | string |  |  | The link group, a whole number in decimal. |
| `excludedChannels` | integer |  | required | The colour channels that do not blend, one bit each, the first channel the lowest bit. |
| `blendIf` | [`BlendIf`](#blendif) |  | required |  |
| `advanced` | [`AdvancedBlending`](#advancedblending) |  | required |  |
| `psdBlocksKept` | array of object: `key`, `data` |  |  | The `.psd` layer blocks the model does not read, kept to write them back. |
| `video` | object: `source`, `fps`, `showAltered`, `sound` |  |  | A video layer's source and rate; its frames are the layer's `frames`. |

`Layer.extra.psdBlocksKept[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `key` | string |  | required | 4 bytes in hexadecimal. |
| `data` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  | required |  |

`Layer.extra.video` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `source` | object tagged by `kind`: `blank`, `file` |  | required | Where the footage came from. |
| `fps` | number |  | required | Frames per second. |
| `showAltered` | boolean |  | required |  |
| `sound` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The clip's stereo WAV recording. |

`Layer.locks` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `transparentPixels` | boolean |  | required | Lock Transparent Pixels: painting keeps each pixel's opacity. |
| `pixels` | boolean |  | required |  |
| `position` | boolean |  | required |  |
| `artboard` | boolean |  | required |  |
| `all` | boolean |  | required |  |

`Layer.styleSettings` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `hidden` | boolean |  | required | Whether the whole style is switched off. |
| `psdKept` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The layer style's block in the `.psd`, kept to write it back. |
| `reference` | [number, number] |  |  | Where linked patterns of the style anchor their tiling, `[x, y]` in pixels; left out for the layer's top left. |

### `Path`

tool id `path:` + `key`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `key` | string |  | optional, read-only |
| `name` | string |  |  |
| `path` | json | [`VectorPath`](#vectorpath) | optional |
| `psdKept` | json | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) | optional, The path's record in the `.psd`, kept to write it back while it reads as `path`. |

### `Pattern`

tool id `pattern:` + `key`.

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `height` | integer |  | ≥ 1 |
| `key` | string |  | optional, read-only |
| `name` | string |  |  |
| `pixels` | json | [`EmbeddedSurface`](#embeddedsurface) |  |
| `width` | integer |  | ≥ 1 |

### `Style`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `effect` | json | [`Effect`](#effect) |  |

### `Surface`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `props` | json | members `key`, `format`, `defaultPixel`, `enabled`, `linked`, `density`, `feather`, `color` and 3 more | optional, What a mask, a channel or a video frame has beside its pixels. |
| `tiles` | map | every entry [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) | The pixels: each tile by its column and row, `"x,y"` (256 pixels a side), as the tile codec's bytes. |

`Surface.props` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `key` | string |  |  | A channel's key, the same in every copy of the image. |
| `format` | [`PixelFormat`](#pixelformat) |  |  | A video frame's pixel format (a mask's and a channel's follow from what holds them). |
| `defaultPixel` | array of number |  | required | The value of every pixel no tile holds, one per channel. |
| `enabled` | boolean |  | required | A mask: whether it applies. |
| `linked` | boolean |  | required | A mask: whether it moves with the layer. |
| `density` | number (≥ 0, ≤ 1) | fraction | required | A mask's density. |
| `feather` | number (≥ 0) | pixels | required | A mask's feather. |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  | A channel's overlay colour. |
| `opacity` | number (≥ 0, ≤ 1) | fraction | required | A channel's overlay opacity. |
| `spot` | object: `color`, `solidity` |  |  | A spot channel's ink. |
| `indicates` | one of `maskedAreas`, `selectedAreas` |  |  | Which areas a channel's overlay colour marks. |

`Surface.props.spot` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `solidity` | number | fraction | required |  |

### `TextBody`

| Field | Kind | Value | Notes |
| --- | --- | --- | --- |
| `content` | text | rich text (marks below) |  |

`TextBody.content` marks:

| Mark | Grows | Value | Unit |
| --- | --- | --- | --- |
| `char` | after | [`CharStyle`](#charstyle) |  |
| `paragraph` | after | [`ParagraphStyle`](#paragraphstyle) |  |
| `paragraphRun` | after | integer (≥ 0) |  |
| `run` | after | integer (≥ 0) |  |

## Definitions

The value shapes the schema defines once and names by `type` (KitModel M31):

### `Adjustment`

An adjustment layer's settings, named by `kind`.

Value: object tagged by `kind`: `brightnessContrast`, `levels`, `curves`, `exposure`, `vibrance`, `hueSaturation`, `colorBalance`, `blackWhite`, `photoFilter`, `channelMixer`, `colorLookup`, `invert` and 5 more.

Told apart by `kind`:

- `brightnessContrast`: `brightness`: number; `contrast`: number; `legacy`: boolean
- `levels`: `master`: [`LevelsChannel`](#levelschannel); `perChannel`: object of [`LevelsChannel`](#levelschannel); `space`: one of `rgb`, `cmyk`, `lab`; `black`: [`LevelsChannel`](#levelschannel)
- `curves`: `master`: array of [`CurvePoint`](#curvepoint); `perChannel`: object of array of [`CurvePoint`](#curvepoint); `space`: one of `rgb`, `cmyk`, `lab`; `black`: array of [`CurvePoint`](#curvepoint)
- `exposure`: `exposure`: number; `offset`: number; `gamma`: number
- `vibrance`: `vibrance`: number; `saturation`: number
- `hueSaturation`: `hue`: number; `saturation`: number; `lightness`: number; `colorize`: boolean; `ranges`: object: `reds`, `yellows`, `greens`, `cyans`, `blues`, `magentas`
- `colorBalance`: `shadows`: [`ColorBalanceTone`](#colorbalancetone); `midtones`: [`ColorBalanceTone`](#colorbalancetone); `highlights`: [`ColorBalanceTone`](#colorbalancetone); `preserveLuminosity`: boolean
- `blackWhite`: `weights`: object: `reds`, `yellows`, `greens`, `cyans`, `blues`, `magentas`; `tint`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) (optional)
- `photoFilter`: `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor); `density`: number; `preserveLuminosity`: boolean
- `channelMixer`: `matrix`: object: `red`, `green`, `blue`; `monochrome`: boolean
- `colorLookup`: `name`: string; `lut`: array of number (optional); `size`: integer; `tetrahedral`: boolean; `dither`: boolean
- `invert`: no further members
- `posterize`: `levels`: integer
- `threshold`: `level`: number
- `gradientMap`: `stops`: array of object: `position`, `color`; `reverse`: boolean; `dither`: boolean
- `selectiveColor`: `relative`: boolean; `adjustments`: object: `reds`, `yellows`, `greens`, `cyans`, `blues`, `magentas`, `whites`, `neutrals` and 1 more
- `unsupported`: `psdKey`: string; `psdKept`: [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)

`Adjustment.perChannel` members (variant `levels`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | [`LevelsChannel`](#levelschannel) |  | required |  |

`Adjustment.perChannel` members (variant `curves`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | array of [`CurvePoint`](#curvepoint) |  | required |  |

`Adjustment.ranges` members (variant `hueSaturation`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `reds` | [`HueRange`](#huerange) |  | required |  |
| `yellows` | [`HueRange`](#huerange) |  | required |  |
| `greens` | [`HueRange`](#huerange) |  | required |  |
| `cyans` | [`HueRange`](#huerange) |  | required |  |
| `blues` | [`HueRange`](#huerange) |  | required |  |
| `magentas` | [`HueRange`](#huerange) |  | required |  |

`Adjustment.weights` members (variant `blackWhite`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `reds` | number | fraction | required |  |
| `yellows` | number | fraction | required |  |
| `greens` | number | fraction | required |  |
| `cyans` | number | fraction | required |  |
| `blues` | number | fraction | required |  |
| `magentas` | number | fraction | required |  |

`Adjustment.matrix` members (variant `channelMixer`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `red` | [`ChannelMixerRow`](#channelmixerrow) |  | required |  |
| `green` | [`ChannelMixerRow`](#channelmixerrow) |  | required |  |
| `blue` | [`ChannelMixerRow`](#channelmixerrow) |  | required |  |

`Adjustment.stops[]` members (variant `gradientMap`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `position` | number | fraction | required |  |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | An RGB colour. |

`Adjustment.adjustments` members (variant `selectiveColor`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `reds` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `yellows` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `greens` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `cyans` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `blues` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `magentas` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `whites` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `neutrals` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |
| `blacks` | [`SelectiveColorInks`](#selectivecolorinks) |  | required |  |

### `AdvancedBlending`

The advanced blending switches.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `knockout` | one of `none`, `shallow`, `deep` |  | required |  |
| `blendInterior` | boolean |  | required |  |
| `blendClipped` | boolean |  | required |  |
| `transparencyShapes` | boolean |  | required |  |
| `layerMaskHidesEffects` | boolean |  | required |  |
| `vectorMaskHidesEffects` | boolean |  | required |  |

### `Affine`

A 2-D affine transform `{a, b, c, d, e, f}`: a point (x, y) goes to (a·x + c·y + e, b·x + d·y + f).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `a` | number |  | required |  |
| `b` | number |  | required |  |
| `c` | number |  | required |  |
| `d` | number |  | required |  |
| `e` | number | pixels | required | The horizontal move, in pixels of the image. |
| `f` | number | pixels | required | The vertical move, in pixels of the image. |

### `Artboard`

A group that is an artboard: its children are clipped to its rectangle.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `frame` | [`Frame`](#frame) |  | required | The board's box. |
| `background` | object tagged by `kind`: `white`, `black`, `transparent`, `custom` |  | required | The artboard's background: white, black, transparent, or a colour (its members beside `kind`). |
| `preset` | string |  | required | The size preset it was made from, if any. |

`Artboard.background` variants:

Told apart by `kind`:
- `white`: no further members
- `black`: no further members
- `transparent`: no further members
- `custom`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)

### `Auto`

A member made automatic over the value its style's basis sets.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `kind` | `"auto"` |  | required |  |

### `Bevel`

A bevel and emboss.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `hidden` | boolean |  | required | Whether the effect is switched off. |
| `style` | one of `outerBevel`, `innerBevel`, `emboss`, `pillowEmboss`, `strokeEmboss` |  | required |  |
| `technique` | one of `smooth`, `chiselHard`, `chiselSoft` |  | required |  |
| `depth` | number | fraction | required | From 0 to 10. |
| `up` | boolean |  | required | Whether the bevel rises (else it sinks). |
| `size` | number | pixels | required |  |
| `soften` | number | pixels | required |  |
| `angle` | number | degrees | required | The direction the light comes from, degrees from 3 o'clock, x+ toward y+ positive (clockwise on screen). |
| `altitude` | number | degrees | required | The light's height above the image. |
| `useGlobalLight` | boolean |  | required |  |
| `glossContour` | [`Contour`](#contour) |  | required |  |
| `highlight` | [`BevelLight`](#bevellight) |  | required |  |
| `highlightColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `shadow` | [`BevelLight`](#bevellight) |  | required |  |
| `shadowColor` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `contour` | object: `contour`, `range`, `antiAlias` |  |  | The contour that shapes the bevel's height. |
| `texture` | object: `name`, `id`, `scale`, `depth`, `invert`, `link`, `phase` |  |  | A pattern of the image whose lightness is added to the height. |

`Bevel.contour` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `contour` | [`Contour`](#contour) |  | required |  |
| `range` | number | fraction | required |  |
| `antiAlias` | boolean |  | required |  |

`Bevel.texture` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `id` | string |  | required |  |
| `scale` | number | fraction | required |  |
| `depth` | number | fraction | required | From -10 to 10; below 0 carves the pattern in. |
| `invert` | boolean |  | required |  |
| `link` | boolean |  | required | Whether the pattern tiles from the layer (else the canvas). |
| `phase` | [number, number] |  | required | The pattern's origin offset `[x, y]` in pixels. |

### `BevelLight`

The highlight or the shadow of a Bevel & Emboss.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean |  | required | Whether this part is painted. |
| `blend` | [`kdm.BlendMode`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmblendmode) |  | required |  |
| `opacity` | number | fraction | required |  |

### `BlendIf`

Blend If: which of the layer's pixels blend, by their own value and the value beneath them.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `ranges` | array of object: `thisLayer`, `underlying` |  | required | Gray (the colour channels together), then each colour channel of the image's mode; empty when every pixel blends. |

`BlendIf.ranges[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `thisLayer` | [`BlendRange`](#blendrange) |  | required |  |
| `underlying` | [`BlendRange`](#blendrange) |  | required |  |

### `BlendPoint`

One Blend If point and its two halves.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `low` | integer |  | required | The low half, 0 to 255. |
| `high` | integer |  | required | The high half, 0 to 255; above `low` when the point is split. |

### `BlendRange`

One Blend If slider pair, on the 8-bit scale.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `black` | [`BlendPoint`](#blendpoint) |  | required | The black point. |
| `white` | [`BlendPoint`](#blendpoint) |  | required | The white point. |

### `ChannelMixerRow`

What one output channel of Channel Mixer takes from red, green and blue, and a constant.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `red` | number | fraction | required |  |
| `green` | number | fraction | required |  |
| `blue` | number | fraction | required |  |
| `constant` | number | fraction | required |  |

### `CharAttrs`

Some of a character style's members, as a style sets them over its basis.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `fontFamily` | string |  |  |  |
| `fontStyle` | string |  |  |  |
| `postscriptName` | string, or [`Auto`](#auto) |  |  |  |
| `weight` | integer |  |  | 100 to 900. |
| `italic` | boolean |  |  |  |
| `fontSize` | number | points |  |  |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  |  |
| `tracking` | number |  |  | In 1/1000 em. |
| `leading` | number, or [`Auto`](#auto) |  |  |  |
| `baselineShift` | number | points |  |  |
| `horizontalScale` | number | fraction |  |  |
| `verticalScale` | number | fraction |  |  |
| `underline` | boolean |  |  |  |
| `strikethrough` | boolean |  |  |  |
| `fauxBold` | boolean |  |  |  |
| `fauxItalic` | boolean |  |  |  |
| `kerning` | one of `metrics`, `optical`, `off` |  |  |  |
| `manualKerning` | number |  |  | Manual kerning, in 1/1000 em. |
| `caps` | one of `normal`, `smallCaps`, `allCaps` |  |  |  |
| `ligatures` | boolean |  |  |  |
| `discretionaryLigatures` | boolean |  |  |  |
| `features` | array of object: `tag`, `value` |  |  |  |
| `variations` | array of object: `axis`, `value` |  |  |  |
| `language` | string, or [`Auto`](#auto) |  |  |  |

`CharAttrs.features[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `tag` | string |  | required | An OpenType feature tag. |
| `value` | integer |  | required |  |

`CharAttrs.variations[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `axis` | string |  | required | A variation axis tag. |
| `value` | number |  | required | In the axis's own units. |

### `CharStyle`

A run's character style, whole; `leading` is left out for automatic leading.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `fontFamily` | string |  | required |  |
| `fontStyle` | string |  | required |  |
| `postscriptName` | string |  |  |  |
| `weight` | integer |  | required | 100 to 900. |
| `italic` | boolean |  | required |  |
| `fontSize` | number | points | required |  |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `tracking` | number |  | required | In 1/1000 em. |
| `leading` | number | points |  |  |
| `baselineShift` | number | points | required |  |
| `horizontalScale` | number | fraction | required |  |
| `verticalScale` | number | fraction | required |  |
| `underline` | boolean |  | required |  |
| `strikethrough` | boolean |  | required |  |
| `fauxBold` | boolean |  | required |  |
| `fauxItalic` | boolean |  | required |  |
| `kerning` | one of `metrics`, `optical`, `off` |  | required |  |
| `manualKerning` | number |  | required | Manual kerning, in 1/1000 em. |
| `caps` | one of `normal`, `smallCaps`, `allCaps` |  | required |  |
| `ligatures` | boolean |  | required |  |
| `discretionaryLigatures` | boolean |  | required |  |
| `features` | array of object: `tag`, `value` |  | required |  |
| `variations` | array of object: `axis`, `value` |  | required |  |
| `language` | string |  |  |  |
| `styleSheet` | integer |  |  | The character style (`docState.textStyles.character`), by its id. |

`CharStyle.features[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `tag` | string |  | required | An OpenType feature tag. |
| `value` | integer |  | required |  |

`CharStyle.variations[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `axis` | string |  | required | A variation axis tag. |
| `value` | number |  | required | In the axis's own units. |

### `ColorBalanceTone`

Colour Balance's three axes for one tonal range.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `cyanRed` | number |  | required | Cyan (negative) to red, -100 to 100. |
| `magentaGreen` | number |  | required | Magenta (negative) to green, -100 to 100. |
| `yellowBlue` | number |  | required | Yellow (negative) to blue, -100 to 100. |

### `ColorMode`

A colour model.

Value: one of `bitmap`, `grayscale`, `indexed`, `rgb`, `cmyk`, `lab`, `multichannel`, `duotone`.

### `Contour`

The transfer curve an effect applies to its coverage.

Value: object tagged by `kind`: `linear`, `custom`.

Told apart by `kind`:

- `linear`: no further members
- `custom`: `name`: string; `points`: array of [`CurvePoint`](#curvepoint)

### `CurvePoint`

A point of a curve, both values fractions.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `input` | number | fraction | required |  |
| `output` | number | fraction | required |  |

### `DataSet`

A data set: a value for each variable.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `values` | array of object tagged by `kind`: `visibility`, `text`, `pixels` |  | required |  |

`DataSet.values[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `variable` | string |  | required | The variable, by its name. |

`DataSet.values[]` variants:

Told apart by `kind`:
- `visibility`: `value`: boolean
- `text`: `value`: string
- `pixels`: `value`: string

### `EditableFilter`

A filter applied to an object layer that stays editable.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `command` | string |  | required | The filter command's id (`filter.blur.gaussian`). |
| `params` | object |  | required | The command's parameters, as the command takes them. |
| `blend` | [`kdm.BlendMode`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmblendmode) |  | required |  |
| `opacity` | number | fraction | required |  |
| `hidden` | boolean |  | required |  |

### `Effect`

One layer effect, named by `kind`.

Value: object tagged by `kind`: `dropShadow`, `innerShadow`, `outerGlow`, `innerGlow`, `stroke`, `colorOverlay`, `gradientOverlay`, `patternOverlay`, `satin`, `bevelEmboss`.

Told apart by `kind`:

- `dropShadow`: [`LayerStyleShadow`](#layerstyleshadow)
- `innerShadow`: [`LayerStyleShadow`](#layerstyleshadow)
- `outerGlow`: [`LayerStyleGlow`](#layerstyleglow)
- `innerGlow`: [`LayerStyleGlow`](#layerstyleglow)
- `stroke`: `common`: [`FxCommon`](#fxcommon); `width`: number; `position`: one of `outside`, `inside`, `center`; `paint`: [`FxPaint`](#fxpaint)
- `colorOverlay`: `common`: [`FxCommon`](#fxcommon); `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- `gradientOverlay`: `common`: [`FxCommon`](#fxcommon); `gradient`: [`LayerGradient`](#layergradient); `dither`: boolean
- `patternOverlay`: `common`: [`FxCommon`](#fxcommon); `name`: string; `id`: string; `scale`: number; `angle`: number; `link`: boolean; `phase`: [number, number]
- `satin`: `common`: [`FxCommon`](#fxcommon); `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor); `angle`: number; `distance`: number; `size`: number; `contour`: [`Contour`](#contour); `antiAlias`: boolean; `invert`: boolean
- `bevelEmboss`: [`Bevel`](#bevel)

### `EffectsData`

A layer style, whole.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `hidden` | boolean |  | required | Whether the whole style is switched off. |
| `items` | array of [`Effect`](#effect) |  | required |  |
| `psdKept` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The layer style's block in the `.psd`, kept to write it back. |
| `reference` | [number, number] |  |  | `[x, y]` in pixels of the image. |

### `EmbeddedSurface`

Pixels kept whole in a value: their format and their tiles.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `format` | [`PixelFormat`](#pixelformat) |  | required |  |
| `defaultPixel` | array of number |  | required | The value of every pixel no tile holds, one per channel. |
| `tiles` | object of [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  | required | Each tile by its column and row, `"x,y"` (256 pixels a side), as the tile codec's bytes (`application/x-kition-photo-tile+zstd`). |

`EmbeddedSurface.tiles` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `*` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  | required |  |

### `Frame`

A box in pixels of the image: its top-left corner and its size.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | pixels | required |  |
| `y` | number | pixels | required |  |
| `width` | number | pixels | required |  |
| `height` | number | pixels | required |  |

### `FxCommon`

What every layer effect but Bevel & Emboss has.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `hidden` | boolean |  | required | Whether the effect is switched off. |
| `blend` | [`kdm.BlendMode`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmblendmode) |  | required |  |
| `opacity` | number | fraction | required |  |

### `FxPaint`

The paint of a stroke or a glow effect: a colour, a gradient or a pattern of the image (`Image.patterns`, by `id` and then `name`).

Value: object tagged by `kind`: `color`, `gradient`, `pattern`.

Told apart by `kind`:

- `color`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- `gradient`: [`LayerGradient`](#layergradient)
- `pattern`: `name`: string; `id`: string; `scale`: number

### `GradientStop`

A colour stop of a gradient.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `position` | number | fraction | required | Where along the gradient. |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |

### `GradientStyle`

The geometry of a gradient.

Value: one of `linear`, `radial`, `angle`, `reflected`, `diamond`.

### `Guide`

A guide.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `axis` | one of `horizontal`, `vertical` |  | required |  |
| `position` | number | pixels | required |  |
| `order` | number |  | required | Where the guide sorts among its axis's guides. |

### `HueRange`

One of Hue/Saturation's six colour ranges.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `hue` | number | degrees | required | The hue shift, -180 to 180. |
| `saturation` | number | fraction | required | -1 to 1 (1 is 100%). |
| `lightness` | number | fraction | required | -1 to 1 (1 is 100%). |
| `bounds` | object: `start`, `fullStart`, `fullEnd`, `end` |  | required | The hues that bound the range; they may pass 0 or 360. |

`HueRange.bounds` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `start` | number | degrees | required | Where the range starts fading in. |
| `fullStart` | number | degrees | required | Where it is fully on. |
| `fullEnd` | number | degrees | required | Where it starts fading out. |
| `end` | number | degrees | required | Where it ends. |

### `Knot`

One knot of a path.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `anchor` | [`Point`](#point) |  | required |  |
| `inCtrl` | [`Point`](#point) |  | required | The control point of the segment that ends here. |
| `outCtrl` | [`Point`](#point) |  | required | The control point of the segment that starts here. |
| `smooth` | boolean |  | required | Whether the two control points move together. |

### `LayerFill`

A fill: a solid colour (the colour's members beside `kind`), a gradient or a pattern.

Value: object tagged by `kind`: `solid`, `gradient`, `pattern`.

Told apart by `kind`:

- `solid`: [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- `gradient`: `stops`: array of [`GradientStop`](#gradientstop); `angle`: number; `scale`: number; `style`: [`GradientStyle`](#gradientstyle); `reverse`: boolean; `opacityStops`: array of [`OpacityStop`](#opacitystop); `midpoints`: array of number; `offset`: [number, number]; `dither`: boolean; `align`: boolean
- `pattern`: `name`: string; `scale`: number; `id`: string; `angle`: number; `link`: boolean; `phase`: [number, number]

### `LayerGradient`

A gradient of a layer effect or an effect's paint.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `stops` | array of [`GradientStop`](#gradientstop) |  | required |  |
| `opacityStops` | array of [`OpacityStop`](#opacitystop) |  | required | Empty when the colour stops' alpha is the opacity. |
| `style` | [`GradientStyle`](#gradientstyle) |  | required |  |
| `angle` | number | degrees | required | degrees from 3 o'clock, x+ toward y+ positive (clockwise on screen). |
| `scale` | number | fraction | required |  |
| `reverse` | boolean |  | required |  |
| `align` | boolean |  | required | Whether the gradient is laid out in the layer's bounds (else the canvas). |
| `offset` | [number, number] |  | required | The centre's offset `[x, y]` as fractions of the bounds. |

### `LayerStyleGlow`

An outer or an inner glow.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `common` | [`FxCommon`](#fxcommon) |  | required |  |
| `paint` | [`FxPaint`](#fxpaint) |  | required |  |
| `technique` | one of `softer`, `precise` |  | required |  |
| `spread` | number | fraction | required | The spread (an outer glow) or the choke (an inner glow). |
| `size` | number | pixels | required |  |
| `contour` | [`Contour`](#contour) |  | required |  |
| `antiAlias` | boolean |  | required |  |
| `range` | number | fraction | required |  |
| `jitter` | number | fraction | required |  |
| `noise` | number | fraction | required |  |
| `source` | one of `center`, `edge` |  | required | An inner glow only: where it starts. |

### `LayerStyleShadow`

A drop or an inner shadow.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `common` | [`FxCommon`](#fxcommon) |  | required |  |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required |  |
| `angle` | number | degrees | required | The direction the light comes from, degrees from 3 o'clock, x+ toward y+ positive (clockwise on screen). |
| `useGlobalLight` | boolean |  | required |  |
| `distance` | number | pixels | required |  |
| `spread` | number | fraction | required | The spread (a drop shadow) or the choke (an inner shadow). |
| `size` | number | pixels | required |  |
| `contour` | [`Contour`](#contour) |  | required |  |
| `antiAlias` | boolean |  | required |  |
| `noise` | number | fraction | required |  |
| `knocksOut` | boolean |  | required | A drop shadow only: the layer knocks out the shadow beneath it. |

### `LevelsChannel`

One record of Levels.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `inBlack` | number | fraction | required |  |
| `inWhite` | number | fraction | required |  |
| `gamma` | number |  | required | The midtone gamma, 1 being neutral. |
| `outBlack` | number | fraction | required |  |
| `outWhite` | number | fraction | required |  |

### `LiveShape`

The shape a shape layer's path was made from, to edit it again.

Value: object tagged by `kind`: `rectangle`, `ellipse`, `polygon`, `line`.

Told apart by `kind`:

- `rectangle`: `frame`: [`Frame`](#frame); `radii`: object: `topLeft`, `topRight`, `bottomRight`, `bottomLeft`
- `ellipse`: `frame`: [`Frame`](#frame)
- `polygon`: `frame`: [`Frame`](#frame); `sides`: integer; `starRatio`: number
- `line`: `from`: [number, number]; `to`: [number, number]; `strokeWidth`: number

`LiveShape.radii` members (variant `rectangle`):

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `topLeft` | number | pixels | required |  |
| `topRight` | number | pixels | required |  |
| `bottomRight` | number | pixels | required |  |
| `bottomLeft` | number | pixels | required |  |

### `OpacityStop`

An opacity stop of a gradient.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `position` | number | fraction | required | Where along the gradient. |
| `opacity` | number | fraction | required |  |

### `ParaAttrs`

Some of a paragraph style's members, as a style sets them over its basis.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `align` | one of `left`, `center`, `right`, `justify` |  |  |  |
| `alignLast` | one of `center`, `right`, `justify` |  |  | A justified paragraph's last line. |
| `firstLineIndent` | number | points |  |  |
| `startIndent` | number | points |  |  |
| `endIndent` | number | points |  |  |
| `spaceBefore` | number | points |  |  |
| `spaceAfter` | number | points |  |  |
| `autoLeading` | number | fraction |  | Automatic leading as a multiple of the type size. |
| `direction` | one of `auto`, `ltr`, `rtl` |  |  |  |
| `hyphenate` | boolean |  |  |  |

### `ParagraphStyle`

A paragraph's style, whole.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `align` | one of `left`, `center`, `right`, `justify` |  | required |  |
| `alignLast` | one of `center`, `right`, `justify` |  |  | A justified paragraph's last line; left out when it is left-aligned. |
| `firstLineIndent` | number | points | required |  |
| `startIndent` | number | points | required |  |
| `endIndent` | number | points | required |  |
| `spaceBefore` | number | points | required |  |
| `spaceAfter` | number | points | required |  |
| `autoLeading` | number | fraction | required | Automatic leading as a multiple of the type size. |
| `direction` | one of `auto`, `ltr`, `rtl` |  | required |  |
| `hyphenate` | boolean |  | required |  |
| `styleSheet` | integer |  |  | The paragraph style (`docState.textStyles.paragraph`), by its id; left out for the basic paragraph style. |

### `ParagraphStyleDef`

A paragraph style: its paragraph members and its character members.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer |  | required |  |
| `name` | string |  | required |  |
| `paragraph` | [`ParaAttrs`](#paraattrs) |  | required |  |
| `character` | [`CharAttrs`](#charattrs) |  | required |  |

### `PixelFormat`

The layout of a pixel.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `mode` | [`ColorMode`](#colormode) |  | required |  |
| `bitDepth` | integer (≥ 8, ≤ 32, multiple of 8) |  | required | Bits per channel: 8, 16 or 32 (32 is floating point). |
| `alphaChannel` | boolean |  | required | Whether an alpha channel follows the colour channels. |

### `Point`

A point in pixels of the image.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number | pixels | required |  |
| `y` | number | pixels | required |  |

### `ProjectiveRow`

One output row of a projective map: what the point's x, y and a constant add to it.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | number |  | required | The factor of the point's x. |
| `y` | number |  | required | The factor of the point's y. |
| `constant` | number |  | required | What is added: pixels of the image in the `x` and `y` rows, a plain number in the `divisor` row. |

### `SelectiveColorInks`

Selective Color's cyan, magenta, yellow and black change for one colour range, each a ratio from -1 to 1 (1 is 100%).

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `cyan` | number | fraction | required |  |
| `magenta` | number | fraction | required |  |
| `yellow` | number | fraction | required |  |
| `black` | number | fraction | required |  |

### `ShapeData`

A shape layer's `data`.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `path` | [`VectorPath`](#vectorpath) |  | required |  |
| `fill` | [`LayerFill`](#layerfill) |  |  | Left out for no fill. |
| `stroke` | [`ShapeStroke`](#shapestroke) |  |  |  |
| `live` | [`LiveShape`](#liveshape) |  |  |  |
| `psdKept` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The shape layer's descriptor in the `.psd`, kept to write it back. |

### `ShapeStroke`

A shape layer's stroke.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `width` | number | pixels | required |  |
| `paint` | [`LayerFill`](#layerfill) |  | required |  |
| `opacity` | number | fraction | required |  |
| `align` | one of `inside`, `center`, `outside` |  | required |  |
| `cap` | one of `flat`, `round`, `square` |  | required |  |
| `join` | one of `miter`, `round`, `bevel` |  | required |  |
| `miterLimit` | number |  | required | A multiple of the width. |
| `dashes` | array of number |  | required | Dash and gap lengths; empty for a solid line. |
| `dashOffset` | number |  | required | A multiple of the width. |

### `Slice`

One slice.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer |  | required |  |
| `groupId` | integer |  | required |  |
| `origin` | one of `auto`, `layer`, `user` |  | required |  |
| `layer` | integer |  |  | The layer a layer slice follows, by its number. |
| `name` | string |  | required |  |
| `frame` | [`Frame`](#frame) |  | required |  |
| `kind` | one of `image`, `noImage`, `table` |  | required |  |
| `url` | string |  | required |  |
| `target` | string |  | required |  |
| `message` | string |  | required |  |
| `altText` | string |  | required | The image's alternative text. |
| `cellTextIsHtml` | boolean |  | required |  |
| `cellText` | string |  | required |  |
| `horizontalAlign` | integer |  | required | A no-image cell's alignment: 0 default, 1 left, 2 centre, 3 right. |
| `verticalAlign` | integer |  | required | A no-image cell's alignment: 0 default, 1 top, 2 middle, 3 bottom, 4 baseline. |
| `background` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  |  | The cell's background, an RGB colour on the 8-bit grid. |
| `outsets` | object: `top`, `left`, `bottom`, `right` |  | required | A layer slice's margins around its layer. |

`Slice.outsets` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `top` | integer | pixels | required |  |
| `left` | integer | pixels | required |  |
| `bottom` | integer | pixels | required |  |
| `right` | integer | pixels | required |  |

### `SmartData`

An object layer's `data`.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `source` | object tagged by `kind`: `embedded`, `linked` |  | required | Where the contents come from: an embedded file or a linked one. |
| `transform` | [`Affine`](#affine) |  | required | Where the contents sit on the image. |
| `editableFilters` | array of [`EditableFilter`](#editablefilter) |  | required |  |
| `psdKept` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The placed layer's block in the `.psd`, kept to write it back. |
| `filtersEnabled` | boolean |  | required |  |
| `warp` | [`Warp`](#warp) |  |  |  |
| `stackMode` | one of `entropy`, `kurtosis`, `maximum`, `mean`, `median`, `minimum`, `range`, `skewness`, `standardDeviation`, `summation`, `variance` |  |  | The statistic that combines the contents' layers, pixel by pixel. |
| `perspective` | object: `x`, `y`, `divisor` |  |  | The projective map from the contents' pixels to the image's; it overrides `transform`. |
| `filterMask` | object: `surface`, `enabled`, `linked`, `density`, `feather` |  |  | Where the filters' result shows over the unfiltered contents. |

`SmartData.source` variants:

Told apart by `kind`:
- `embedded`: `fileName`: string; `contents`: [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)
- `linked`: `path`: string

`SmartData.perspective` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `x` | [`ProjectiveRow`](#projectiverow) |  | required | x' before the division by `divisor`. |
| `y` | [`ProjectiveRow`](#projectiverow) |  | required | y' before the division by `divisor`. |
| `divisor` | [`ProjectiveRow`](#projectiverow) |  | required | x' = (x.x·x + x.y·y + x.constant) / (divisor.x·x + divisor.y·y + divisor.constant), likewise y'. |

`SmartData.filterMask` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `surface` | [`EmbeddedSurface`](#embeddedsurface) |  | required |  |
| `enabled` | boolean |  | required |  |
| `linked` | boolean |  | required |  |
| `density` | number | fraction | required |  |
| `feather` | number | pixels | required |  |

### `Subpath`

One subpath of a path.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `closed` | boolean |  | required |  |
| `knots` | array of [`Knot`](#knot) |  | required |  |
| `operation` | one of `combine`, `subtract`, `intersect`, `exclude`, `join` |  | required | How the subpath combines with the ones before it. |

### `TextData`

A type layer's `data`: all but its characters and their runs, which are its `TextBody`.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `fontFamily` | string |  | required | The first run's font family. |
| `fontSize` | number | points | required | The first run's size. |
| `color` | [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor) |  | required | The first run's colour. |
| `transform` | [`Affine`](#affine) |  | required | Where the type sits on the image. |
| `shape` | [`TextShape`](#textshape) |  | required |  |
| `orientation` | one of `horizontal`, `vertical` |  | required |  |
| `antialias` | one of `none`, `sharp`, `crisp`, `strong`, `smooth`, `windows`, `windowsLcd` |  | required |  |
| `warp` | [`TextWarp`](#textwarp) |  |  |  |
| `psdKept` | [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref) |  |  | The type layer's descriptor in the `.psd`, kept to write it back. |

### `TextShape`

Point or paragraph type.

Value: object tagged by `kind`: `point`, `box`.

Told apart by `kind`:

- `point`: no further members
- `box`: `x`: number; `y`: number; `width`: number; `height`: number

### `TextStyles`

The character and paragraph styles.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `character` | array of object: `id`, `name`, `attrs` |  | required |  |
| `paragraph` | array of [`ParagraphStyleDef`](#paragraphstyledef) |  | required |  |
| `basic` | [`ParagraphStyleDef`](#paragraphstyledef) |  | required | The basic paragraph style. |
| `psdKept` | any |  |  | The style sheets of the `.psd`, kept to write them back. |

`TextStyles.character[]` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `id` | integer |  | required |  |
| `name` | string |  | required |  |
| `attrs` | [`CharAttrs`](#charattrs) |  | required |  |

### `TextWarp`

A type layer's warp.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `style` | one of `arc`, `arcLower`, `arcUpper`, `arch`, `bulge`, `shellLower`, `shellUpper`, `flag`, `wave`, `fish`, `rise`, `fisheye` and 3 more |  | required |  |
| `bend` | number | fraction | required | -1 to 1 (1 is 100%). |
| `horizontalDistortion` | number | fraction | required | -1 to 1. |
| `verticalDistortion` | number | fraction | required | -1 to 1. |
| `orientation` | one of `horizontal`, `vertical` |  | required |  |

### `VariableDef`

A variable bound to a layer.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `name` | string |  | required |  |
| `layer` | integer |  | required | The layer, by its number. |

Told apart by `kind`:

- `visibility`: no further members
- `textReplacement`: no further members
- `pixelReplacement`: `method`: one of `fit`, `fill`, `asIs`, `conform`; `align`: one of `topLeft`, `topCenter`, `topRight`, `centerLeft`, `center`, `centerRight`, `bottomLeft`, `bottomCenter`, `bottomRight`; `clip`: boolean

### `VectorMask`

A layer's vector mask.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `path` | [`VectorPath`](#vectorpath) |  | required |  |
| `enabled` | boolean |  | required |  |
| `linked` | boolean |  | required | Whether the mask moves with the layer. |
| `density` | number | fraction | required |  |
| `feather` | number | pixels | required |  |

### `VectorPath`

A path of Bézier subpaths in pixels of the image.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `subpaths` | array of [`Subpath`](#subpath) |  | required |  |
| `fillRule` | one of `nonZero`, `evenOdd` |  | required |  |
| `inverted` | boolean |  | required | Whether the path's inside is outside it. |

### `Warp`

A warp of an object layer.

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `style` | one of `none`, `custom`, `arc`, `arcLower`, `arcUpper`, `arch`, `bulge`, `shellLower`, `shellUpper`, `flag`, `wave`, `fish` and 5 more |  | required |  |
| `bend` | number | fraction | required | -1 to 1 (1 is 100%), a preset style only. |
| `horizontalDistortion` | number | fraction | required | -1 to 1. |
| `verticalDistortion` | number | fraction | required | -1 to 1. |
| `orientation` | one of `horizontal`, `vertical` |  | required |  |
| `frame` | [`Frame`](#frame) |  | required | The box the warp is defined over. |
| `mesh` | object: `us`, `vs`, `points` |  |  | The control mesh of a custom warp. |

`Warp.mesh` members:

| Member | Value | Unit | Default | Meaning |
| --- | --- | --- | --- | --- |
| `us` | array of number |  | required | The patch boundaries across the box, from 0 to 1. |
| `vs` | array of number |  | required | The patch boundaries down the box, from 0 to 1. |
| `points` | array of [number, number] |  | required | The control points, row by row. |

## Shared types

The shared types this format stores, defined in kition-base:

- [`kdm.AssetRef`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmassetref)
- [`kdm.BlendMode`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmblendmode)
- [`kdm.Color`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcolor)
- [`kdm.CommentAnchor`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentanchor)
- [`kdm.CommentMentions`](https://github.com/KitionPkg/kition-base/blob/main/docs/platform/shared-types.md#kdmcommentmentions)

## Not yet described

The schema describes every value.

<!-- kition-format:end -->

## A minimal file

The `content.json` of a new 2 × 2 image with a white background (File › New), saved as a
`.kphoto`; a test checks that it is what the kit stores, its minted ids aside.

```json
{
  "kdm": 1,
  "kit": "kit.photo",
  "docId": "01a24c00-0000-7000-8000-000000000001",
  "schemaVersion": 1,
  "objects": {
    "image": {
      "$type": "Image",
      "width": 2,
      "height": 2,
      "dpi": 72,
      "mode": "rgb",
      "bitDepth": 8,
      "layers": [[0, "01a24c00-0000-7000-8000-000000000002"]],
      "docState": {
        "globalLight": { "angle": -120, "altitude": 30 },
        "measurement": { "scale": { "pixelLength": 1, "logicalLength": 1, "units": "pixels" }, "countGroups": [], "activeCountGroup": 0 },
        "slices": { "groupName": "", "list": [] },
        "textStyles": { "character": [], "paragraph": [], "basic": { "id": 0, "name": "Basic Paragraph", "paragraph": {}, "character": {} } },
        "variables": { "defs": [], "dataSets": [] }
      }
    },
    "01a24c00-0000-7000-8000-000000000002": {
      "$type": "Layer",
      "number": 1,
      "name": "Background",
      "kind": "raster",
      "hidden": false,
      "blend": "normal",
      "opacity": 1,
      "fillOpacity": 1,
      "clipped": false,
      "locks": { "transparentPixels": true, "pixels": false, "position": true, "artboard": false, "all": false },
      "extra": {
        "label": "none",
        "excludedChannels": 0,
        "blendIf": { "ranges": [] },
        "advanced": { "knockout": "none", "blendInterior": false, "blendClipped": true, "transparencyShapes": true, "layerMaskHidesEffects": false, "vectorMaskHidesEffects": false }
      },
      "styleSettings": { "hidden": false },
      "tiles": {
        "0,0": { "asset": "kition-asset:0854a220bb2af0f41e700e28b403844b64f467b54e6b2a22ff582f9089930927", "mime": "application/x-kition-photo-tile+zstd", "size": 546 }
      }
    }
  }
}
```

- `kdm`, `kit`, `docId`, `schemaVersion`: the KDM version, the kit, the document's id (the one
  `meta.json` names) and its minimum schema version.
- `objects`: every object by its id; `image` is the root.
- The image: its size in pixels, its resolution in pixels per inch, its mode and bit depth;
  `layers` is the layer tree, each node its parent's place (0 for the top level) and the layer's
  object id, bottom to top; `docState` holds the parts every image has (the global light, the
  measurement scale, the empty slices, the basic paragraph style and no variables).
- The layer: `number` is its tool id; its name, kind, visibility, blend mode, opacities and
  clipping are fields; `locks` keeps the background's transparency and position; `extra` holds no
  label, no excluded channel, no Blend If range and the advanced blending defaults;
  `styleSettings` an empty layer style that is on.
- `tiles`: the one tile, column 0 and row 0, as the tile codec's bytes, which a package carries as
  `assets/<sha256>` and the host keeps otherwise.

# Photo kit

The Photo kit opens, edits and checks layered images (`.psd`, `.psb`, and its own `.kphoto`). An
agent adds layers of every kind with their content and look in one call, changes them, masks them,
applies filters and adjustments to an area, transforms and restacks them, sets type, changes the
canvas, checks the image and exports a flat PNG, JPEG, TIFF or WebP.

## Make a poster or video cover

1. Create an editable image from a workspace photo with
   `photo_create {"path":"Cover.psd","source":"landscape.png","size":{"width":1920,"height":1080}}`.
2. Give `photo_run` the path, the returned revision as `basis`, `"save":true` and three steps.
   Reframe the photo for the cover with `image.reframe` and `{"aspect":"16:9"}`.
   Apply a colour grade with `image.applyLook` and `{"style":"cinematic","amount":0.8}`.
   Add type with `text.posterLayout` and `{"title":"The Crossing","subtitle":"A summer film"}`.

[`image.reframe`](/kits/photo/commands/image.reframe/) can choose the layout automatically.
Use `band` to leave a strip for type, `fullBleed` to fill the frame or `minimal` for small type near
an edge. [`image.applyLook`](/kits/photo/commands/image.applyLook/) adds editable layers.
Its styles include `cinematic`, `golden-hour`, `japanese-film`, `night-neon` and `mono`.

Revise [`text.posterLayout`](/kits/photo/commands/text.posterLayout/) using the latest revision.
Send only the changes to the title, subtitle, tagline, date or design. To enlarge the title use
`{"command":"text.posterLayout","params":{"emphasis":1.25}}`. To move it to the upper right use
`{"command":"text.posterLayout","params":{"position":"topRight"}}`.
Run `photo_check` and review the subject clearance. Use `photo_export` for a PNG or JPEG.

## Edit a short video as layers

Use a `.kphoto` project to keep all frames. Place a short clip with `layer.add` and
`{"kind":"raster","path":"clip.mp4"}`. MP4, MOV and WebM picture tracks become editable
frames. The first clip sets the timeline rate. Existing layers and new overlays composite
on each frame. The project keeps each clip's original sound.

Use `photo_export {"path":"Edit.kphoto","to":"Edit.mp4"}` to include sound from visible clips.
To replace it, set `options.sourceAudio` to false. For music or narration add
`options.audio`, for example `[{"path":"music.wav","at":0,"gain":0.3,"loop":true}]`.
Times in `at`, `offset`, `duration`, `fadeIn` and `fadeOut` are seconds. Choose even
dimensions with `options.width` and `options.height` if necessary. Reduce the source length
or canvas size if the decoded frames exceed the editable layer budget.

## Split a picture into layers

[`image.splitLayers`](/kits/photo/commands/image.splitLayers/)
`{id, subjects?: [{name?, frame, include?, exclude?}], names?}` replaces the picture's layer by a
group: a hidden Original, sky, background and foreground masks over one completed plate, one
masked layer per subject. It answers each layer's id, role and area.

<!-- extended-guide -->

<!-- agent-start -->
## Start here

One rule: a layer is named only by its id, `"layer:<n>"`, as `photo_inspect` reads it, and every
value is written the way `photo_inspect` reads it. No command uses a selection, the active layer or
the toolbox colours: a command that changes pixels takes the area as a `region` value.

1. `photo_create {"path": "Card.psd", "size": {"width": 800, "height": 600}}` for a new image (its
   white Background is `"layer:1"`), or `photo_inspect {"path"}`: the layers top first, each `id`.
2. One `photo_run` makes and changes layers. `layer.add {kind, …}` answers `{"id"}`; give the step
   `"as": "name"` and later steps write `"$name"`. Change layers with `layer.set {ids, …}`,
   `layer.setStyle`, `layer.setMask`, `layer.transform`, `layer.move`; pixels with
   `filter.apply {id, region?, filter: {kind, …}}`. Editing an image you read earlier, give its
   `revision` as `basis`.
3. `photo_check` and fix what it reports; `photo_inspect {"preview": true}` to look;
   `photo_export {"path", "format": "png", "to"}` for a flat file.

A `region` is `"all"`, `{"frame": {x, y, width, height}}`, `{"ellipse": {…}}`, `{"polygon": [[x, y],
…]}`, `{"layer": id}`, `{"subject": {}}`, `{"sky": {}}` or `{"colorRange": {"color", "fuzziness"}}`,
with `"invert": true` for the rest. Opacity and other ratios are 0..1; a colour is `{"rgb": "#RRGGBB"}`.

Make a card, then use its PNG as the picture for a separate cover.

```json
photo_create {"path": "Card.psd", "size": {"width": 800, "height": 600}}
photo_run {"path": "Card.psd", "steps": [
  {"command": "layer.add", "params": {"kind": "fill", "fill": {"gradient": {"angle": 90, "stops": [{"position": 0, "color": {"rgb": "#1d3557"}}, {"position": 1, "color": {"rgb": "#e76f51"}}]}}}, "as": "sky"},
  {"command": "layer.add", "params": {"kind": "shape", "shape": "ellipse", "frame": {"x": 300, "y": 160, "width": 200, "height": 200}, "fill": {"color": {"rgb": "#f4a261"}}}, "as": "sun"},
  {"command": "layer.setStyle", "params": {"id": "$sun", "effects": [{"kind": "outerGlow", "size": 40}]}},
  {"command": "layer.setMask", "params": {"id": "$sky", "mask": {"region": {"frame": {"x": 0, "y": 0, "width": 800, "height": 450}}, "feather": 30}}},
  {"command": "filter.apply", "params": {"id": "layer:1", "region": {"frame": {"x": 0, "y": 450, "width": 800, "height": 150}}, "filter": {"kind": "addNoise", "amount": 0.1}}},
  {"command": "layer.add", "params": {"kind": "text", "text": "Summer", "point": [60, 540], "fontSize": 72, "color": {"rgb": "#ffffff"}}},
  {"command": "layer.add", "params": {"kind": "adjustment", "adjustment": {"kind": "hueSaturation", "saturation": 0.2}, "opacity": 0.8}}
]}
photo_export {"path": "Card.psd", "format": "png", "to": "Card.png"}
photo_create {"path":"Cover.psd","source":"Card.png","size":{"width":1280,"height":720}}
photo_run {"path":"Cover.psd","save":true,"steps":[
  {"command":"image.reframe","params":{"aspect":"16:9"}},
  {"command":"image.applyLook","params":{"style":"cinematic","amount":0.8}},
  {"command":"text.posterLayout","params":{"title":"The Crossing","subtitle":"A summer film"}}
]}
photo_export {"path":"Cover.psd","format":"png","to":"Cover.png"}
```

<!-- /agent-start -->

### When something is wrong

| You see | Do |
|---|---|
| `is the editor's, not an agent's` | use the command the message names |
| `a layer is named by its id` | write the id as `photo_inspect` reads it, `"layer:3"`, not `3`, `"#1"` or a name |
| `a number from 0 to 1` | opacity and other ratios are 0..1, not percent |
| `has no member` | write the adjustment, effect or fill as `photo_inspect` reads it |
| `not a pixel layer` | `filter.apply` changes a pixel layer; above a text or shape layer add an adjustment layer |
| `conflict` | others changed the image: `photo_inspect` again and use the new `revision` |

## Tools

The kit's prefix is `photo`. Its tools are:

| Tool | Does |
|---|---|
| `photo_inspect` | The image as JSON (its size and the layers, top first), with a preview on request |
| `photo_query` | Reads objects of the image's object model by id, or by following fields from the root |
| `photo_commands` | Finds commands by keywords, each with its parameter schema |
| `photo_run` | Runs a list of command steps, then saves |
| `photo_check` | What is wrong with the image, as diagnostics |
| `photo_create` | Makes a new `.psd` image |
| `photo_export` | Writes the image to PNG, JPEG, TIFF or WebP, or the timeline to MP4 |
| `photo_draft_ready`, `photo_draft_reopen` | Asks the person to review your draft, or takes it back to edit |

Every tool takes `path`, the image's path in the workspace. With `draft: true` your edits go to
your draft of the image and leave the file as it is; only the person merges or discards a draft.
Make a `.kphoto` only when the person asks for Kition's own format.

## Layers

- Coordinates are **pixels** from the canvas's top-left corner, `x` right and `y` down.
- `photo_inspect` lists each layer as `{id, name, kind, hidden, opacity, fillOpacity, blend,
  clipped, locks, frame?, mask?, effects?, adjustment?, fill?, text?, children?}`, top first.
  `kind` is `raster` (pixels), `group`, `text`, `shape`, `fill`, `adjustment` or `smart` (an object layer,
  read only). `frame` is where its content is. A member that is not set is left out. A value reads
  as you wrote it (`opacity: 0.85` reads `0.85`), and written back it changes nothing.
- A layer keeps its id when the image is saved and opened again; `photo_query` and the receipts
  (`changes`) name it the same way.
- [`layer.add`](/kits/photo/commands/layer.add/) makes any kind, at the top, directly above
  `before`, or at the top inside the group `parent`, with `name`, `hidden`, `opacity`,
  `fillOpacity`, `blend` and `clipped` in the same call. A raster layer takes `path`, a workspace
  image file, for its pixels.
- [`layer.set`](/kits/photo/commands/layer.set/) `{ids, …}` changes those members, `locks`, an
  adjustment layer's `adjustment` and a fill layer's `fill`.
- [`layer.move`](/kits/photo/commands/layer.move/) `{ids, before?, parent?}` restacks;
  `arrange.bringForward`, `arrange.sendBackward`, `arrange.bringToFront`, `arrange.sendToBack`
  `{ids}` move one step or to an end; `arrange.group`, `arrange.ungroup`, `edit.duplicate`,
  `edit.delete`, `layer.merge` take `ids`.
- [`layer.transform`](/kits/photo/commands/layer.transform/) `{ids, dx?, dy?, rotation?, scale?,
  flip?}` moves, turns, scales or mirrors each layer about its frame's centre; for one layer,
  `{ids: [id], frame}` puts its content in that box and `{ids: [id], quad}` moves its corners.
  `arrange.align {ids, horizontal, vertical}` and `arrange.distribute {ids, axis}` line layers up.

## Pixels, adjustments and styles

- [`filter.apply`](/kits/photo/commands/filter.apply/) `{id, region?, filter: {kind, …}}` changes a
  pixel layer's pixels by one filter (`gaussianBlur`, `addNoise`, `unsharpMask`, …) or adjustment
  (`levels`, `curves`, `hueSaturation`, …). Its description lists every kind with its settings.
  [`edit.fill`](/kits/photo/commands/edit.fill/) paints one colour, and
  [`layer.clear`](/kits/photo/commands/layer.clear/) clears pixels.
- An adjustment that stays editable is an adjustment layer: `layer.add {kind: "adjustment",
  adjustment: {kind, …}}`, the same `{kind, …}` value `filter.apply` takes and `photo_inspect` reads,
  with ratios 0..1. A member left out keeps the neutral value.
- [`layer.setStyle`](/kits/photo/commands/layer.setStyle/) `{id, effects}` writes a layer's whole
  list of effects (`dropShadow`, `stroke`, `outerGlow`, …), each `{kind, hidden?, blend?, opacity?,
  …}` as `photo_inspect` reads it.
- [`layer.setMask`](/kits/photo/commands/layer.setMask/) `{id, mask: {region, density?, feather?,
  enabled?, linked?}}` shows the layer only inside `region`; `mask: null` removes the mask.

## Type and the canvas

- A text layer: `layer.add {kind: "text", text, point | frame, fontFamily?, fontSize?, …}`, sizes in
  points. [`text.edit`](/kits/photo/commands/text.edit/) `{id, text}` or `{id, start, end, text}`
  changes the words; [`text.setStyle`](/kits/photo/commands/text.setStyle/) `{id, start?, end?, …}`
  their style.
- `image.canvasSize`, `image.imageSize`, `image.crop {frame}`, `image.trim` and
  `image.rotate {angle?, flip?}` change the whole image.

## Recipes

- [`layer.removeBackground`](/kits/photo/commands/layer.removeBackground/) `{id}` masks out a
  layer's background.

## Comments

- [`comment.list`](/kits/photo/commands/comment.list/) reads the threads, oldest first: each
  `{id: "thread:…", anchor: {point: {x, y}, ids, area?, quote?, label?}, resolved, comments:
  [{id: "comment:…", author, name?, body, created}]}`, a layer in `ids` as `"layer:<n>"`. A person's
  thread may be on a part of the image (`area: {x, y, width, height}`, a selection's bounds) or on
  a type layer's words (`quote`); the point of a thread on a layer keeps its place on the layer
  as the layer moves.
- [`comment.add`](/kits/photo/commands/comment.add/) `{anchor: {point: {x, y}, ids?, label?}, body}`
  starts a thread and answers `{id: "thread:…"}`; `comment.reply {id: "thread:…", body}` answers
  `{id: "comment:…"}`; `comment.edit {id: "comment:…", body}` changes your own comment;
  `comment.resolve {id: "thread:…"}` resolves a thread you have dealt with;
  `comment.move {id: "thread:…", anchor}` puts it elsewhere; `comment.delete {id}` takes a comment or
  a thread away. A comment is written as you, now, under the name Kition knows you by.

## What an agent does not do

The person's editor keeps the selection, the active layer, the toolbox colours, brushes and the
other painting and retouching tools, saved selections and channels, paths and vector masks,
editable filters on object layers, layer comps, slices, artboards, video layers, colour modes and
profiles, moving and deleting comment threads, and its libraries of presets. `photo_commands`
lists what an agent runs; a command of the person's is refused with the command to use instead.

## Checks

`photo_check` lists what is wrong with the image. Each diagnostic has a stable `code`, a `severity`
(`error`, `warning` or `info`), a `message`, a `target` and, for some, a `fix`: a command step to
run as it is. Act on the code, not on the message. A `fix` is a suggestion: run it only when it is
what the person asked for. Every code the kit reports is on the [checks page](/kits/photo/checks/).

- `photo.missing-object-source` (error): an object layer linked to a missing file shows nothing.
  Embedding or relinking needs the person's file.
- `photo.off-canvas` (warning): a layer moved entirely outside the canvas.
- `photo.empty-layer` (info): a layer with no pixels. Fill it, or delete it with the diagnostic's
  `fix` ([`edit.delete`](/kits/photo/commands/edit.delete/) `{ids}`).
- `photo.hidden-layer` (info): a layer saved but not shown. Its `fix` is
  [`layer.set`](/kits/photo/commands/layer.set/) `{ids, hidden: false}`; show it only when the person wants
  it visible.
- `photo.font-substituted` (info): a font that isn't installed here is drawn with a substitute; the
  file keeps the font name. The same code names characters that no available font can draw (with
  their code points): they show as a box, so pick a font that has them or change the text.
- `photo.text-low-contrast` (warning) flags lettering that blends into the rendered backdrop.
- `photo.text-over-subject` and `photo.text-subject-gap` (warnings) flag poster lettering that
  covers the estimated subject or leaves less than 4% of the shorter canvas edge as clearance.
- `photo.text-outside-safe-area` and `photo.text-clipped` (warnings) distinguish lettering
  inside the canvas margin from glyphs that extend past the canvas.
- `photo.upscaled-photo` (warning) flags a photo enlarged beyond 1.5 times its source resolution.
  `photo.severe-poster-crop` (warning) flags a poster crop that discards much of the source frame.
- `photo.hard-edged-scrim` (warning) flags a visible, hard-edged rectangular backdrop behind type;
  a panel with an edge of its own (rounded corners, a stroke, a shadow or another edge effect) is not one.
- `photo.short-title-wrapped`, `photo.insufficient-title-growth` and `photo.weak-title-hierarchy`
  (warnings) flag a short title split across lines, a title below its requested growth target,
  and a title smaller than 1.5 times the largest supporting type, respectively.
- `photo.split-matte-halo` (warning) flags a subject layer of a layer split whose edge carries the
  background's colour; `photo.split-matte-uncertain` (warning) one that is half transparent over
  much of its matte. Split again with `include`/`exclude` points on that edge.
- `photo.split-fill-seam` (warning) flags a visible seam around the background a split completed
  behind its subjects. Retouch it, or keep the subjects over it.
- `photo.not-kept` (warning): the image and its PSD do not hold the same. The message says which:
  something in the file could not be read, so a save over the file is refused, or the image holds
  something a PSD has no place for (a movie, a timeline), so a save goes without it. Save it as a
  `.kphoto`, which keeps everything.

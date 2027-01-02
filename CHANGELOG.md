# Changelog

## Unreleased

## 0.2.2027010117

- Shapes copied into another image are drawn on its canvas, in its bit depth. On a larger canvas, a shape
  could be cut off or invisible until it moved.
- The editor's notice that a PSD does not keep everything puts what it tells of together by kind: it names up to five
  layers of a kind and says how many more there are, so that a timeline is in it, however many layers have a movie.
  A long notice scrolls, and so do the details of an error; the newest is in view.
- Image Size keeps the centre of a gradient at the same fraction of the image. Enlarging the image could
  push the centre of a gradient outside it.
- Changed contents of object layers are saved into their layers when they close, from the innermost out, whatever the
  order of the tabs; a change of any frame of a video is one. Contents with only another selection, or with groups
  folded, leave their layer as it is: a linked one stays linked, as it does when automation saved them to its file, a
  .kphoto, .psd or .psb. When some changes cannot be saved, because the layer is locked, was deleted, was given
  another source or is linked to a file that cannot be read now, or its document is closed or closes too, Close, Close
  Others, Split Channels and Merge Channels close and change nothing, and the error names the document and says why
  and what to do. Contents close without their layer while a .kphoto file that has all of them is there: their own,
  saved with `doc.save` in automation, or a copy when the layer is gone, has another source or is linked to a file
  that cannot be read. Contents of a linked layer stay open too when automation saved them as another file, a PSD, or
  closed the contents of an object in them that it saved so while they had no unsaved change of their own, and nothing
  changed since: until they are saved as a .kphoto file, and the layer stays linked, or into the layer, which embeds
  them. Before closing or Save Contents puts contents into their layer, the objects in them that came with a PSD, or
  whose source file is gone, are drawn again. When one does not look the same then, for example because its file is
  missing or a filter is not supported, nothing changes and the error names the layer. Rasterize it, or put the file
  back, and they are saved.
- After Image Size, editing the endpoint of a line keeps its resized thickness. It used to jump back to the
  thickness the line had before it was resized.
- In any color mode but Multichannel, the editor and `photo_check` also tell when a layer of a PSD has more than one
  outer glow, inner glow, bevel, satin or pattern overlay, of which the file holds at most one each, and when its first
  outer or inner glow is made of a pattern, which the file does not hold. Of such effects that only the Last Document
  State has, they say that neither the PSD nor the file of a Kition Image keeps them there. Both name up to five
  layers for each effect and count the rest. In the check each of these is one finding: movies, the timeline and the
  others keep their places. The `warnings` of `doc.save` in automation say what a PSD does not keep, too.
- Layer Mask from Transparency includes pixels outside the canvas. Applying the mask used to erase them.
- Applying a feathered layer mask keeps its soft edge. It used to turn sharp.
- In any color mode but Multichannel, the editor and `photo_check` also tell of a polygon or a star in a PSD that the
  file itself does not hold its number of sides. In the check that is one finding too, however many there are.
- A gradient on a shape's stroke turns and flips with the image, even after the shape moves.
- The editor's notice that a PSD does not keep everything names the effects of each layer, and tells layers of one name
  apart: it comes again when another of them gets something the file does not keep.
- Duplicating the Background together with other layers now unlocks its copy, so the copies can move together.

## 0.2.2026123007

- New keyboard shortcuts given with a reset, one of them for a command there is not, are refused and leave the
  shortcuts as they were; they were cleared.
- A new character style asked for with a paragraph's attribute, such as an alignment, is refused; it was made
  without it.
- The description of Trim says that it measures the whole image, whatever is selected.
- Images whose object layers link each other open, each with the picture of the other in it. An object that comes
  upon itself again is left out there.
- What a host does with the comments of an image with more than a hundred nested groups stays when you undo,
  as in every other image, also when the groups were nested after it.

## 0.2.2026122913

- Changes since 0.2.2026122801.

## 0.2.2026122821

- A dialog whose preview could not begin, because someone else edits the layer, keeps the preview off. It came
  back when a slider moved.

## 0.2.2026122801

- An agent moves a comment thread to another place and deletes a comment, by the same rules as the
  person it works for: one who may only comment takes back their own comments alone. A comment is named
  by its own id, `comment:…`, in every command. A place in the image is `{"x": …, "y": …}`, its one form.
- A change made while a save is on its way is still unsaved after it, also in an image that keeps no KDM state.
- A PSD that is read again after another program wrote it keeps the replies to its comments.
- An undo that comes back to what the file holds leaves nothing to save, and neither does an agent's
  step that failed.
- What a host changes in an image is no step of the person's Undo, and undoing the steps before it
  keeps it.
- An agent gets the file of a large movie. An export over 48 MB never ended.
- A font of the computer is offered and found by each of its names, also the one in another language.
- An object layer may link to a file above the image's folder (`../assets/logo.png`), and an agent may
  place one: the host follows it as far as the workspace. What leaves the workspace is refused as before
  and reads as a missing file.
- A save leaves nothing out of your file without saying so. A PSD that could not be read whole (a
  damaged channel or mask), or whose colour mode is edited as another (Bitmap, Indexed Color,
  Duotone), is not saved over, under no spelling of its name: the editor says at the open what was not
  read, and your work saves as a Kition Image, or with Save As as a copy beside the file. What a PSD has
  no place for (a movie, a timeline, data sets, some editable filters) is told once, beside Save as
  Kition Image, and to an agent by `photo_check` as `photo.not-kept`; the rest is saved.
- Save As, Export as PSD and Save as Kition Image tell what the format of that copy leaves out, before
  the copy is written.
- While some of an image's pixels have not loaded, an edit over them, an export and a copy that has to
  hold them are refused, and the editor says that they are missing. They were taken for empty pixels.
  Your own file is still saved: the save waits a moment for the pixels on their way, then says once how
  many are missing. A `.kphoto`, which names its pixels and holds none, is written after the host keeps
  every one the editor has.
- A `.kphoto` that carries its own pixels still does after it is opened with its stored history and
  saved.
- An object layer whose linked file is gone keeps its picture when the PSD is opened again and saved.
  Save as Kition Image, which cannot keep that picture, says so and names the layer.
- In the browser, a canvas or an export too large to be written is refused before it is made. Canvas
  Size, Image Size, New, Crop and artboards made it, and the save failed afterwards. Image Size counts
  what a layer or a mask has off the canvas too, and an artboard the canvas has no room to grow to is
  refused, not left where nothing shows it.
- Save As writes the format its name says, a PSB as a PSB and a Kition Image as a Kition Image, with the
  text still being typed in it. File › Open… opens the file picked wherever the open image is.
- Cmd+V pastes the editor's own copy only when the clipboard still holds it. Another picture of the
  same size pasted that copy in its place.
- Image Size scales the masks of editable filters with the image, Canvas Size and Crop move them, and a
  Crop that deletes the cropped pixels crops them.
- An agent's region without a pixel of the canvas is refused; it changed the whole layer. Layers an
  agent moves in one call move once each, linked ones and those of a group too, and a hidden or a locked
  one among them stops the call before anything moves. The layer you are on and the mask you look at
  stay as they are.
- A call or a command of several steps that fails partway leaves no change, and your older steps to undo
  and to redo stay. An agent's call over several layers of the image open in the editor is one step to
  undo; it was one for each layer.
- The twelve families the Type tool offers beside the kit's own (Arimo, Carlito, Bricolage Grotesque,
  Lora, Tinos, Caladea, Cousine, Ma Shan Zheng, Shippori Mincho, BIZ UDMincho, BIZ UDPGothic and Noto Sans
  Arabic) are drawn everywhere an image is: by an agent and `kition-photo` too, and at once in an editor.
  Only the editor's page had them, and an image drawn elsewhere showed another font. `text.fonts` lists
  them, and Arabic in a font without it is drawn in Noto Sans Arabic instead of boxes.
- Type is drawn in the fonts installed on the computer, when the program that hosts Photo lends them.
  Photo asked for none, so type in Microsoft YaHei, Times New Roman or another font it does not bring was
  drawn in Inter. The font lists offer them too.
- A new layer is named in the language of the editor: 颜色填充 1 instead of Color Fill 1. The Background
  and Layer 0 are shown in it too, and keep the names other programs know them by in the file. The
  commands that make a layer take its `name`.
- In an image edited with others, a step of the program that hosts Photo runs in the form the kit's tools
  list. The leases dropped that form, and the step was refused or read as the editor's own.
- A Crop or a Trim that deletes the cropped pixels crops the masks of raster layers, and channels, too. They
  kept what lay past the new canvas, which a larger canvas showed again and Image Size could find no room
  for. Type, a shape, a fill, an adjustment or an object layer stays whole past the canvas, and so does its
  mask: moved in later, it shows what it showed.
- A Crop with a turned frame, and Image Rotation › Arbitrary, turn the masks that are not linked to their
  layer with the image. They stayed as they lay.
- A stack mode (Layer › Object Layers) of many large photos no longer runs out of memory in the browser: the
  photos are combined a band at a time.
- The effect of a layer in a group that has effects of its own, a wide stroke say, is drawn to its end. It
  could stop at a straight edge in a large image.
- Save as Kition Image names an object layer whose source file is damaged or ends early, as it does one
  whose file is gone, and one that holds such an object. A look at the first bytes took it for good, and
  the layer opened empty or as half a picture.
- The mask of an object layer's filters is read when a PSD keeps it in another bit depth than the image. It
  was taken for a damaged one, and the filters covered the whole layer.
- Image Size, Canvas Size and Fit Image refuse a width or height that rounds to no pixel, and leave the
  picture as it is. `0` or a negative number was taken as 1: the picture became one pixel, was saved, and
  the answer said it had worked.
- A layer whose effects are moved to another layer no longer reads as one with hidden effects.
- A script that plays an action stops where the action stopped, and says so. It went on with its next
  commands and answered that all had worked.

## 0.2.2026122601

- The editor reads Droid Sans Fallback, Smiley Sans, Noto Sans SC and NanumGothic when type needs them.
  It read all four, 16 MB, before any image opened. An image without Chinese, Japanese or Korean type
  now reads none of them.

## 0.2.8

- What an agent's step with `basis` depends on is answered alike whether the image is open in an editor
  or not. The editor's page named the layers of some answers by the editor's own numbers, and answered
  for a comment in the editor's form.
- A comment on a layer of a PSD is still on that layer in the next session. A PSD's note holds a
  text at a point, so the comment came back on the whole image, its replies as paragraphs of one
  comment, open again when it was resolved. Its layers, area, quoted words, label, replies and
  whether it is resolved now come back from the comments part beside the file, which names a layer
  by its number (`layers` in the anchors `comment.list` answers the editor). A note changed in
  another program is read as the file has it.
- View › Proof Colors, the rows of View › Proof Setup, Gamut Warning and 32-bit Preview Options
  change what the canvas shows. They were switched on, and the picture stayed as it was. The file,
  an export and an agent's preview stay as they were.
- Edit › Transform › Warp and Layer › Object Layers › Warp open a dialog with the style, its bend
  and distortions, previewed on the canvas; Rename Layer asks for the name. They failed for want of
  a value. Select › Refine Selection… and its button in the selection tools' bar open the dialog of
  `select.edgeRefine`, whose name is now Refine Selection.
- Perspective Warp, Pin Warp, the rows that split a warp's grid and New Shape Layer are no longer in
  the menus: they need places set on the canvas, and failed or changed nothing. The commands stay,
  and the shape tools draw a shape.
- Korean type without a chosen Korean font is drawn in NanumGothic. It showed as boxes until a person
  picked that font.
- `kit.json` claims conformance level `agent-ready`: `file.render` answers `scale` as one number
  (`0.5`; was `[0.5, 0.5]`), the form a preview's answer has. `mapping` still gives each axis.
- A gradient's colour stops are stored as `{position, color}`, a gradient map's too, and its
  opacity stops as `{position, opacity}`. A shape stroke's `cap` is `flat`, `round` or `square`:
  stored, in `shape.add` and `shape.edit`, and in what they answer. The earlier `offset` and
  `butt` are not read.
- A diagnostic of `photo_check` names its layer in `target.objectId` (`layer:<n>`), beside `path`,
  and `file.render` takes that id.
- A `.kphoto` whose `content.json` holds a host's snapshot (the content with its `version`) is
  refused as `damaged`; it was taken for the file's content.
- A `photo_run` that fails after a change puts the editor state back on the image it opens again: the
  answer no longer ends with "could not be put back".
- What a refused command names instead is a thing to use, or "nothing" with the reason, and only
  commands an agent is offered.
- `photo_commands` lists a command that names its layers as it runs: `edit.delete`, `edit.fill` and
  `layer.removeBackground` were listed as disabled while no layer was selected, and the `ids`, `id`,
  `text`, `fill` or `frame` a call is refused without as optional. `text.edit` no longer shows the
  end of a sentence as what it returns.
- `photo.hard-edged-scrim` leaves alone a panel that draws its own edge (rounded corners, a stroke, or
  a shadow, glow, bevel or stroke effect): a designed card was reported, and the fix hid it.
- `photo_check` and `photo_inspect` list a stored value the schema does not allow as the warning
  `photo.invalid-value`, with its object, what is stored and what is expected; the file still opens
  and saves the same bytes. A tool call with an argument the tool does not have is refused.

## 0.2.7

- Comments keep the people they mention (`Comment.mentions`, `kdm.CommentMentions`):
  `comment.add`, `comment.reply` and `comment.edit` take `mentions`, checked against the body, an
  edit replaces them, and `comment.list` gives them back. A PSD note holds only the text.
- One comment permission rule by the person's role (KitCommon CM-C12): the editor sets the role
  (`setCommentRole`); one who may edit deletes and moves any comment or thread, a commenter only
  their own, one who may only view nothing. `comment.delete` and `comment.move` take `author`.
- The engine takes in the comments part the host stored (`reconcileComments`): a PSD's or
  `.kphoto`'s part only gives back the user ids the file cannot hold.
- The layer ids extra's description speaks of the KDM state, not a replica; the comment flow test
  opens the development host with `?kdm-state=1`.

## 0.2.6

- Stored members, command parameters and readouts use the shared vocabulary's names: the image's
  and a pixel format's bit depth is `bitDepth`, the integer 8, 16 or 32 (`file.new`,
  `file.presets.save`, `file.automate.contactSheetII`, `file.automate.mergeToHdrPro` and
  `file.inspect` too); a pixel format's alpha channel is `alphaChannel`; Lock Transparent Pixels is
  `locks.transparentPixels` (and `layer.lockLayers`); manual kerning is `manualKerning`; a
  paragraph style's members are `paragraph` and `character`.
- `arrange.align` takes `horizontal` (left, center, right) and `vertical` (top, center, bottom),
  one or both, in one step.
- `select.colorRange`'s `fuzziness` for a tone range is a ratio of the tonal scale, 0 to 1.
- `file.print`'s paper size is millimetres: a name or `{width, height}`, read back the same way.

## 0.2.5

- Changes since 0.2.4.

## 0.2.4

- Changes since 0.2.3.

## 0.2.3

- Comment navigation resolves the current anchor and cycles through open threads with a surviving location.
- The manifest declares KHP 202612. The document format is unchanged.
- Activate a comment with Enter or a double-click to find its pixel at the current zoom.

## 0.2.2

- The editor uses Kition SDK 0.2.2. Agents use the same commands and data types in the editor and in headless sessions.

## 0.2.0

- Version 0.2.0: Kition's vocabulary unification is an incompatible change, so every Kition
  package moves from 0.1.x to 0.2.0 together. Protocol and format versions stay 1.

- The `.kphoto` is the Kition document file every kit writes (kition-sdk `KitModel` M25 to M27,
  through `kition-container`): `mimetype` (`application/vnd.kition.photo+zip`), `meta.json`
  (`kition.photo`, `kit.photo`, the document id) and `content.json`, the image's replica content,
  so every saved image names its document and its objects. The file holds no bytes: tiles and
  other data are asset references the host keeps; a package carries their bytes as
  `assets/<sha256>` entries, and the headless kit, an object layer's embedded contents and the
  samples are packages. `manifest.json`, the `tiles/` and `blobs/` entries, the folder form, the
  incremental writer and the format crate's autosaver are gone, and a file of the earlier form no
  longer opens. A type style that makes leading, the language or the PostScript name automatic
  over its basis holds `{"kind":"auto"}`; a gradient's stops are stored as `{offset, color}` and
  `{offset, opacity}`; `inspect` answers a layer's blend mode by its stored word (`multiply`).

- Stored values follow the value rules every kit shares (kition-sdk `KitModel` M28, M29): the
  image's content writes lower camel case names and words (`fillOpacity`, `"passThrough"`,
  `"rgb"`, `"u8"`), names the shape of a value of several shapes by `kind` (an adjustment, an
  effect, a fill, an object layer's source), writes no `null`, keeps what only a `.psd` needs as
  `psdKept`, `psdBlocksKept`, `psdResourcesKept` and `psdGlobalBlocksKept`, and holds no byte
  array. `text.info`, a type style's attributes, a layer style's `fx` snapshot, `inspect`'s
  `adjustment` and a warp answer the same form; a variable is `{name, layer, kind, …}` in
  `image.variables.define` too, and the `docState` lease scopes are `globalLight`, `textStyles`,
  `workPath` and `clippingPath`.

- Notes are comments: the image's comment threads are the shared `CommentThread` and `Comment`,
  each at a point of the image (on the image or about layers). The frame's comments button and
  panel list them, the Note tool's click starts one there, and a pin on the canvas marks each open
  thread. A PSD's notes open as threads and threads are saved as its notes (a thread's replies as
  paragraphs of its note); the ids and the first comment's author come back with the file. The
  `note.*` commands are `comment.list`, `comment.add`, `comment.reply`, `comment.edit`,
  `comment.resolve`, `comment.move` and `comment.delete`; File › Import › Notes… is
  `file.import.comments`. A person who may only comment comments on a read-only image. The view
  state no longer keeps open notes.
- The editor follows the shared frame: an edit saves itself (not in a read-only image); every
  menu row has an icon and a menu's submenus differ; tools that looked alike on the rail (the
  healing tools, the type tools, Polygonal Lasso and Polygon, Sharpen and Triangle) each have
  their own icon; File › New… is New Image…, and File's colour lookup table and path exports are
  rows of their own beside the one Export ▸; Classic keeps the Layer and Filter ribbons at 1280 px
  (submenus are drop-down buttons) and draws Undo once; the status bar no longer shows open and
  render times.
- Co-editing: every command that changes the image takes the leases it needs or is refused with
  why; a new or deleted layer no longer holds its sibling layers; a drag and a dialog confirm their
  leases before they write; the document state's parts (slices, text styles, the work path, …)
  are each their own register and their own lease.
- An image's tiles and kept parts are assets the host keeps (`kition-asset:` references): a
  change, a live batch and a snapshot carry references, never pixel bytes; the editor keeps new
  tiles in the host's store and reads the ones it lacks from there.
- A tile or kept part is stored as the shared asset reference, `{"asset": "kition-asset:<sha256>",
  "mime", "size"}`, without a second copy of the hash; the engine's list of new assets answers the
  same form.
- A PSD keeps the document's identity in a private block, so a PSD sent away and brought back
  is the same document.
- A new image is a `.kphoto`. With a PSD open, File › Save as Kition Image… writes a `.kphoto`
  beside it and goes on in it; with a `.kphoto` open, File › Export as PSD… writes a PSD. Layer,
  channel and Navigator thumbnails refresh when a collaborator's tiles arrive.
- The kept view is the camera plus collapsed groups, open notes and the playhead, written a second
  after the view rests; it no longer keeps the selection. An auto-named type layer's name follows
  its text for everyone typing in it.

## 0.1.1

- A PSD changed on disk without an embedded Kition bundle is reread.

## 0.1.0

First public version.

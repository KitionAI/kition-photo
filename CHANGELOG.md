# Changelog

## Unreleased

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

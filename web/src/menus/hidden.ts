import type { MenuRow } from '@kition/sdk/editor'

const HOST_FILE = 'The host opens, saves, and closes documents.'
const HOST_OPENS = 'The host opens documents.'

/**
 * Commands a browser editor never shows, with the reason each is hidden: the host's own file
 * commands, those that need a local file system or OS integration (an audit of the menus, and the
 * rows the web engine refuses, which `parity/check.test.mjs` finds), and those that open more
 * documents in the engine (menu rows and panel buttons alike).
 */
const HIDDEN: Readonly<Record<string, string>> = {
  'file.new': HOST_FILE,
  'file.open': HOST_FILE,
  'file.close': HOST_FILE,
  'file.closeAll': HOST_FILE,
  'file.closeOthers': HOST_FILE,
  'file.save': HOST_FILE,
  'file.saveAs': HOST_FILE,
  'file.exit': HOST_FILE,
  'file.revert': 'The host reverts a document to its saved copy.',
  'file.saveCopy': 'Writes a second file to a local folder.',
  'file.openAs': 'Opens a local file in a chosen format.',
  'file.placeLinked': 'Links a local file that stays on disk.',
  'file.scripts.browse': 'Runs a script from a local file.',
  'file.import.videoFramesToLayers': 'Imports frames from a local video file.',
  'file.import.comments': 'Imports comments from a local file.',
  'file.import.variableDataSets': 'Imports data sets from a local file.',
  'file.import.wiaSupport': 'Imports from a scanner or camera through the operating system.',
  'file.export.renderVideo': 'Renders a video file to a local folder.',
  'file.export.dataSetsAsFiles': 'Writes one file per data set to a local folder.',
  'file.export.layersToFiles': 'Writes one file per layer to a local folder.',
  'file.export.layerCompsToFiles': 'Writes one file per layer comp to a local folder.',
  'file.export.artboardsToFiles': 'Writes one file per artboard to a local folder.',
  'file.revealInFinder': 'Shows the file in the operating system file manager.',
  'layer.objectLayers.revealInFinder': 'Shows the linked file in the operating system file manager.',
  'layer.objectLayers.relinkToFile': 'Links an object layer to a local file.',
  'layer.videoLayers.newVideoLayerFromFile': 'Makes a video layer from a local video file.',
  'edit.presets.migratePresets': 'Reads presets from a local installation.',
  'plugin.install': 'Installs a plug-in from a local file.',
  'edit.preferences.historyLog': 'Writes a history log to a local file; the editor keeps no log.',
  // Engine commands the web engine refuses: they read or write local files.
  'file.scripts.imageProcessor': 'Converts files from a local folder into another.',
  'file.scripts.loadFilesIntoStack': 'Stacks files read from a local folder.',
  'file.scripts.statistics': 'Stacks files read from a local folder.',
  'file.export.artboardsToPdf': 'Writes a PDF to a local folder.',
  'file.print': 'Prints through the operating system.',
  'file.printOneCopy': 'Prints through the operating system.',
  'file.package': 'Copies the linked files into a local folder.',
  // A layer alone is exported by File › Export… with its Selected Layer scope (`file.export` with `ids`).
  'layer.quickExportAsPng': 'File › Export… exports the selected layer (its Selected Layer scope).',
  'layer.exportAs': 'File › Export… exports the selected layer (its Selected Layer scope).',
  // Commands that open more documents in the engine: the editor shows one, which the host opened.
  'file.newFromClipboard': HOST_OPENS,
  'file.automate.cropAndStraightenPhotos': 'Opens a new document per photo it finds; the host opens documents.',
  'file.automate.photomerge': 'Merges files from local folders, or several open documents, into a new document.',
  'file.automate.mergeToHdrPro': 'Merges files from local folders, or several open documents, into a new document.',
  // The History panel's "Create new document from current state" button.
  'history.newDocument': 'Opens a history state as a new document in the engine; the host opens documents.',
}

const AUTOMATE = 'file.automate.'
/** File > Automate runs batches over local folders (or opens documents, listed above), except these two, which edit the open image. */
const AUTOMATE_KEPT = new Set(['file.automate.fitImage', 'file.automate.conditionalModeChange'])

/** Why a browser editor hides `command`, or null when it shows it. */
export function hiddenReason(command: string): string | null {
  if (HIDDEN[command]) return HIDDEN[command]
  if (command.startsWith(AUTOMATE) && !AUTOMATE_KEPT.has(command)) return 'Runs over files in local folders.'
  return null
}

/** Whether a catalog row is never shown on the web. */
export function isHiddenOnWeb(row: MenuRow) {
  return hiddenReason(row.command) != null
}

const PREFERENCES = 'The preferences pages are not built yet: the row would only add an empty history step.'
const CUT = 'Needs a window of its own, cut for the launch.'
const SCREEN = 'The host shows the editor; it has no screen modes of its own.'
const ASPECT = "The canvas shows square pixels; the engine keeps no pixel aspect ratio to correct."
const PROOF = 'Soft-proofing to this profile is not in the web engine.'
const NO_ARTBOARDS = 'There are no artboards in Kition Photo yet.'
const NOT_DRAWN = 'The canvas does not draw these yet (guides, grid, pixel grid, smart guides, selection edges, target path and layer edges are drawn).'
const VARIABLES = 'Variables need a data-set editor, not built yet; without one the engine refuses the row.'
const MEASUREMENT = 'Measurement needs the Measurement Log panel, cut for the launch.'
const PLANES = 'Needs its planes drawn on the canvas, not built yet; without them the engine refuses the row.'
const PINS = 'Needs its pins set on the canvas, not built yet; without them the row changes nothing.'
const WARP_GRID = "Splits the grid of the warp under way: Warp's options bar and the canvas's right-click menu do it, where the grid is seen."

/**
 * Rows a browser could run but the editor does not show yet, with why: a dialog-less run
 * would apply defaults or fail with the engine's English error, and nothing useful can be asked
 * for them yet. Unlike `HIDDEN`, these rows stay `todo` in the parity
 * status: they come back when their dialog or panel is built. (Splitting a warp is there, on the
 * canvas, where the grid is seen; the menu has nothing to split.)
 */
const NOT_BUILT: Readonly<Record<string, string>> = {
  ...Object.fromEntries(
    ['integrations', 'interface', 'workspace', 'tools', 'fileHandling', 'export', 'performance', 'scratchDisks', 'cursors', 'transparencyAndGamut', 'unitsAndRulers', 'guidesGridAndSlices', 'plugIns', 'type', 'enhancedControls', 'rawDefaults'].map((page) => [`edit.preferences.${page}`, PREFERENCES]),
  ),
  'file.export.exportPreferences': PREFERENCES,
  'edit.search': 'There is no search window (Cmd+K is Preferences): Select › Find Layers finds a layer, Editor Commands a command.',
  'edit.keyboardShortcuts': 'The keyboard shortcut editor is not built yet (Help › Keyboard Shortcuts lists them).',
  'edit.menus': 'The menu editor is not built yet; Customize hides and shows rows.',
  'edit.toolbar': 'The toolbar editor is not built yet; Customize hides and shows tools.',
  'edit.presets.presetManager': 'The preset manager is not built yet.',
  'edit.presets.exportImportPresets': 'The preset manager is not built yet.',
  'file.generate.imageAssets': 'Writes files beside the document when it is saved, which the host does not let the engine do.',
  'image.analysis.recordMeasurements': MEASUREMENT,
  'file.export.saveForWebLegacy': 'Writes files to a local folder; exporting through the host is not built yet.',
  'file.scripts.scriptEventsManager': 'Scripts run from local files, which a browser editor cannot.',
  'image.variables.define': VARIABLES,
  'image.variables.dataSets': VARIABLES,
  'image.applyDataSet': VARIABLES,
  // Rows whose values are places in the picture: only tools on the canvas could ask for them.
  'edit.perspectiveWarp': PLANES,
  'layer.objectLayers.perspectiveWarp': PLANES,
  'edit.pinWarp': PINS,
  'layer.objectLayers.pinWarp': PINS,
  'edit.transform.splitWarpHorizontally': WARP_GRID,
  'edit.transform.splitWarpVertically': WARP_GRID,
  'edit.transform.splitWarpCrosswise': WARP_GRID,
  'edit.transform.removeWarpSplit': WARP_GRID,
  'shape.add': 'Needs the box the shape goes in: the shape tools draw it on the canvas.',
  'image.analysis.setMeasurementScale': MEASUREMENT,
  'image.analysis.selectDataPoints': MEASUREMENT,
  'image.analysis.placeScaleMarker': MEASUREMENT,
  'filter.filterGallery': CUT,
  'filter.vanishingPoint': CUT,
  'filter.liquify': CUT,
  'filter.rawDevelop': CUT,
  'filter.distort.displace': 'Needs a displacement map file, which the editor cannot pick yet; the engine refuses it without one.',
  // View rows with nothing behind them (the rest of View works).
  'view.proofSetup.custom': PROOF,
  'view.proofSetup.workingCmyk': PROOF,
  'view.proofSetup.internetStandardRgb': PROOF,
  'view.proofSetup.monitorRgb': PROOF,
  ...Object.fromEntries(['custom', 'square', 'd1DvNtsc', 'd1DvPal', 'd1DvNtscWidescreen', 'hdv1080', 'd1DvPalWidescreen', 'dvcproHd1080', 'anamorphic2To1'].map((name) => [`view.pixelAspectRatio.${name}`, ASPECT])),
  'view.pixelAspectRatioCorrection': ASPECT,
  'view.fitArtboardOnScreen': NO_ARTBOARDS,
  'view.show.artboardGuides': NO_ARTBOARDS,
  'view.show.canvasGuides': "Without artboards every guide is the canvas's: View › Show › Guides shows them.",
  'view.flipHorizontal': "The shared canvas cannot mirror the view; Image › Image Rotation › Flip Canvas Horizontal flips the image itself.",
  'view.screenMode.standard': SCREEN,
  'view.screenMode.fullScreenWithMenuBar': SCREEN,
  'view.screenMode.fullScreen': SCREEN,
  'view.show.count': NOT_DRAWN,
  'view.show.slices': NOT_DRAWN,
  'view.show.notes': NOT_DRAWN,
  'view.show.brushPreview': NOT_DRAWN,
  'view.show.mesh': NOT_DRAWN,
  'view.show.editPins': NOT_DRAWN,
  'view.show.showExtrasOptions': 'The extras options dialog is not built yet; View › Show turns each extra on and off.',
  'view.snapTo.slices': 'Slices are not drawn on the canvas yet, so nothing snaps to them.',
  'view.patternPreview': 'Pattern Preview is not in the web engine.',
  'view.pixelArtPreview': 'Pixel Art Preview is not in the web engine.',
  // "…" rows whose values the generic dialog cannot ask (a file, a JSON map): without a dialog of their own they would run bare.
  'layer.objectLayers.editContents': "The engine opens the contents in place of this image, and saving would write them over its file; a tab of their own that writes back is not built yet.",
  'layer.objectLayers.replaceContents': 'Needs a file picker for the new contents, not built yet.',
  'layer.objectLayers.exportContents': 'Writes the contents to a local file; exporting through the host is not built yet.',
  'layer.objectLayers.convertToLinked': 'Links the contents to a local file, which a browser editor cannot.',
  'layer.videoLayers.replaceFootage': 'Video layers need the Timeline, cut for the launch.',
  'layer.videoLayers.interpretFootage': 'Video layers need the Timeline, cut for the launch.',
  'text.resolveMissingFonts': 'Needs a font-mapping dialog, not built yet.',
  'layer.layerContentOptions': "Needs the fill layer's own dialog, not built yet; Properties edits a fill layer meanwhile.",
  'image.trap': 'Needs a trap-width dialog, not built yet.',
  'layer.new.artboardFromGroup': 'Needs the artboard dialog, not built yet.',
  // Window rows of panels Kition Photo does not have,
  // left out so that nothing greyed out promises a panel. They come back with their panel.
  ...Object.fromEntries(
    [
      ['actions', 'Actions are cut for the launch.'],
      ['characterStyles', 'Type styles are cut for the launch.'],
      ['paragraphStyles', 'Type styles are cut for the launch.'],
      ['cloneSource', 'The Clone Source panel is not built; the Clone Stamp takes its source with Alt+click.'],
      ['glyphs', 'Glyphs are cut for the launch.'],
      ['gradients', 'The Gradients panel is a tab beside Color; its Window row is not drawn yet.'],
      ['layerComps', 'Layer comps are cut for the launch.'],
      ['measurementLog', MEASUREMENT],
      ['modifierKeys', 'The Modifier Keys panel is for touch screens, which the editor does not target yet.'],
      ['notes', 'The Notes panel is not built yet.'],
      ['patterns', 'The Patterns panel is a tab beside Color; its Window row is not drawn yet.'],
      ['shapes', 'The Shapes panel is not built yet.'],
      ['styles', 'The Styles panel (saved layer styles) is not built yet.'],
      ['timeline', 'The Timeline is cut for the launch.'],
      ['toolPresets', 'Tool presets are not built yet.'],
    ].map(([panel, why]) => [`window.panel.${panel}`, why]),
  ),
}

/** Whole submenus with nothing behind any of their rows, which stood grey for good: by the start of their commands' names. */
const NOT_BUILT_GROUPS: readonly (readonly [string, string])[] = [
  ['window.arrange.', 'The editor shows one image; the host keeps its tabs and windows.'],
  ['window.workspace.', 'Named workspaces are not built yet; the panels stay where a person put them.'],
  ['type.fontPreviewSize.', 'The font list has one size.'],
  ['type.languageOptions.', 'The text engine picks the features of a script by itself.'],
  ['type.panels.glyphs', 'Glyphs are cut for the launch.'],
  ['type.panels.characterStyles', 'Type styles are cut for the launch.'],
  ['type.panels.paragraphStyles', 'Type styles are cut for the launch.'],
]

/**
 * Upstream rows a Kition row of its own stands for, with why, so a row the engine lacks is not
 * drawn twice. (Edit › Free Transform is a takeover in place: `kitMenus.ts`.)
 */
const KIT_OWN: Readonly<Record<string, string>> = {
  // Floating windows of Kition's own (the dock's groups are upstream's).
  'window.panel.brushSettings': "Kition's own Window › Brush Settings row (F5) opens the Brush Settings window.",
  'window.panel.brushes': "Kition's own Window › Brushes row opens the Brushes window.",
  // The File menu's shared Export… row (KitCommon CM-S1) opens the one export dialog, which keeps the last values.
  'file.export.exportAs': "The File menu's Export… row (Cmd+Alt+Shift+W) opens the export dialog.",
  'file.export.quickExportAsPng': "The File menu's Export… row opens the export dialog, which keeps the last values.",

}

/** Why the menus leave out `command` for a Kition row of its own, or null. */
export function kitOwnReason(command: string): string | null {
  return KIT_OWN[command] ?? null
}

/** Why the menus leave out `command` until its dialog or panel is built, or null. */
export function notBuiltReason(command: string): string | null {
  return NOT_BUILT[command] ?? NOT_BUILT_GROUPS.find(([start]) => command.startsWith(start))?.[1] ?? null
}

/** Whether the menus leave out `command`: never shown on the web, or not built yet. */
export function isHiddenCommand(command: string) {
  return hiddenReason(command) != null || notBuiltReason(command) != null || kitOwnReason(command) != null
}

/** Whether the menus leave out a catalog row (`catalogTabs`'s `hidden`): never shown on the web, or not built yet. */
export function isHiddenInMenus(row: MenuRow) {
  return isHiddenCommand(row.command)
}

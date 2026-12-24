// Imports carry `.ts` so `node --test` loads this module as it is.
import { isHiddenCommand } from '../menus/hidden.ts'

/**
 * Which dialog a command opens: a menu row whose label ends in "…"
 * asks before it runs. Pure, so the rules are tested without a browser.
 */

/** The purpose-built dialogs, and `params`, the generic one drawn from a command's parameters. */
export type DialogKind = 'levels' | 'curves' | 'adjustment' | 'hueSaturation' | 'brightnessContrast' | 'colorBalance' | 'imageSize' | 'canvasSize' | 'fill' | 'stroke' | 'preferences' | 'layerStyle' | 'place' | 'frame' | 'colorRange' | 'spelling' | 'findText' | 'params'

/** Commands with a dialog whatever their label; the adjustments' rows that make an adjustment layer share the adjustment's. */
export const PURPOSE_BUILT: Readonly<Record<string, DialogKind>> = {
  'image.adjustments.levels': 'levels',
  'layer.newAdjustmentLayer.levels': 'levels',
  'image.adjustments.curves': 'curves',
  'layer.newAdjustmentLayer.curves': 'curves',
  'image.adjustments.hueSaturation': 'hueSaturation',
  'layer.newAdjustmentLayer.hueSaturation': 'hueSaturation',
  'image.adjustments.brightnessContrast': 'brightnessContrast',
  'layer.newAdjustmentLayer.brightnessContrast': 'brightnessContrast',
  'image.adjustments.colorBalance': 'colorBalance',
  'layer.newAdjustmentLayer.colorBalance': 'colorBalance',
  ...Object.fromEntries(['channelMixer', 'gradientMap', 'selectiveColor'].flatMap((kind) => [`image.adjustments.${kind}`, `layer.newAdjustmentLayer.${kind}`]).map((id) => [id, 'adjustment' as const])),
  'image.imageSize': 'imageSize',
  'image.canvasSize': 'canvasSize',
  'edit.fill': 'fill',
  'edit.stroke': 'stroke',
  'select.colorRange': 'colorRange',
  'edit.checkSpelling': 'spelling',
  'edit.findAndReplaceText': 'findText',
  // Rows upstream labels without "…" that the engine refuses without a value: the generic dialog asks for it.
  'edit.transform.warp': 'params',
  'layer.objectLayers.warp': 'params',
  'layer.renameLayer': 'params',
  // At its defaults (100 %) it only leaves an empty history step.
  'edit.smartScale': 'params',
  // Preferences › General: the editor's own settings.
  'edit.preferences.general': 'preferences',
  // Layer › Layer Style's rows and the fx menu: the Layer Style dialog, on that effect.
  // File › Place Embedded…: the host's file picker, then the file placed.
  'file.placeEmbedded': 'place',
  ...Object.fromEntries(['blendingOptions', 'dropShadow', 'innerShadow', 'outerGlow', 'innerGlow', 'bevelEmboss', 'satin', 'colorOverlay', 'gradientOverlay', 'patternOverlay', 'stroke'].map((kind) => [`layer.layerStyle.${kind}`, 'layerStyle' as const])),
}

/**
 * Commands whose dialog is the editor frame's (KitCommon), `frame`: run without parameters,
 * Export… opens the shared export dialog and Properties… the properties dialog.
 */
export const FRAME_DIALOGS: ReadonlySet<string> = new Set(['file.export', 'file.properties'])

/** A command as the routing reads it: its id, its title ("Gaussian Blur…"), and whether it has a parameter a person can set. */
export type RoutedCommand = { id: string; title: string; asks: boolean }

/**
 * The dialog `command` opens instead of running, or null when it runs at once: a purpose-built
 * dialog, else the generic one for a "…" command with something to ask. A "…" command with nothing
 * to ask (Layer from Background, New Adjustment Layer › Invert) runs, as it has no defaults to
 * apply; the menus leave out the rows with nothing behind them (`menus/hidden.ts`).
 */
export function dialogFor(command: RoutedCommand): DialogKind | null {
  if (isHiddenCommand(command.id)) return null
  if (FRAME_DIALOGS.has(command.id)) return 'frame'
  const own = PURPOSE_BUILT[command.id]
  if (own) return own
  return isEllipsis(command.title) && command.asks ? 'params' : null
}

/** Whether a label ends in "…" (or three dots), the mark of a row that asks first. */
export function isEllipsis(label: string) {
  return /(…|\.\.\.)\s*$/.test(label)
}

/** A label without its trailing "…", for a dialog's title. */
export function withoutEllipsis(label: string) {
  return label.replace(/\s*(…|\.\.\.)\s*$/, '')
}

/**
 * Whether a dialog previews its command on the canvas while it is open: filters, adjustments
 * (destructive or as a new adjustment layer), layer styles, Fade, matting, warps, Apply Image and
 * the colour profile rows, as upstream's schema dialogs do. Sizing, naming and selection rows do not.
 */
export function previews(id: string) {
  if (id.startsWith('filter.') || id.startsWith('image.adjustments.') || id.startsWith('layer.newAdjustmentLayer.') || id.startsWith('layer.newFillLayer.')) return true
  if (id.startsWith('layer.layerStyle.') && id !== 'layer.layerStyle.globalLight') return true
  return ['edit.fade', 'layer.matting.defringe', 'layer.matting.colorDecontaminate', 'edit.assignProfile', 'edit.convertToProfile', 'text.warpText', 'edit.transform.warp', 'layer.objectLayers.warp', 'edit.smartScale', 'image.applyImage'].includes(id)
}

/** Whether `command` with `params` makes a document of its own: its dialog runs it in a second engine (`otherDocument.ts`), never over the open one. */
export function makesDocument(command: string, params: Readonly<Record<string, unknown>>) {
  return command === 'image.duplicate' || (command === 'image.calculations' && params.result === 'newDocument')
}

import type { PhotoInfo } from '../photo'

/**
 * The mask target (upstream's `mask_target`, `with_mask_target`): after a click on a layer mask's
 * thumbnail, painting, fills, pastes, filters, and adjustments edit the active layer's mask
 * instead of its pixels, whichever way they run (canvas tools, menus, keys, dialogs). The engine
 * routes a command to the mask when its params say `"target": "mask"` and names the commands that
 * follow a target (its `maskTargetCommands` extra); the editor adds the target to those.
 */

/** Whether the mask target applies: the active layer has a mask, and the Channels panel targets the composite outside Quick Mask (an alpha channel or the Quick Mask keeps its own target). */
export function maskTargetApplies(on: boolean, info: PhotoInfo | null) {
  const active = info?.layers.find((layer) => layer.id === info.activeLayer)
  return on && Boolean(active?.hasMask) && (info?.channels?.target.kind ?? 'composite') === 'composite' && !info?.channels?.quickMask
}

/** What the person picked for a layer: its mask (true) or its pixels. */
export type MaskChoice = { layer: number; mask: boolean }

/**
 * Whether the active layer's mask is the target: what the person picked for that layer, else its
 * mask when that is all there is to paint (an adjustment or fill layer has no pixels).
 */
export function maskTargeted(choice: MaskChoice | null, info: PhotoInfo | null) {
  const active = info?.layers.find((layer) => layer.id === info.activeLayer)
  if (!active) return false
  return choice && choice.layer === active.id ? choice.mask : active.kind === 'Adjustment' || active.kind === 'Fill'
}

/** The layers that have a mask, by id (`maskAdded`). */
export function maskedLayers(info: PhotoInfo | null): ReadonlyMap<number, boolean> {
  return new Map((info?.layers ?? []).flatMap((layer) => (layer.id === undefined ? [] : [[layer.id, layer.hasMask] as const])))
}

/** The active layer when it was there without a mask (`before`) and has one now: a mask just made is what gets painted next. */
export function maskAdded(before: ReadonlyMap<number, boolean>, info: PhotoInfo | null): number | null {
  const active = info?.layers.find((layer) => layer.id === info.activeLayer)
  return active?.id !== undefined && active.hasMask && before.get(active.id) === false ? active.id : null
}

/** Commands that turn the selection into the mask of a layer. */
const SELECTION_TO_MASK = /^(?:layer\.(?:layerMask\.(?:reveal|hide)Selection|newAdjustmentLayer\.\w+|newFillLayer\.\w+)|gradient\.fill\.add|(?:gradient|pattern)\.presets\.apply)$/

/**
 * Whether the selection is used up by `command`: it became the mask, and left on it would keep the
 * brush from the mask's own edges. The engine keeps the selection (a script may go on with it), so
 * the editor drops it in the same step. A command given its own region or layer leaves it alone.
 */
export function usesUpSelection(command: string, params: Record<string, unknown>) {
  return SELECTION_TO_MASK.test(command) && params.region === undefined
}

/** Whether a paint lands on the active layer's own pixels: not on its mask, an alpha channel, or the Quick Mask. */
export function paintsLayer(info: PhotoInfo | null, maskTarget: boolean) {
  return !maskTarget && !info?.channels?.quickMask && info?.channels?.target.kind !== 'alpha'
}

/** `params` aimed at the active layer's mask while it is the target; unchanged otherwise, for a command that does not follow the target, or when they name a target. */
export function withMaskTarget(command: string, params: Record<string, unknown>, follows: ReadonlySet<string>, targeted: boolean): Record<string, unknown> {
  return targeted && params.target === undefined && follows.has(command) ? { ...params, target: 'mask' } : params
}

/** The engine's answer: the commands that follow the target, and those that cannot run aimed at the mask now. */
export type MaskTargetCommands = { follows: string[]; disabled: string[] }

/** The disabled commands while the mask is the target: the engine's own, but for the commands that follow the target, which run aimed at the mask. */
export function disabledWithMaskTarget(disabled: readonly string[], aimed: MaskTargetCommands): string[] {
  const follows = new Set(aimed.follows)
  return [...disabled.filter((command) => !follows.has(command)), ...aimed.disabled]
}

/**
 * What a press of the Move tool takes hold of, and what a frame drawn from an empty place selects.
 * Pure, so `moveChoice.test.mjs` tests it without a browser.
 */
import type { Box } from '../../guides/snap'
import type { PhotoLayer } from '../../photo'

/** A layer as the Move tool sees it; the list is in the Layers panel's order, a group right above its contents. */
export type MoveLayer = {
  id: number
  kind: string
  depth: number
  /** The layer's content, in document pixels; null when it draws nothing. */
  bounds: Box | null
  /** Its position may not move (the Background, a position or full lock). */
  locked: boolean
  visible: boolean
  selected: boolean
}

const seen = new WeakMap<readonly PhotoLayer[], MoveLayer[]>()

/** The editor's layers as the Move tool sees them (the same list for the same layers: a drag asks on every move). */
export function moveLayers(layers: readonly PhotoLayer[]): readonly MoveLayer[] {
  let known = seen.get(layers)
  if (!known) {
    known = layers.flatMap(({ id, kind, depth, bounds, background, locks, visible, selected }) =>
      id == null ? [] : [{ id, kind, depth, bounds: bounds ? { x0: bounds[0], y0: bounds[1], x1: bounds[0] + bounds[2], y1: bounds[1] + bounds[3] } : null, locked: background || locks.position || locks.all, visible, selected }],
    )
    seen.set(layers, known)
  }
  return known
}

/**
 * What a press does with Auto-Select, `under` being the layer it picks there: `keep` the selected
 * layers (it is one of them), `select` it first, or draw a `frame` that selects the layers it
 * touches (nothing there, or something that may not move).
 */
export function pressTakes(layers: readonly MoveLayer[], under: number | null): 'keep' | 'select' | 'frame' {
  const layer = layers.find((item) => item.id === under)
  if (!layer || layer.locked) return 'frame'
  return layer.selected ? 'keep' : 'select'
}

const touches = (a: Box, b: Box) => a.x0 < b.x1 && b.x0 < a.x1 && a.y0 < b.y1 && b.y0 < a.y1

/** The layers `frame` touches, top first: those shown that may move, or (`target` group) the outermost groups around them. */
export function layersInFrame(layers: readonly MoveLayer[], frame: Box, target: 'layer' | 'group' = 'layer'): number[] {
  const found: number[] = []
  // The groups around the layer at hand, outermost first.
  const around: MoveLayer[] = []
  for (const layer of layers) {
    around.length = layer.depth
    const held = around.some((group) => group.locked || !group.visible)
    if (layer.kind === 'Group') around[layer.depth] = layer
    else if (!held && !layer.locked && layer.visible && layer.bounds && touches(layer.bounds, frame)) {
      const id = target === 'group' ? (around[0] ?? layer).id : layer.id
      if (!found.includes(id)) found.push(id)
    }
  }
  return found
}

/** The selected layers with everything in them, which move together. */
export function movingLayers(layers: readonly MoveLayer[]): MoveLayer[] {
  const moving: MoveLayer[] = []
  let within: number | null = null
  for (const layer of layers) {
    if (within !== null && layer.depth <= within) within = null
    if (layer.selected && within === null) within = layer.depth
    if (within !== null) moving.push(layer)
  }
  return moving
}

/** The smallest box around `boxes`, or null when none has one. */
export function boxAround(boxes: readonly (Box | null)[]): Box | null {
  const drawn = boxes.filter((box): box is Box => box != null && box.x1 > box.x0 && box.y1 > box.y0)
  if (!drawn.length) return null
  return { x0: Math.min(...drawn.map((box) => box.x0)), y0: Math.min(...drawn.map((box) => box.y0)), x1: Math.max(...drawn.map((box) => box.x1)), y1: Math.max(...drawn.map((box) => box.y1)) }
}

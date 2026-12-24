/** The part of a brush the canvas changes by hand: its diameter in document pixels and its hardness in percent (null: the tool has none). */
export type BrushTip = { size: number; hardness: number | null }

const SIZE = [1, 5000] as const
/** Screen pixels up or down that take the hardness from 0 to 100 %. */
const HARDNESS_TRAVEL = 200

/** The brush after a drag of `dx` document pixels to the right (the edge follows the pointer) and `down` screen pixels (down is harder). */
export function resizedBrush(tip: BrushTip, dx: number, down: number): BrushTip {
  const size = Math.min(SIZE[1], Math.max(SIZE[0], Math.round(tip.size + 2 * dx)))
  return { size, hardness: tip.hardness == null ? null : Math.min(100, Math.max(0, Math.round(tip.hardness + (down / HARDNESS_TRAVEL) * 100))) }
}

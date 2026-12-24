import type { PhotoToolId } from '../tools/catalog'
import type { ToolOptions } from '../tools/options'
import type { MeasureView } from '../measure/marks'
import type { CanvasGradient } from '../gradient/onCanvas'
import type { Live } from '../panels/live'
import type { Interpolation } from '../tools/canvas'
import type { TransformNumbers } from '../tools/canvas/geometry'
import type { BoxWarp, SplitKind, WarpStyle } from '../tools/canvas/warp'

/** What every tool's options bar gets: the tool, its options and how to change them, and the editor state some bars show or act on. */
export type BarProps = {
  tool: PhotoToolId
  o: ToolOptions
  set: (patch: Partial<ToolOptions>) => void
  foreground: string
  background: string
  setForeground: (hex: string) => void
  setBackground: (hex: string) => void
  /** The active layer: its id and kind (`Pixel`, `Type`, `Shape`…). */
  layer: { id: number | undefined; kind: string } | null
  /** The Crop tool's proposed area: whether there is one, and its commit and cancel. */
  crop: { proposed: boolean; commit: () => void; cancel: () => void; straightening: boolean; straighten: () => void }
  /**
   * A draft keeps the Type bar until submission finishes; its commit/cancel actions are only available before submission.
   * `layer`: the type layer edited on the canvas, whose selected range the bar styles; null with none.
   */
  text: { editing: boolean; submitting: boolean; layer: number | null; commit: () => void; cancel: () => void }
  /** Whether the Clone Stamp's and Healing Brush's source is set. */
  cloneSourceSet: boolean
  /** The view: the whole image on screen, the image filling the canvas, or 100 %. */
  view: { fit: () => void; fill: () => void; actual: () => void }
  /** The Brush Settings window, and whether it is open. */
  brushSettings?: { open: boolean; toggle: () => void }
  /** The painting symmetry the document has on (`vertical`…, `path`), or null. */
  symmetry?: string | null
  /** What the measuring tools show on the canvas: the bar reads the chosen slice from it. */
  measures?: Live<MeasureView>
  /** The selected gradient fill layer's gradient, which the Gradient tool's bar shows and edits; null: the tool's own. */
  gradient?: CanvasGradient | null
  /** Whether there is a work path, which the Pen's bar turns into a selection, a mask or a shape. */
  workPath?: boolean
  /** Free Transform's open box, or null. */
  transform?: TransformBar | null
  /** Opens the brush preset picker under a point (the brush chip's). */
  brushPicker?: (at: { x: number; y: number }) => void
}

/** Free Transform's open box as its bar shows and changes it. */
export type TransformBar = {
  /** Its reference point, W and H in %, and the angle. */
  fields: TransformNumbers
  set: (patch: Partial<TransformNumbers>) => void
  /** W and H change together. */
  linked: boolean
  link: (on: boolean) => void
  interpolation: Interpolation
  setInterpolation: (value: Interpolation) => void
  /** The grid while Warp is on. */
  warp: BoxWarp | null
  /** Whether the layer can be warped (type and shapes only once rasterized). */
  canWarp: boolean
  /** The box is the selection's outline (Select › Transform Selection), not a layer's. */
  outline: boolean
  switchWarp: () => void
  setStyle: (style: WarpStyle) => void
  setNumbers: (patch: { bend?: number; horizontal?: number; vertical?: number; upright?: boolean }) => void
  setGrid: (size: string) => void
  armSplit: (kind: SplitKind | null) => void
  commit: () => void
  cancel: () => void
  /** Gives the keyboard back to the canvas (after a field took Enter or Escape). */
  release: () => void
}

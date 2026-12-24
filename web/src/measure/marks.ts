import { hexOf } from '../engineColor.ts'

/**
 * What the measuring tools keep in the document and the canvas shows while one of them is chosen:
 * the Ruler's line (and its second arm, which measures an angle), the Count tool's numbered marks
 * and the slices. Pure, so `marks.test.mjs` tests the hits and the readouts.
 */
export type Pt = [number, number]
export type RulerLine = { start: Pt; end: Pt; protractor?: Pt }
export type CountGroup = { name: string; color: string; markerSize: number; labelSize: number; hidden: boolean; points: Pt[] }
export type SliceFrame = { x: number; y: number; width: number; height: number }
/** A slice: its number, who made it, where it is, and the texts Slice Options opens with. */
export type SliceMark = { number: number; origin: 'auto' | 'layer' | 'user'; frame: SliceFrame; texts: Record<string, string> }

const SLICE_TEXTS = ['name', 'kind', 'url', 'target', 'message', 'altText', 'cellText'] as const

export type MeasureView = {
  ruler: RulerLine | null
  counts: readonly CountGroup[]
  slices: readonly SliceMark[]
  /** The number of the slice the Slice Select tool has chosen, or null. */
  chosen: number | null
  /** The slices the image is cut into between a person's own are not shown (Hide Auto Slices). */
  autoHidden: boolean
}

export const NO_MEASURES: MeasureView = { ruler: null, counts: [], slices: [], chosen: null, autoHidden: false }

const isPoint = (value: unknown): value is Pt => Array.isArray(value) && value.length >= 2 && value.slice(0, 2).every((n) => typeof n === 'number' && Number.isFinite(n))

/** The ruler as `image.analysis.rulerTool` answers it, or null without one. */
export function rulerOf(answer: unknown): RulerLine | null {
  const ruler = (answer as { ruler?: { start?: unknown; end?: unknown; protractor?: unknown } } | null)?.ruler
  if (!ruler || !isPoint(ruler.start) || !isPoint(ruler.end)) return null
  return { start: ruler.start, end: ruler.end, ...(isPoint(ruler.protractor) ? { protractor: ruler.protractor } : {}) }
}

/** The count groups as `image.analysis.countTool` answers them. */
export function countsOf(answer: unknown): CountGroup[] {
  const groups = (answer as { groups?: Record<string, unknown>[] } | null)?.groups
  return (Array.isArray(groups) ? groups : []).map((group) => ({
    name: String(group.name ?? ''),
    color: hexOf(group.color) ?? '#ff0000',
    markerSize: Number(group.markerSize) || 2,
    labelSize: Number(group.labelSize) || 12,
    hidden: group.hidden === true,
    points: (Array.isArray(group.points) ? group.points : []).filter(isPoint),
  }))
}

/** The slices as `slice.list` answers them. */
export function slicesOf(answer: unknown): SliceMark[] {
  const slices = (answer as { slices?: (SliceMark & Record<string, unknown>)[] } | null)?.slices
  return (Array.isArray(slices) ? slices : []).map((slice) => ({
    number: slice.number,
    origin: slice.origin,
    frame: slice.frame,
    texts: Object.fromEntries(SLICE_TEXTS.flatMap((key) => (typeof slice[key] === 'string' ? [[key, slice[key]]] : []))),
  }))
}

const near = (a: Pt, b: Pt, reach: number) => Math.hypot(a[0] - b[0], a[1] - b[1]) <= reach

/** The part of the ruler within `reach` of `p`: an end, the angle's arm, the line itself, or null. */
export function rulerPart(ruler: RulerLine, p: Pt, reach: number): 'start' | 'end' | 'protractor' | 'line' | null {
  if (ruler.protractor && near(ruler.protractor, p, reach)) return 'protractor'
  if (near(ruler.end, p, reach)) return 'end'
  if (near(ruler.start, p, reach)) return 'start'
  const [ax, ay] = ruler.start
  const dx = ruler.end[0] - ax
  const dy = ruler.end[1] - ay
  const length = dx * dx + dy * dy
  if (!length) return null
  const along = ((p[0] - ax) * dx + (p[1] - ay) * dy) / length
  return along >= 0 && along <= 1 && near([ax + dx * along, ay + dy * along], p, reach) ? 'line' : null
}

/** The ruler with its `part` dragged to `p` (a new line drags its `end`), or the whole line moved by (`dx`, `dy`). */
export function dragRuler(ruler: RulerLine, part: 'start' | 'end' | 'protractor' | 'line', p: Pt, dx: number, dy: number): RulerLine {
  if (part !== 'line') return { ...ruler, [part]: p }
  const move = ([x, y]: Pt): Pt => [x + dx, y + dy]
  return { start: move(ruler.start), end: move(ruler.end), ...(ruler.protractor ? { protractor: move(ruler.protractor) } : {}) }
}

/** The length of the ruler's line in pixels and its angle in degrees: from the horizontal, clockwise on screen, or with a second arm the angle between the two (0 to 180). */
export function rulerReading({ start, end, protractor }: RulerLine): { length: number; angle: number } {
  const dx = end[0] - start[0]
  const dy = end[1] - start[1]
  const length = Math.hypot(dx, dy)
  const own = (Math.atan2(dy, dx) * 180) / Math.PI
  if (!protractor) return { length, angle: own }
  const other = (Math.atan2(protractor[1] - start[1], protractor[0] - start[0]) * 180) / Math.PI
  const between = Math.abs(own - other)
  return { length, angle: between > 180 ? 360 - between : between }
}

/** The count mark within `reach` of `p`, the nearest one of the groups shown, or null. */
export function countAt(groups: readonly CountGroup[], p: Pt, reach: number): { group: number; index: number } | null {
  let best: { group: number; index: number } | null = null
  let nearest = reach
  groups.forEach((group, g) => {
    if (group.hidden) return
    group.points.forEach((point, index) => {
      const distance = Math.hypot(point[0] - p[0], point[1] - p[1])
      if (distance > nearest) return
      nearest = distance
      best = { group: g, index }
    })
  })
  return best
}

/** The slice under `p`: one a person drew before the automatic ones between them. */
export function sliceAt(slices: readonly SliceMark[], p: Pt): SliceMark | null {
  const under = slices.filter(({ frame: { x, y, width, height } }) => p[0] >= x && p[0] < x + width && p[1] >= y && p[1] < y + height)
  return under.find((slice) => slice.origin === 'user') ?? under[0] ?? null
}

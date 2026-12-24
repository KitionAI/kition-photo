import { snap45, type Point } from '../tools/canvas/geometry.ts'
import { MIDPOINT_MIN, addColorStop, fromEngine, resolveColor, type EngineGradient, type GradientDraft, type OpacityStop } from './gradient.ts'

/**
 * A gradient fill layer's gradient as the Gradient tool shows and changes it on the canvas: a line
 * from the start to the end with its colour stops along it and a midpoint between each two. Pure,
 * so `node --test` checks it; each change is one `gradient.fill.set` or `gradient.fill.stop`.
 */
export type CanvasGradient = {
  layer: number
  style: string
  from: Point
  to: Point
  reverse: boolean
  dither: boolean
  /** The colour stops in the order of their places (0 to 1), as `#rrggbb`. */
  stops: { at: number; color: string }[]
  /** Where each pair of stops mixes half and half, as a part of the way between them. */
  midpoints: number[]
  /** The opacity stops, in percent; none when the gradient is opaque. */
  opacity: OpacityStop[]
}

/** What a press on the gradient takes: an end, a stop, a midpoint, or the line at a place (0 to 1). */
export type GradientGrab = { part: 'from' } | { part: 'to' } | { part: 'stop' | 'midpoint'; index: number } | { part: 'line'; at: number }

/** How near (screen pixels) a press must be, and how far a stop is dragged off the line to delete it. */
const REACH = 8
const TEAR_OFF = 36

/** The engine's `gradient.fill.get` as the canvas shows it, or null when the layer holds no gradient. */
export function canvasGradient(answer: unknown): CanvasGradient | null {
  const fill = answer as (EngineGradient & { layer: number; style: string; from: [number, number]; to: [number, number]; reverse: boolean; dither: boolean }) | null
  if (!fill || !Array.isArray(fill.stops) || !Array.isArray(fill.from) || !Array.isArray(fill.to)) return null
  const draft = fromEngine(fill)
  return {
    layer: fill.layer,
    style: fill.style,
    from: { x: fill.from[0], y: fill.from[1] },
    to: { x: fill.to[0], y: fill.to[1] },
    reverse: fill.reverse,
    dither: fill.dither,
    stops: draft.stops.map((stop) => ({ at: stop.at, color: resolveColor(stop.color, '#000000', '#ffffff') })),
    midpoints: draft.midpoints,
    opacity: draft.opacity,
  }
}

/** The gradient as the gradient editor and the bar's swatch take it. */
export const draftOf = (gradient: CanvasGradient): GradientDraft => ({ stops: gradient.stops, midpoints: gradient.midpoints, opacity: gradient.opacity })

/** The gradient with a stop added at `at`, of the colour it has there (what the engine's `add` does). */
export function withStop(gradient: CanvasGradient, at: number): CanvasGradient {
  const { draft } = addColorStop(draftOf(gradient), at, '#000000', '#ffffff')
  return { ...gradient, stops: [...draft.stops].sort((a, b) => a.at - b.at), midpoints: draft.midpoints }
}

/** A place of the gradient (0 to 1) as a part of the way along the line, and the other way round: a reversed gradient runs from its end. */
const along = (gradient: CanvasGradient, at: number) => (gradient.reverse ? 1 - at : at)

/** Where a place of the gradient (0 to 1) is on the canvas. */
export function gradientPoint(gradient: CanvasGradient, at: number): Point {
  const u = along(gradient, at)
  return { x: gradient.from.x + (gradient.to.x - gradient.from.x) * u, y: gradient.from.y + (gradient.to.y - gradient.from.y) * u }
}

/** Where the midpoint after stop `index` is (0 to 1), or null between two stops at one place. */
export function midpointAt(gradient: CanvasGradient, index: number): number | null {
  const a = gradient.stops[index]?.at, b = gradient.stops[index + 1]?.at
  if (a === undefined || b === undefined || b - a <= 1e-4) return null
  return a + (b - a) * (gradient.midpoints[index] ?? 0.5)
}

/** The nearest part of the way along `a`–`b` to `p`, and how far off the line `p` is. */
function onLine(a: Point, b: Point, p: Point): { u: number; off: number } {
  const dx = b.x - a.x, dy = b.y - a.y
  const length = dx * dx + dy * dy
  const u = length > 0 ? Math.min(1, Math.max(0, ((p.x - a.x) * dx + (p.y - a.y) * dy) / length)) : 0
  return { u, off: Math.hypot(a.x + dx * u - p.x, a.y + dy * u - p.y) }
}

/** What screen point `p` takes of the gradient, its ends first; null away from it. */
export function gradientGrab(gradient: CanvasGradient, toScreen: (x: number, y: number) => Point, p: Point): GradientGrab | null {
  const shown = (at: Point) => toScreen(at.x, at.y)
  const near = (at: Point) => Math.hypot(shown(at).x - p.x, shown(at).y - p.y) <= REACH
  if (near(gradient.to)) return { part: 'to' }
  if (near(gradient.from)) return { part: 'from' }
  const stop = gradient.stops.findIndex((item) => near(gradientPoint(gradient, item.at)))
  if (stop >= 0) return { part: 'stop', index: stop }
  for (let index = 0; index + 1 < gradient.stops.length; index += 1) {
    const at = midpointAt(gradient, index)
    if (at !== null && near(gradientPoint(gradient, at))) return { part: 'midpoint', index }
  }
  const { u, off } = onLine(shown(gradient.from), shown(gradient.to), p)
  return off <= REACH ? { part: 'line', at: along(gradient, u) } : null
}

/** One change of the gradient: the engine's command for it, and the gradient after it. */
export type GradientEdit = { command: 'gradient.fill.set' | 'gradient.fill.stop'; params: Record<string, unknown>; after: CanvasGradient; /** What stays in the hand; null once a stop is torn off. */ grab: GradientGrab | null }

const pair = (p: Point) => [p.x, p.y]

/** The gradient after `grab` is dragged from `down` to `p` (document points) at `zoom`; Shift holds an end to 45° steps. */
export function dragGradient(gradient: CanvasGradient, grab: GradientGrab, down: Point, p: Point, zoom: number, shift: boolean): GradientEdit | null {
  const { layer } = gradient
  const set = (from: Point, to: Point): GradientEdit => ({ command: 'gradient.fill.set', params: { layer, from: pair(from), to: pair(to) }, after: { ...gradient, from, to }, grab })
  if (grab.part === 'from') return set(shift ? snap45(gradient.to, p) : p, gradient.to)
  if (grab.part === 'to') return set(gradient.from, shift ? snap45(gradient.from, p) : p)
  if (grab.part === 'line') {
    const moved = (at: Point) => ({ x: at.x + p.x - down.x, y: at.y + p.y - down.y })
    return set(moved(gradient.from), moved(gradient.to))
  }
  const { u, off } = onLine(gradient.from, gradient.to, p)
  const at = along(gradient, u)
  const { index } = grab
  if (grab.part === 'stop') {
    const rest = gradient.stops.filter((_, item) => item !== index)
    if (off * zoom > TEAR_OFF && gradient.stops.length > 2)
      return { command: 'gradient.fill.stop', params: { layer, action: 'delete', index }, after: { ...gradient, stops: rest, midpoints: rest.slice(1).map(() => 0.5) }, grab: null }
    const moved = { ...gradient.stops[index], at }
    const stops = [...rest, moved].sort((a, b) => a.at - b.at)
    return { command: 'gradient.fill.stop', params: { layer, action: 'move', index, location: at }, after: { ...gradient, stops }, grab: { part: 'stop', index: stops.indexOf(moved) } }
  }
  const a = gradient.stops[index]?.at, b = gradient.stops[index + 1]?.at
  if (a === undefined || b === undefined || b - a <= 1e-4) return null
  const location = Math.min(1 - MIDPOINT_MIN, Math.max(MIDPOINT_MIN, (at - a) / (b - a)))
  return { command: 'gradient.fill.stop', params: { layer, action: 'midpoint', index, location }, after: { ...gradient, midpoints: gradient.midpoints.map((value, item) => (item === index ? location : value)) }, grab }
}

/** The colour stop a double click on `grab` colours: the stop itself, or the one nearest an end. */
export function stopOf(gradient: CanvasGradient, grab: GradientGrab): number | null {
  if (grab.part === 'stop') return grab.index
  if (grab.part !== 'from' && grab.part !== 'to') return null
  return (grab.part === 'from') !== gradient.reverse ? 0 : gradient.stops.length - 1
}

/**
 * The canvas gestures' arithmetic, kept pure so `node --test` checks it:
 * the brush keys' steps, the number keys' opacity, Shift's constraints, the nudge step, the wheel's
 * zoom step, the Free Transform box's handles and drags, and the Crop box's.
 */

export type Point = { x: number; y: number }
/** A transform box's four corners, clockwise from the top-left (the engine's `quad`). */
export type Quad = [Point, Point, Point, Point]

// ------------------------------------------------------------------ brush keys

/** The sizes `[` and `]` step through: 1–10 by 1, to 50 by 5, to 100 by 10, then 125 … 300, then by 100 to 5000. */
export const BRUSH_SIZES: readonly number[] = [
  ...Array.from({ length: 10 }, (_, index) => index + 1),
  ...Array.from({ length: 8 }, (_, index) => 15 + index * 5),
  60, 70, 80, 90, 100, 125, 150, 175, 200, 250, 300,
  ...Array.from({ length: 47 }, (_, index) => 400 + index * 100),
]

/** The brush size after `]` (`direction` 1) or `[` (-1): the next size of the table past `size`; a size between two snaps to the table. */
export function brushSizeStep(size: number, direction: 1 | -1): number {
  if (direction > 0) return BRUSH_SIZES.find((step) => step > size + 1e-9) ?? BRUSH_SIZES[BRUSH_SIZES.length - 1]
  for (let index = BRUSH_SIZES.length - 1; index >= 0; index -= 1) if (BRUSH_SIZES[index] < size - 1e-9) return BRUSH_SIZES[index]
  return BRUSH_SIZES[0]
}

/** Shift+`]` and Shift+`[`: the hardness rounded to a quarter, then one quarter up or down, within 0–100 %. */
export function hardnessStep(hardness: number, direction: 1 | -1): number {
  const quarter = Math.round(hardness / 25) * 25
  return Math.min(100, Math.max(0, quarter + direction * 25))
}

/** How long after one number key a second one still makes a two-digit value (4 then 5 = 45 %). */
export const DIGIT_PAIR_MS = 700

export type DigitEntry = { digit: number; at: number } | null

/**
 * A number key's percentage: 1 is 10 % … 9 is 90 %, 0 is 100 %; two keys typed
 * quickly give the exact value (4, 5: 45 %; 0, 0: 100 %). `entry` is the key before (null when
 * none is waiting); the answer says what waits for the next key.
 */
export function digitPercent(entry: DigitEntry, digit: number, now: number): { percent: number; entry: DigitEntry } {
  if (entry && now - entry.at <= DIGIT_PAIR_MS) {
    const value = entry.digit * 10 + digit
    return { percent: value === 0 ? 100 : value, entry: null }
  }
  return { percent: digit === 0 ? 100 : digit * 10, entry: { digit, at: now } }
}

// ------------------------------------------------------------------ constraints

/** How far (screen pixels) a Shift-drag runs before its direction locks. */
export const LOCK_AFTER_PX = 3

/**
 * A Shift brush stroke: once the pointer has run `LOCK_AFTER_PX` screen pixels from `origin`, the
 * stroke keeps to the axis it ran further along; until then it stays at the origin.
 */
export function lockAxis(origin: Point, pointer: Point, zoom: number, locked: 'h' | 'v' | null): { point: Point; locked: 'h' | 'v' | null } {
  const dx = pointer.x - origin.x
  const dy = pointer.y - origin.y
  let axis = locked
  if (!axis) {
    if (Math.hypot(dx, dy) * zoom < LOCK_AFTER_PX) return { point: { ...origin }, locked: null }
    axis = Math.abs(dx) >= Math.abs(dy) ? 'h' : 'v'
  }
  return { point: axis === 'h' ? { x: pointer.x, y: origin.y } : { x: origin.x, y: pointer.y }, locked: axis }
}

/** A Shift move: the offset held to the nearest of eight directions (the axes and the diagonals). */
export function constrainEight(dx: number, dy: number): Point {
  if (!dx && !dy) return { x: 0, y: 0 }
  const octant = Math.round(Math.atan2(dy, dx) / (Math.PI / 4))
  const angle = (octant * Math.PI) / 4
  // Project onto the direction: an axis keeps the run along it, a diagonal the mean of both.
  const length = dx * Math.cos(angle) + dy * Math.sin(angle)
  const x = Math.round(length * Math.cos(angle))
  const y = Math.round(length * Math.sin(angle))
  return { x: Object.is(x, -0) ? 0 : x, y: Object.is(y, -0) ? 0 : y }
}

/** A point held to the nearest 45° from `from` (the Polygonal Lasso's Shift). */
export function snap45(from: Point, to: Point): Point {
  const dx = to.x - from.x
  const dy = to.y - from.y
  const length = Math.hypot(dx, dy)
  if (!length) return { ...to }
  const angle = Math.round(Math.atan2(dy, dx) / (Math.PI / 4)) * (Math.PI / 4)
  return { x: from.x + length * Math.cos(angle), y: from.y + length * Math.sin(angle) }
}

/** An arrow key's nudge in document pixels: one screen pixel (at least one document pixel), or 10 with Shift. */
export function nudgeStep(zoom: number, shift: boolean): number {
  if (shift) return 10
  return zoom > 0 ? Math.max(1, Math.floor(1 / zoom)) : 1
}

/** A marquee drawn from its centre (Alt after the press): the box `start` ± the drag, squared with `square`. */
export function centredBox(start: Point, pointer: Point, square: boolean): { x: number; y: number; width: number; height: number } {
  let dx = Math.abs(pointer.x - start.x)
  let dy = Math.abs(pointer.y - start.y)
  if (square) dx = dy = Math.max(dx, dy)
  const x0 = Math.round(start.x - dx)
  const y0 = Math.round(start.y - dy)
  return { x: x0, y: y0, width: Math.round(start.x + dx) - x0, height: Math.round(start.y + dy) - y0 }
}

// ------------------------------------------------------------------ the wheel

/** The most a wheel notch zooms by (about one zoom step). */
export const WHEEL_NOTCH_ZOOM = 1.2
const WHEEL_SPEED = 0.01

/** A wheel event at least this many pixels (or in lines or pages) is a mouse notch; smaller ones are a trackpad's. */
export const WHEEL_NOTCH_PX = 50

/**
 * The zoom factor of one wheel event with Cmd, Ctrl or Alt: a trackpad's small deltas (and a
 * pinch's) zoom as before, e^(−delta/100); a mouse notch (about 100 pixels, or lines) ×1.2 or ÷1.2.
 */
export function wheelZoomFactor(deltaY: number, deltaMode = 0): number {
  if (!deltaY) return 1
  if (deltaMode !== 0 || Math.abs(deltaY) >= WHEEL_NOTCH_PX) return deltaY < 0 ? WHEEL_NOTCH_ZOOM : 1 / WHEEL_NOTCH_ZOOM
  return Math.exp(-deltaY * WHEEL_SPEED)
}

// ------------------------------------------------------------------ selection outlines

/** Whether document point (`x`, `y`) is inside a selection outline traced as segments `[ax, ay, bx, by, …]` (even–odd). */
export function insideOutline(segments: ArrayLike<number>, x: number, y: number): boolean {
  let inside = false
  for (let index = 0; index + 3 < segments.length; index += 4) {
    const ax = segments[index], ay = segments[index + 1], bx = segments[index + 2], by = segments[index + 3]
    if (ay > y !== by > y && x < ax + ((y - ay) * (bx - ax)) / (by - ay)) inside = !inside
  }
  return inside
}

// ------------------------------------------------------------------ the transform box

export const rectQuad = (x0: number, y0: number, x1: number, y1: number): Quad => [
  { x: x0, y: y0 },
  { x: x1, y: y0 },
  { x: x1, y: y1 },
  { x: x0, y: y1 },
]

export const quadCentre = (quad: Quad): Point => ({ x: (quad[0].x + quad[1].x + quad[2].x + quad[3].x) / 4, y: (quad[0].y + quad[1].y + quad[2].y + quad[3].y) / 4 })

/** A handle of a box: its eight (corners 0–3 clockwise from the top-left, edges `n e s w`), the centre (reference) point, inside, or outside (rotate). */
export type Handle = 'nw' | 'ne' | 'se' | 'sw' | 'n' | 'e' | 's' | 'w' | 'centre' | 'inside' | 'rotate'

/** Each handle's place in the box's own square (0–1 across, 0–1 down). */
export const HANDLE_AT: Readonly<Record<Exclude<Handle, 'centre' | 'inside' | 'rotate'>, readonly [number, number]>> = {
  nw: [0, 0], n: [0.5, 0], ne: [1, 0], e: [1, 0.5], se: [1, 1], s: [0.5, 1], sw: [0, 1], w: [0, 0.5],
}
export const CORNERS = ['nw', 'ne', 'se', 'sw'] as const
export const EDGES = ['n', 'e', 's', 'w'] as const

/** A point of the box at (`s`, `t`) of its own square, bilinear between the corners (exact for a parallelogram). */
export function quadPoint(quad: Quad, s: number, t: number): Point {
  const top = { x: quad[0].x + (quad[1].x - quad[0].x) * s, y: quad[0].y + (quad[1].y - quad[0].y) * s }
  const bottom = { x: quad[3].x + (quad[2].x - quad[3].x) * s, y: quad[3].y + (quad[2].y - quad[3].y) * s }
  return { x: top.x + (bottom.x - top.x) * t, y: top.y + (bottom.y - top.y) * t }
}

/** Whether `p` is inside the box (any convex quad, either winding). */
export function insideQuad(quad: Quad, p: Point): boolean {
  let sign = 0
  for (let index = 0; index < 4; index += 1) {
    const a = quad[index], b = quad[(index + 1) % 4]
    const cross = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x)
    if (Math.abs(cross) < 1e-12) continue
    const side = Math.sign(cross)
    if (sign && side !== sign) return false
    sign = side
  }
  return true
}

/** How near (screen pixels) the pointer must be to grab a handle. */
export const HANDLE_REACH = 7

/**
 * The handle under screen point `p` of a box drawn at screen corners `screen`: a handle within
 * `HANDLE_REACH`, the reference point, inside, or outside (rotate; `rotates` false: none).
 */
export function handleAt(screen: Quad, centre: Point | null, p: Point, rotates = true): Handle | null {
  let best: Handle | null = null
  let nearest = HANDLE_REACH
  for (const [handle, [s, t]] of Object.entries(HANDLE_AT) as [Handle, readonly [number, number]][]) {
    const at = quadPoint(screen, s, t)
    const distance = Math.hypot(at.x - p.x, at.y - p.y)
    if (distance <= nearest) {
      nearest = distance
      best = handle
    }
  }
  if (best) return best
  if (centre && Math.hypot(centre.x - p.x, centre.y - p.y) <= HANDLE_REACH) return 'centre'
  if (insideQuad(screen, p)) return 'inside'
  return rotates ? 'rotate' : null
}

/**
 * The edge of the box drawn at screen corners `screen` within `reach` screen pixels of `p`, along its
 * whole length (the crop frame's edges are grabbed anywhere, not only at their middle handle),
 * the nearest one; null when none is that near.
 */
export function edgeAt(screen: Quad, p: Point, reach = HANDLE_REACH): (typeof EDGES)[number] | null {
  let best: (typeof EDGES)[number] | null = null
  let nearest = reach
  EDGES.forEach((edge, index) => {
    const a = screen[index]
    const b = screen[(index + 1) % 4]
    const dx = b.x - a.x
    const dy = b.y - a.y
    const length = dx * dx + dy * dy
    const along = length > 0 ? Math.min(1, Math.max(0, ((p.x - a.x) * dx + (p.y - a.y) * dy) / length)) : 0
    const distance = Math.hypot(a.x + dx * along - p.x, a.y + dy * along - p.y)
    if (distance <= nearest) {
      nearest = distance
      best = edge
    }
  })
  return best
}

/** The cursor for a handle of a box turned by `angle` radians (the resize arrows turn with it). */
export function handleCursor(handle: Handle, angle: number): string {
  if (handle === 'inside') return 'move'
  if (handle === 'rotate') return 'alias'
  if (handle === 'centre') return 'crosshair'
  const [s, t] = HANDLE_AT[handle]
  const direction = Math.atan2(t - 0.5, s - 0.5) + angle
  const octant = ((Math.round(direction / (Math.PI / 4)) % 8) + 8) % 8
  return ['ew-resize', 'nwse-resize', 'ns-resize', 'nesw-resize'][octant % 4]
}

/** The box's turn, in radians: the angle of its top edge. */
export const quadAngle = (quad: Quad) => Math.atan2(quad[1].y - quad[0].y, quad[1].x - quad[0].x)

export const rotatePoint = (p: Point, about: Point, angle: number): Point => {
  const cos = Math.cos(angle), sin = Math.sin(angle)
  const dx = p.x - about.x, dy = p.y - about.y
  return { x: about.x + dx * cos - dy * sin, y: about.y + dx * sin + dy * cos }
}

/**
 * The map that takes a square's own coordinates (0 to 1 across and down) to a box with these corners,
 * straight lines staying straight (a distorted box's perspective), and its inverse; null when the
 * corners make no box.
 */
export function boxMap(quad: Quad): { to: (s: number, t: number) => Point; from: (p: Point) => Point } | null {
  const [p0, p1, p2, p3] = quad
  const sx = p0.x - p1.x + p2.x - p3.x, sy = p0.y - p1.y + p2.y - p3.y
  const dx1 = p1.x - p2.x, dy1 = p1.y - p2.y, dx2 = p3.x - p2.x, dy2 = p3.y - p2.y
  const size = Math.max(...quad.map((p) => Math.max(Math.abs(p.x), Math.abs(p.y))), 1)
  let g = 0, h = 0
  if (Math.abs(sx) > 1e-12 * size || Math.abs(sy) > 1e-12 * size) {
    const det = dx1 * dy2 - dx2 * dy1
    if (Math.abs(det) < 1e-12) return null
    g = (sx * dy2 - dx2 * sy) / det
    h = (dx1 * sy - sx * dy1) / det
  }
  const a = p1.x - p0.x + g * p1.x, b = p3.x - p0.x + h * p3.x, c = p0.x
  const d = p1.y - p0.y + g * p1.y, e = p3.y - p0.y + h * p3.y, f = p0.y
  // The inverse, by the cofactors.
  const A = e - f * h, B = c * h - b, C = b * f - c * e
  const D = f * g - d, E = a - c * g, F = c * d - a * f
  const G = d * h - e * g, H = b * g - a * h, I = a * e - b * d
  if (Math.abs(a * A + b * D + c * G) < 1e-12) return null
  return {
    to: (s, t) => {
      const w = g * s + h * t + 1
      return { x: (a * s + b * t + c) / w, y: (d * s + e * t + f) / w }
    },
    from: (p) => {
      const w = G * p.x + H * p.y + I
      return { x: (A * p.x + B * p.y + C) / w, y: (D * p.x + E * p.y + F) / w }
    },
  }
}

/** The turn at each of a box's corners (cross products of the sides): all of one sign for a convex box. */
const turns = (quad: Quad) =>
  quad.map((a, index) => {
    const b = quad[(index + 1) % 4], c = quad[(index + 2) % 4]
    return (b.x - a.x) * (c.y - b.y) - (b.y - a.y) * (c.x - b.x)
  })

/** How much of a corner's room a distortion leaves: nearer to a line, all of the picture but its soft edge is squeezed out of sight. */
const LEAST_CORNER = 0.05

/**
 * A box dragged from `from` to `to`, stopped short of where it would fold over itself or go hollow
 * (such a box cannot be drawn as a view of the layer). One that is not convex to begin with is left free.
 */
export function keepConvex(from: Quad, to: Quad): Quad {
  const start = turns(from)
  const sign = Math.sign(start[0])
  const least = Math.min(...start.map(Math.abs)) * LEAST_CORNER
  const convex = (quad: Quad, over: number) => turns(quad).every((turn) => turn * sign > over)
  if (!(least > 0) || !convex(from, 0) || convex(to, least)) return to
  const between = (k: number) => from.map((p, index) => ({ x: p.x + (to[index].x - p.x) * k, y: p.y + (to[index].y - p.y) * k })) as Quad
  let low = 0, high = 1
  for (let step = 0; step < 40; step += 1) {
    const middle = (low + high) / 2
    if (convex(between(middle), least)) low = middle
    else high = middle
  }
  return between(low)
}

/** Whether a box's opposite sides are still parallel (scaled, turned or slanted, not distorted). */
export function isParallelogram(quad: Quad): boolean {
  const size = Math.max(...quad.map((p) => Math.max(Math.abs(p.x), Math.abs(p.y))), 1)
  return Math.hypot(quad[0].x - quad[1].x + quad[2].x - quad[3].x, quad[0].y - quad[1].y + quad[2].y - quad[3].y) < 1e-6 * size
}

export type TransformKeys = { shift: boolean; alt: boolean; meta: boolean }

/** The corner that moves the opposite way in a perspective drag: across the box's side for a drag along it, up or down it otherwise. */
const PERSPECTIVE_PAIR = { across: [1, 0, 3, 2], along: [3, 2, 1, 0] } as const

/**
 * Free Transform: the box after dragging `handle` from `from` to `to` (document points), starting
 * from box `start` with reference point `reference`, as a classic transform: a corner or
 * edge scales (Shift keeps the proportions, Alt about the reference point), Cmd on a corner moves
 * it alone (distort) and on an edge slides it along itself (skew; with Alt the opposite edge slides
 * the other way); Cmd, Alt and Shift on a corner give perspective (the corner beside it mirrors the
 * drag); inside moves (Shift: eight directions); outside rotates about the reference point (Shift:
 * 15° steps). A corner stops where the box would fold over itself.
 */
export function dragTransform(start: Quad, reference: Point, handle: Handle, from: Point, to: Point, keys: TransformKeys): Quad {
  const dx = to.x - from.x
  const dy = to.y - from.y
  if (handle === 'inside') {
    const step = keys.shift ? constrainEight(dx, dy) : { x: dx, y: dy }
    return start.map((p) => ({ x: p.x + step.x, y: p.y + step.y })) as Quad
  }
  if (handle === 'rotate') {
    let turn = Math.atan2(to.y - reference.y, to.x - reference.x) - Math.atan2(from.y - reference.y, from.x - reference.x)
    if (keys.shift) {
      const now = quadAngle(start)
      const step = Math.PI / 12
      turn = Math.round((now + turn) / step) * step - now
    }
    return start.map((p) => rotatePoint(p, reference, turn)) as Quad
  }
  if (handle === 'centre') return start
  const corner = (CORNERS as readonly string[]).indexOf(handle)
  if (keys.meta && corner >= 0) {
    const out = start.map((p) => ({ ...p })) as Quad
    if (keys.alt && keys.shift) {
      const across = Math.abs(dx) >= Math.abs(dy)
      const [mx, my] = across ? [dx, 0] : [0, dy]
      const pair = PERSPECTIVE_PAIR[across ? 'across' : 'along'][corner]
      out[corner] = { x: start[corner].x + mx, y: start[corner].y + my }
      out[pair] = { x: start[pair].x - mx, y: start[pair].y - my }
    } else out[corner] = { x: start[corner].x + dx, y: start[corner].y + dy }
    return keepConvex(start, out)
  }
  if (keys.meta) {
    // Skew: the edge's two corners slide along the edge.
    const edge = (EDGES as readonly string[]).indexOf(handle)
    const a = edge, b = (edge + 1) % 4
    const along = { x: start[b].x - start[a].x, y: start[b].y - start[a].y }
    const length = Math.hypot(along.x, along.y) || 1
    const run = (dx * along.x + dy * along.y) / length
    const shift = { x: (along.x / length) * run, y: (along.y / length) * run }
    const out = start.map((p) => ({ ...p })) as Quad
    out[a] = { x: start[a].x + shift.x, y: start[a].y + shift.y }
    out[b] = { x: start[b].x + shift.x, y: start[b].y + shift.y }
    if (keys.alt) for (const other of [(edge + 2) % 4, (edge + 3) % 4]) out[other] = { x: start[other].x - shift.x, y: start[other].y - shift.y }
    return keepConvex(start, out)
  }
  // Scale in the box's own square: the handle follows the pointer, the anchor stays.
  const frame = boxMap(start)
  if (!frame) return start
  const [hs, ht] = HANDLE_AT[handle as keyof typeof HANDLE_AT]
  const anchor = keys.alt ? frame.from(reference) : { x: 1 - hs, y: 1 - ht }
  const grip = quadPoint(start, hs, ht)
  const local = frame.from({ x: grip.x + dx, y: grip.y + dy })
  let sx = hs === 0.5 ? 1 : (local.x - anchor.x) / (hs - anchor.x || 1)
  let sy = ht === 0.5 ? 1 : (local.y - anchor.y) / (ht - anchor.y || 1)
  if (keys.shift) {
    if (hs === 0.5) sx = sy
    else if (ht === 0.5) sy = sx
    else {
      const most = Math.max(Math.abs(sx), Math.abs(sy))
      sx = Math.sign(sx || 1) * most
      sy = Math.sign(sy || 1) * most
    }
  }
  return scaleQuad(start, anchor, sx, sy)
}

/** Never collapse a box to a line. */
const LEAST_SCALE = 1e-3

/** A box scaled in its own square about `anchor` (its own coordinates): a turned or slanted box along its own sides. */
function scaleQuad(quad: Quad, anchor: Point, sx: number, sy: number): Quad {
  const frame = boxMap(quad)
  if (!frame) return quad
  const kept = (scale: number) => (Math.abs(scale) < LEAST_SCALE ? Math.sign(scale || 1) * LEAST_SCALE : scale)
  const x = (s: number) => anchor.x + (s - anchor.x) * kept(sx)
  const y = (t: number) => anchor.y + (t - anchor.y) * kept(sy)
  const out = [frame.to(x(0), y(0)), frame.to(x(1), y(0)), frame.to(x(1), y(1)), frame.to(x(0), y(1))] as Quad
  // A mirrored box turns the other way round; a distorted one enlarged past its horizon would fold.
  return isParallelogram(quad) || turns(out).every((turn) => turn * Math.sign(turns(quad)[0]) * Math.sign(sx * sy) > 0) ? out : quad
}

/**
 * The options bar's numbers for a box over source `rect` [x0, y0, x1, y1]: its reference point, its
 * width and height in % of the source's (one of them negative for a mirrored box, whichever leaves
 * the smaller turn), and its turn in degrees.
 */
export function transformFields(quad: Quad, rect: readonly [number, number, number, number], reference: Point) {
  const across = { x: quad[1].x - quad[0].x, y: quad[1].y - quad[0].y }
  const down = { x: quad[3].x - quad[0].x, y: quad[3].y - quad[0].y }
  let w = (Math.hypot(across.x, across.y) / Math.max(1e-9, rect[2] - rect[0])) * 100
  let h = (Math.hypot(down.x, down.y) / Math.max(1e-9, rect[3] - rect[1])) * 100
  let degrees = (quadAngle(quad) * 180) / Math.PI
  if (across.x * down.y - across.y * down.x < 0) {
    if (Math.abs(degrees) > 90) {
      w = -w
      degrees -= Math.sign(degrees) * 180
    } else h = -h
  }
  return { x: reference.x, y: reference.y, w, h, angle: Math.abs(degrees) < 1e-9 ? 0 : degrees }
}

export type TransformNumbers = ReturnType<typeof transformFields>

/** The smallest W or H (%) a field can leave a box with; 0 itself would be a line. */
const LEAST_PERCENT = 0.1

/**
 * The box after typing `patch` in the options bar: X and Y move it with its reference point, W and H
 * scale it along its own sides and the angle turns it, both about the reference point, so a slanted
 * or distorted box keeps its shape. `linked`: W takes H with it, and H takes W.
 */
export function typedTransform(quad: Quad, rect: readonly [number, number, number, number], reference: Point, patch: Partial<TransformNumbers>, linked: boolean): { quad: Quad; reference: Point } {
  const now = transformFields(quad, rect, reference)
  const dx = (patch.x ?? now.x) - now.x
  const dy = (patch.y ?? now.y) - now.y
  let next = quad.map((p) => ({ x: p.x + dx, y: p.y + dy })) as Quad
  const about = { x: reference.x + dx, y: reference.y + dy }
  const factor = (wanted: number | undefined, have: number) => (wanted === undefined ? 1 : (Math.abs(wanted) < LEAST_PERCENT ? Math.sign(wanted || have) * LEAST_PERCENT : wanted) / have)
  let kx = factor(patch.w, now.w)
  let ky = factor(patch.h, now.h)
  if (linked && patch.h === undefined) ky = kx
  else if (linked && patch.w === undefined) kx = ky
  const anchor = kx === 1 && ky === 1 ? null : boxMap(next)?.from(about)
  if (anchor) next = scaleQuad(next, anchor, kx, ky)
  if (patch.angle !== undefined && patch.angle !== now.angle) next = turnQuad(next, about, patch.angle - now.angle)
  return { quad: next, reference: about }
}

/** A box turned by `degrees` clockwise about `about`. */
export const turnQuad = (quad: Quad, about: Point, degrees: number): Quad => quad.map((p) => rotatePoint(p, about, (degrees * Math.PI) / 180)) as Quad

/** The turns and flips Edit › Transform offers at once, as the open box makes them about its reference point. */
export type BoxTurn = 'rotate180' | 'rotate90Cw' | 'rotate90Ccw' | 'flipHorizontal' | 'flipVertical'

/** Where `turn` about `about` takes a point. */
export function turnedPoint(p: Point, about: Point, turn: BoxTurn): Point {
  const dx = p.x - about.x, dy = p.y - about.y
  if (turn === 'rotate180') return { x: about.x - dx, y: about.y - dy }
  if (turn === 'rotate90Cw') return { x: about.x - dy, y: about.y + dx }
  if (turn === 'rotate90Ccw') return { x: about.x + dy, y: about.y - dx }
  return turn === 'flipHorizontal' ? { x: about.x - dx, y: p.y } : { x: p.x, y: about.y - dy }
}

/** The box the options bar's numbers describe: the source scaled by `w` and `h` %, turned by `angle`°, its centre at (`x`, `y`). */
export function quadFromFields(rect: readonly [number, number, number, number], fields: TransformNumbers): Quad {
  const source = rectQuad(...rect)
  return typedTransform(source, rect, quadCentre(source), fields, false).quad
}

/** Whether a box is still its source rectangle (an untouched transform commits nothing). */
export function sameQuad(a: Quad, b: Quad, tolerance = 1e-6): boolean {
  return a.every((p, index) => Math.abs(p.x - b[index].x) <= tolerance && Math.abs(p.y - b[index].y) <= tolerance)
}

// ------------------------------------------------------------------ the crop box

/** A crop frame: a document rectangle turned clockwise by `angle` degrees about its centre (the engine's `image.crop`). */
export type CropBox = { x: number; y: number; width: number; height: number; angle: number }

/** The crop frame's corners, clockwise from its top-left. */
export function cropQuad(box: CropBox): Quad {
  const centre = { x: box.x + box.width / 2, y: box.y + box.height / 2 }
  const turn = (box.angle * Math.PI) / 180
  return rectQuad(box.x, box.y, box.x + box.width, box.y + box.height).map((p) => rotatePoint(p, centre, turn)) as Quad
}

/**
 * The crop frame after dragging `handle` from `from` to `to` (document points): an edge or corner
 * moves in the frame's own turned axes (held to `ratio` [w, h] when given; Shift keeps the frame's
 * own proportions), inside moves it, outside turns it (Shift: 15° steps). Sides stay at least a pixel.
 */
export function dragCrop(start: CropBox, handle: Handle, from: Point, to: Point, keys: { shift: boolean }, ratio: readonly [number, number] | null): CropBox {
  const centre = { x: start.x + start.width / 2, y: start.y + start.height / 2 }
  if (handle === 'inside') return { ...start, x: start.x + (to.x - from.x), y: start.y + (to.y - from.y) }
  if (handle === 'rotate') {
    let angle = start.angle + ((Math.atan2(to.y - centre.y, to.x - centre.x) - Math.atan2(from.y - centre.y, from.x - centre.x)) * 180) / Math.PI
    if (keys.shift) angle = Math.round(angle / 15) * 15
    angle = ((((angle + 180) % 360) + 360) % 360) - 180
    return { ...start, angle }
  }
  if (handle === 'centre') return start
  const turn = (start.angle * Math.PI) / 180
  // The pointer's run in the frame's own (unturned) axes.
  const run = rotatePoint({ x: to.x - from.x, y: to.y - from.y }, { x: 0, y: 0 }, -turn)
  const [hs, ht] = HANDLE_AT[handle as keyof typeof HANDLE_AT]
  let x0 = 0, y0 = 0, x1 = start.width, y1 = start.height
  if (hs === 0) x0 += run.x
  if (hs === 1) x1 += run.x
  if (ht === 0) y0 += run.y
  if (ht === 1) y1 += run.y
  if (x1 - x0 < 1) {
    if (hs === 0) x0 = x1 - 1
    else x1 = x0 + 1
  }
  if (y1 - y0 < 1) {
    if (ht === 0) y0 = y1 - 1
    else y1 = y0 + 1
  }
  const held = ratio ?? (keys.shift ? ([start.width, start.height] as const) : null)
  if (held && held[0] > 0 && held[1] > 0) {
    const want = held[0] / held[1]
    let width = x1 - x0, height = y1 - y0
    // A side handle sets one side; a corner the larger of the two.
    if (ht === 0.5 || (hs !== 0.5 && width / want >= height)) height = width / want
    else width = height * want
    if (hs === 0) x0 = x1 - width
    else if (hs === 1) x1 = x0 + width
    else {
      x0 = (start.width - width) / 2
      x1 = x0 + width
    }
    if (ht === 0) y0 = y1 - height
    else if (ht === 1) y1 = y0 + height
    else {
      y0 = (start.height - height) / 2
      y1 = y0 + height
    }
  }
  // Back to the document: the frame's new centre, turned with it.
  const local = { x: (x0 + x1) / 2 - start.width / 2, y: (y0 + y1) / 2 - start.height / 2 }
  const moved = rotatePoint(local, { x: 0, y: 0 }, turn)
  const nextCentre = { x: centre.x + moved.x, y: centre.y + moved.y }
  const width = x1 - x0, height = y1 - y0
  return { x: nextCentre.x - width / 2, y: nextCentre.y - height / 2, width, height, angle: start.angle }
}

/** The turn, in degrees (−45 to 45), that a line drawn along something level or upright asks of the crop frame. */
export function straightenAngle(from: Point, to: Point): number {
  const angle = (Math.atan2(to.y - from.y, to.x - from.x) * 180) / Math.PI
  const turned = angle - Math.round(angle / 90) * 90
  return Object.is(turned, -0) ? 0 : turned
}

/** The largest frame of proportions `ratio` [w, h] turned by `angle` degrees that stays inside a `width` × `height` image, centred on it. */
export function turnedCrop(width: number, height: number, ratio: readonly [number, number], angle: number): CropBox {
  const turn = (Math.abs(angle) * Math.PI) / 180
  const cos = Math.abs(Math.cos(turn)), sin = Math.abs(Math.sin(turn))
  const proportion = ratio[0] / ratio[1]
  const w = Math.min(width / (cos + sin / proportion), height / (sin + cos / proportion))
  const h = w / proportion
  return { x: (width - w) / 2, y: (height - h) / 2, width: w, height: h, angle }
}

/** The lines a crop frame can show inside it: each guide's segments in the frame's own square (0 to 1). */
export const CROP_GUIDES: Readonly<Record<string, readonly (readonly [number, number, number, number])[]>> = {
  thirds: [1 / 3, 2 / 3].flatMap((k) => [[k, 0, k, 1], [0, k, 1, k]] as const),
  grid: [1, 2, 3, 4, 5, 6, 7].flatMap((n) => [[n / 8, 0, n / 8, 1], [0, n / 8, 1, n / 8]] as const),
  diagonal: [[0, 0, 1, 1], [1, 0, 0, 1]],
  goldenRatio: [0.381966, 0.618034].flatMap((k) => [[k, 0, k, 1], [0, k, 1, k]] as const),
}

/** The crop frame in whole pixels, as `image.crop` takes it. */
export function cropParams(box: CropBox) {
  const width = Math.max(1, Math.round(box.width))
  const height = Math.max(1, Math.round(box.height))
  const x = Math.round(box.x + box.width / 2 - width / 2)
  const y = Math.round(box.y + box.height / 2 - height / 2)
  return { x, y, width, height, ...(Math.abs(box.angle) > 1e-6 ? { angle: Math.round(box.angle * 100) / 100 } : {}) }
}

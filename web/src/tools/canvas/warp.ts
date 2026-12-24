/**
 * Warp's grid, kept pure so `node --test` checks it: a mesh of Bézier patches (the engine's
 * `edit.transform.warp`), its points, its lines and a drag of one of them. The preset styles and the
 * splits are the engine's (`edit.transform.warpGrid`, `edit.transform.splitWarp…`): the editor asks.
 */
import { boxMap, isParallelogram, rectQuad, sameQuad, type Point, type Quad } from './geometry.ts'

/**
 * Bézier patches over a box: where they meet across and down (`us` and `vs`, 0 to 1), and their
 * control points row by row (3 × patches + 1 each way), in document pixels.
 */
export type WarpMesh = { us: number[]; vs: number[]; points: [number, number][] }

export type SplitKind = 'crosswise' | 'vertically' | 'horizontally'

/** The preset styles, in the order the menu lists them; `custom` is a grid dragged by hand, `none` the grid straight again. */
export const WARP_STYLES = ['custom', 'none', 'arc', 'arcLower', 'arcUpper', 'arch', 'bulge', 'shellLower', 'shellUpper', 'flag', 'wave', 'fish', 'rise', 'fisheye', 'inflate', 'squeeze', 'twist'] as const
export type WarpStyle = (typeof WARP_STYLES)[number]

/** A warp under way: its style with the numbers it bends by (−100 to 100 %), the grid it draws, and the split tool chosen, if any. */
export type BoxWarp = { style: Exclude<WarpStyle, 'none'>; bend: number; horizontal: number; vertical: number; upright: boolean; mesh: WarpMesh; split: SplitKind | null }

type Rect = readonly [number, number, number, number]
type Surface = (s: number, t: number) => Point

/** A control point's weight from the surface at a patch's thirds (the inverse of the Bernstein weights there). */
const FROM_THIRDS = [
  [1, 0, 0, 0],
  [-5 / 6, 3, -1.5, 1 / 3],
  [1 / 3, -1.5, 3, -5 / 6],
  [0, 0, 0, 1],
]

const pointsAcross = (mesh: WarpMesh) => 3 * (mesh.us.length - 1) + 1
const pointsDown = (mesh: WarpMesh) => 3 * (mesh.vs.length - 1) + 1

/** The mesh with patches at `us` and `vs` that follows `surface` (exact for a straight-sided box). */
export function fitMesh(surface: Surface, us: readonly number[] = [0, 1], vs: readonly number[] = [0, 1]): WarpMesh {
  const across = 3 * (us.length - 1) + 1
  const points: [number, number][] = Array.from({ length: across * (3 * (vs.length - 1) + 1) }, () => [0, 0])
  for (let row = 0; row + 1 < vs.length; row += 1)
    for (let column = 0; column + 1 < us.length; column += 1) {
      const at = [0, 1, 2, 3].map((j) => [0, 1, 2, 3].map((i) => surface(us[column] + ((us[column + 1] - us[column]) * i) / 3, vs[row] + ((vs[row + 1] - vs[row]) * j) / 3)))
      for (let j = 0; j < 4; j += 1)
        for (let i = 0; i < 4; i += 1) {
          let x = 0, y = 0
          for (let b = 0; b < 4; b += 1)
            for (let a = 0; a < 4; a += 1) {
              const weight = FROM_THIRDS[j][b] * FROM_THIRDS[i][a]
              x += at[b][a].x * weight
              y += at[b][a].y * weight
            }
          points[(3 * row + j) * across + 3 * column + i] = [x, y]
        }
    }
  return { us: [...us], vs: [...vs], points }
}

/** The box's own surface: straight between its corners. */
const boxSurface = (quad: Quad): Surface => boxMap(quad)?.to ?? ((s, t) => ({ x: quad[0].x + (quad[2].x - quad[0].x) * s, y: quad[0].y + (quad[2].y - quad[0].y) * t }))

/** The unbent mesh over a box, one patch unless `us` and `vs` say where it is split. */
export const boxMesh = (quad: Quad, us?: readonly number[], vs?: readonly number[]) => fitMesh(boxSurface(quad), us, vs)

const place = (knots: readonly number[], value: number): [number, number] => {
  const v = Math.min(1, Math.max(0, value))
  let index = 0
  while (index + 2 < knots.length && v > knots[index + 1]) index += 1
  return [index, (v - knots[index]) / (knots[index + 1] - knots[index] || 1)]
}
const weights = (t: number) => {
  const s = 1 - t
  return [s * s * s, 3 * s * s * t, 3 * s * t * t, t * t * t]
}

/** The mesh's surface at (`s`, `t`) of the box (0 to 1 across and down). */
export function meshPoint(mesh: WarpMesh, s: number, t: number): Point {
  const [column, a] = place(mesh.us, s)
  const [row, b] = place(mesh.vs, t)
  const wa = weights(a), wb = weights(b), across = pointsAcross(mesh)
  let x = 0, y = 0
  for (let j = 0; j < 4; j += 1)
    for (let i = 0; i < 4; i += 1) {
      const p = mesh.points[(3 * row + j) * across + 3 * column + i]
      x += p[0] * wa[i] * wb[j]
      y += p[1] * wa[i] * wb[j]
    }
  return { x, y }
}

/** The place in the box (0 to 1 across and down) whose surface is nearest to document point `p`. */
export function meshParam(mesh: WarpMesh, p: Point): { s: number; t: number } {
  let best = { s: 0.5, t: 0.5, d: Infinity }
  const parts = 32
  for (let j = 0; j <= parts; j += 1)
    for (let i = 0; i <= parts; i += 1) {
      const s = i / parts, t = j / parts
      const q = meshPoint(mesh, s, t)
      const d = (q.x - p.x) ** 2 + (q.y - p.y) ** 2
      if (d < best.d) best = { s, t, d }
    }
  let { s, t } = best
  const h = 1e-5
  for (let round = 0; round < 12; round += 1) {
    const q = meshPoint(mesh, s, t), qs = meshPoint(mesh, s + h, t), qt = meshPoint(mesh, s, t + h)
    const a = (qs.x - q.x) / h, b = (qt.x - q.x) / h, c = (qs.y - q.y) / h, d = (qt.y - q.y) / h
    const det = a * d - b * c
    if (Math.abs(det) < 1e-12) break
    const ex = p.x - q.x, ey = p.y - q.y
    s = Math.min(1, Math.max(0, s + (d * ex - b * ey) / det))
    t = Math.min(1, Math.max(0, t + (a * ey - c * ex) / det))
  }
  return { s, t }
}

export const mapMesh = (mesh: WarpMesh, map: (p: Point) => Point): WarpMesh => ({
  ...mesh,
  points: mesh.points.map(([x, y]) => {
    const p = map({ x, y })
    return [p.x, p.y]
  }),
})

/** The points a person sees and drags: the corners of the patches, and the handles on the patches' sides. */
export type MeshHandle = { index: number; corner: boolean; at: Point; /** The corner a handle belongs to (itself for a corner). */ of: Point }

export function meshHandles(mesh: WarpMesh): MeshHandle[] {
  const across = pointsAcross(mesh), down = pointsDown(mesh)
  const point = (i: number, j: number) => ({ x: mesh.points[j * across + i][0], y: mesh.points[j * across + i][1] })
  const nearest = (k: number) => (k % 3 === 1 ? k - 1 : k + 1)
  const out: MeshHandle[] = []
  for (let j = 0; j < down; j += 1)
    for (let i = 0; i < across; i += 1) {
      // The points inside a patch follow; they are not shown.
      if (i % 3 && j % 3) continue
      const corner = i % 3 === 0 && j % 3 === 0
      out.push({ index: j * across + i, corner, at: point(i, j), of: corner ? point(i, j) : i % 3 ? point(nearest(i), j) : point(i, nearest(j)) })
    }
  return out
}

/** The point of the mesh within `reach` of `p`, the nearest one (`toScreen` puts both on the screen), or null. */
export function meshHandleAt(mesh: WarpMesh, toScreen: (x: number, y: number) => Point, p: Point, reach: number): number | null {
  let best: number | null = null
  let nearest = reach
  for (const handle of meshHandles(mesh)) {
    const at = toScreen(handle.at.x, handle.at.y)
    const distance = Math.hypot(at.x - p.x, at.y - p.y)
    if (distance <= nearest) {
      nearest = distance
      best = handle.index
    }
  }
  return best
}

/** The mesh after its point `index` moves by (`dx`, `dy`): a corner of the patches takes its handles along. */
export function dragMesh(mesh: WarpMesh, index: number, dx: number, dy: number): WarpMesh {
  const across = pointsAcross(mesh), down = pointsDown(mesh)
  const i = index % across, j = Math.floor(index / across)
  const moved = new Set([index])
  if (i % 3 === 0 && j % 3 === 0)
    for (const [di, dj] of [[-1, 0], [1, 0], [0, -1], [0, 1]]) if (i + di >= 0 && i + di < across && j + dj >= 0 && j + dj < down) moved.add((j + dj) * across + i + di)
  return { ...mesh, points: mesh.points.map((p, at) => (moved.has(at) ? [p[0] + dx, p[1] + dy] : p)) }
}

export const isOnePatch = (mesh: WarpMesh) => mesh.us.length === 2 && mesh.vs.length === 2

/** The Grid menu's name for a mesh: 1 (`default`), 3, 4 or 5 even patches each way, else `custom` (split by hand). */
export function gridName(mesh: WarpMesh): 'default' | '3' | '4' | '5' | 'custom' {
  const count = mesh.us.length - 1
  const even = (knots: readonly number[]) => knots.length === count + 1 && knots.every((k, index) => Math.abs(k - index / count) < 1e-4)
  if (!even(mesh.us) || !even(mesh.vs)) return 'custom'
  return count === 1 ? 'default' : count === 3 || count === 4 || count === 5 ? (String(count) as '3' | '4' | '5') : 'custom'
}

/** The split an Alt-click at `p` makes: both ways in the open, and only across a line of the grid it is on. */
export function quickSplit(mesh: WarpMesh, rect: Rect, p: Point): SplitKind {
  const { s, t } = meshParam(mesh, p)
  const reach = (side: number) => Math.min(0.12, Math.max(0.02, 8 / Math.max(1, Math.abs(side))))
  const guides = isOnePatch(mesh) ? [1 / 3, 2 / 3] : []
  const near = (knots: readonly number[], value: number, within: number) => [...knots, ...guides].some((k) => k > 0 && k < 1 && Math.abs(k - value) < within)
  const onUpright = near(mesh.us, s, reach(rect[2] - rect[0]))
  const onLevel = near(mesh.vs, t, reach(rect[3] - rect[1]))
  return onUpright === onLevel ? 'crosswise' : onUpright ? 'horizontally' : 'vertically'
}

/** Whether the warp leaves its layer as it is (closing it then makes no history step). */
export function isUnbent(warp: BoxWarp, rect: Rect, quad: Quad): boolean {
  const source = rectQuad(rect[0], rect[1], rect[2], rect[3])
  if (warp.style !== 'custom') return !warp.bend && !warp.horizontal && !warp.vertical && sameQuad(quad, source)
  const flat = boxMesh(source, warp.mesh.us, warp.mesh.vs)
  return warp.mesh.points.every((p, index) => Math.abs(p[0] - flat.points[index][0]) < 1e-6 && Math.abs(p[1] - flat.points[index][1]) < 1e-6)
}

const frameOf = (rect: Rect) => ({ x: rect[0], y: rect[1], width: rect[2] - rect[0], height: rect[3] - rect[1] })

/** A warp of `rect` as the engine writes one: a preset by its numbers (its strengths −1 to 1), a grid by its mesh. */
export const engineWarp = (warp: BoxWarp, rect: Rect) =>
  warp.style === 'custom'
    ? { frame: frameOf(rect), style: warp.style, mesh: warp.mesh }
    : { frame: frameOf(rect), style: warp.style, bend: warp.bend / 100, horizontalDistortion: warp.horizontal / 100, verticalDistortion: warp.vertical / 100, orientation: warp.upright ? 'vertical' : 'horizontal' }

/** The engine's `edit.transform.warp` for a warp of `rect`: a preset by its numbers while the box itself is untouched, else the grid. */
export const warpParams = (warp: BoxWarp, rect: Rect, quad: Quad) => engineWarp(sameQuad(quad, rectQuad(rect[0], rect[1], rect[2], rect[3])) ? warp : { ...warp, style: 'custom' }, rect)

/** A preset's mesh over `rect` carried to where the box's corners went before the warp. */
export function carriedMesh(mesh: WarpMesh, rect: Rect, quad: Quad): WarpMesh {
  const map = boxMap(quad)
  if (!map || sameQuad(quad, rectQuad(rect[0], rect[1], rect[2], rect[3]))) return mesh
  const [width, height] = [rect[2] - rect[0], rect[3] - rect[1]]
  const to = (p: Point) => map.to((p.x - rect[0]) / width, (p.y - rect[1]) / height)
  if (isParallelogram(quad)) return mapMesh(mesh, to)
  return fitMesh((s, t) => to(meshPoint(mesh, s, t)), mesh.us, mesh.vs)
}

import type { KitPointer } from '@kition/base/editor'
import { accent, accentTint, type KitGesture, type PhotoToolEnv, type ToScreen } from './common'
import { HANDLE_REACH, type Point } from './geometry'
import { dragMesh, fitMesh, isOnePatch, meshHandleAt, meshHandles, meshParam, meshPoint, quickSplit, type BoxWarp, type SplitKind, type WarpMesh } from './warp'

type Overlay = { draw: (draw: (context: CanvasRenderingContext2D, toScreen: ToScreen) => void) => void; clear: () => void }

/** One line of the grid: at `s` across the box (from top to bottom), or at `t` down it. */
function traceLine(context: CanvasRenderingContext2D, toScreen: ToScreen, mesh: WarpMesh, line: { s: number } | { t: number }) {
  const parts = 40
  context.beginPath()
  for (let k = 0; k <= parts; k += 1) {
    const at = 's' in line ? meshPoint(mesh, line.s, k / parts) : meshPoint(mesh, k / parts, line.t)
    const p = toScreen(at.x, at.y)
    if (k) context.lineTo(p.x, p.y)
    else context.moveTo(p.x, p.y)
  }
}

/** The box's grid lines: at the thirds for a preset or one patch (guides, drawn faint), else where the patches meet. */
const sidesOf = (warp: BoxWarp) => {
  const guides = warp.style !== 'custom' || isOnePatch(warp.mesh)
  return { guides: guides ? [1 / 3, 2 / 3] : [], us: guides ? [0, 1] : warp.mesh.us, vs: guides ? [0, 1] : warp.mesh.vs }
}

/**
 * Warp's grid over the layer: the lines, and for a grid dragged by hand its points (squares where
 * the patches meet, round handles on their arms).
 */
export function drawWarp(warp: BoxWarp, context: CanvasRenderingContext2D, toScreen: ToScreen) {
  const { mesh } = warp
  const { guides, us, vs } = sidesOf(warp)
  context.setLineDash([])
  context.lineWidth = 1
  context.strokeStyle = accentTint(0.6)
  for (const k of guides) {
    traceLine(context, toScreen, mesh, { s: k })
    context.stroke()
    traceLine(context, toScreen, mesh, { t: k })
    context.stroke()
  }
  context.strokeStyle = accent()
  for (const s of us) {
    traceLine(context, toScreen, mesh, { s })
    context.stroke()
  }
  for (const t of vs) {
    traceLine(context, toScreen, mesh, { t })
    context.stroke()
  }
  if (warp.style !== 'custom') return
  const handles = meshHandles(mesh)
  context.beginPath()
  for (const handle of handles) {
    if (handle.corner) continue
    const from = toScreen(handle.of.x, handle.of.y)
    const to = toScreen(handle.at.x, handle.at.y)
    context.moveTo(from.x, from.y)
    context.lineTo(to.x, to.y)
  }
  context.stroke()
  context.fillStyle = '#ffffff'
  // Handles first: a corner under one stays in sight.
  for (const handle of [...handles.filter((item) => !item.corner), ...handles.filter((item) => item.corner)]) {
    const p = toScreen(handle.at.x, handle.at.y)
    context.beginPath()
    if (handle.corner) context.rect(Math.round(p.x) - 3.5, Math.round(p.y) - 3.5, 7, 7)
    else context.arc(p.x, p.y, 3.5, 0, Math.PI * 2)
    context.fill()
    context.strokeStyle = '#1b1b1f'
    context.stroke()
  }
}

/** Where a split would go: the new lines through `at`, white on a dark halo. */
function drawSplit(context: CanvasRenderingContext2D, toScreen: ToScreen, mesh: WarpMesh, kind: SplitKind, at: Point) {
  const { s, t } = meshParam(mesh, at)
  const lines = [...(kind === 'horizontally' ? [] : [{ s }]), ...(kind === 'vertically' ? [] : [{ t }])]
  context.setLineDash([])
  for (const line of lines) {
    traceLine(context, toScreen, mesh, line)
    context.lineWidth = 3
    context.strokeStyle = 'rgba(0, 0, 0, 0.8)'
    context.stroke()
    context.lineWidth = 1.25
    context.strokeStyle = '#ffffff'
    context.stroke()
  }
}

const SPLIT_CURSORS: Readonly<Record<SplitKind, string>> = { vertically: 'ew-resize', horizontally: 'ns-resize', crosswise: 'crosshair' }

/** The grid whose points a press reaches: the grid itself, or for a preset the one patch it becomes once a point is dragged. */
const draggable = (warp: BoxWarp): WarpMesh => (warp.style === 'custom' ? warp.mesh : fitMesh((s, t) => meshPoint(warp.mesh, s, t)))

/** The split a press here makes: the bar's split tool, or with Alt the one that suits the place; null for a press that drags. */
const splitHere = (warp: BoxWarp, rect: readonly [number, number, number, number], pointer: KitPointer): SplitKind | null => warp.split ?? (pointer.alt ? quickSplit(warp.mesh, rect, pointer) : null)

/**
 * A press while Warp is on: a point of the grid is dragged (where patches meet it takes its handles
 * along; a preset becomes a grid of its own then), and with a split tool, or Alt, a new line of the
 * grid follows the pointer and lands where it is let go.
 */
export function warpGesture(env: PhotoToolEnv, start: KitPointer, toScreen: ToScreen, overlay: Overlay): KitGesture | void {
  const box = env.transform.box
  if (!box?.warp) return
  const warp = box.warp
  if (splitHere(warp, box.rect, start)) {
    const guide = (pointer: KitPointer) => {
      const kind = splitHere(warp, box.rect, pointer) ?? 'crosswise'
      overlay.draw((context, to) => drawSplit(context, to, warp.mesh, kind, pointer))
      return kind
    }
    guide(start)
    return {
      move: (pointer) => void guide(pointer),
      end: (pointer) => {
        const kind = guide(pointer)
        overlay.clear()
        env.transform.split(kind, { x: pointer.x, y: pointer.y })
      },
      cancel: () => overlay.clear(),
    }
  }
  const mesh = draggable(warp)
  const index = meshHandleAt(mesh, toScreen, { x: start.canvasX, y: start.canvasY }, HANDLE_REACH)
  if (index === null) return
  let moved = false
  const place = (pointer: KitPointer, settled: boolean) => {
    moved ||= pointer.x !== start.x || pointer.y !== start.y
    if (moved) env.transform.bend({ ...warp, style: 'custom', mesh: dragMesh(mesh, index, pointer.x - start.x, pointer.y - start.y) }, settled)
  }
  return {
    move: (pointer) => place(pointer, false),
    end: (pointer) => place(pointer, true),
    cancel: () => {
      if (moved) env.transform.bend(warp, true)
    },
  }
}

/** The pointer over the grid: which point it would take, or with a split tool (or Alt) the line it would add. */
export function warpHover(env: PhotoToolEnv, pointer: KitPointer, toScreen: ToScreen, overlay: Overlay) {
  const box = env.transform.box
  if (!box?.warp) return
  const { warp } = box
  const kind = splitHere(warp, box.rect, pointer)
  if (kind) {
    env.setCursor(SPLIT_CURSORS[kind])
    return overlay.draw((context, to) => drawSplit(context, to, warp.mesh, kind, pointer))
  }
  overlay.clear()
  env.setCursor(meshHandleAt(draggable(warp), toScreen, { x: pointer.canvasX, y: pointer.canvasY }, HANDLE_REACH) === null ? null : 'crosshair')
}

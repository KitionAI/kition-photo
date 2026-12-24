import { useCallback, useRef, useState } from 'react'
import { answerOf } from '../answer'
import { createPreview } from '../dialogs/preview'
import type { PhotoInfo } from '../photo'
import type { Interpolation, TransformBox, TransformMode } from './canvas'
import { quadCentre, rectQuad, sameQuad, transformFields, turnedPoint, typedTransform, type BoxTurn, type Point, type Quad, type TransformNumbers } from './canvas/geometry'
import { livePreview, type LivePreview } from './canvas/live'
import { boxMesh, carriedMesh, engineWarp, fitMesh, isUnbent, mapMesh, meshPoint, warpParams, type BoxWarp, type SplitKind, type WarpMesh, type WarpStyle } from './canvas/warp'

type Run = (command: string, params: Record<string, unknown>) => Promise<unknown>

/** The layers that only move, scale, turn and slant: a corner of their own, or a grid, needs pixels. */
const WHOLE_KINDS: ReadonlySet<string> = new Set(['Type', 'Shape'])

/** The engine's command for a box: its source frame and where the corners go, or with Warp on its grid. The selection's own box names no layer. */
export const transformParams = (box: TransformBox) => ({
  ...(box.layer === null ? {} : { layer: box.layer }),
  interpolation: box.interpolation,
  ...(box.warp
    ? warpParams(box.warp, box.rect, box.quad)
    : { frame: { x: box.rect[0], y: box.rect[1], width: box.rect[2] - box.rect[0], height: box.rect[3] - box.rect[1] }, quad: box.quad.map((p) => [p.x, p.y]) }),
})
const commandOf = (params: Record<string, unknown>) => (!('layer' in params) ? 'select.transformSelection' : 'quad' in params ? 'edit.transform' : 'edit.transform.warp')

/** Whether the box leaves its layer as it is. */
const untouched = (box: TransformBox) => (box.warp ? isUnbent(box.warp, box.rect, box.quad) : sameQuad(box.quad, rectQuad(...box.rect)))

/** The person's view of a preview: run, take back (the history state deleted, else undone), the revision. `command` may depend on the values. */
export function previewEngine(command: string | ((params: Record<string, unknown>) => string), run: Run, revision: () => number) {
  return createPreview({
    run: async (params) => {
      const name = typeof command === 'string' ? command : command(params)
      if ((await run(name, params)) === null) throw new Error(`${name} refused`)
    },
    undo: async () => {
      if ((await run('history.deleteState', {})) === null) await run('edit.undo', {})
    },
    revision,
  })
}

const same = (a: TransformBox, b: TransformBox) => a.interpolation === b.interpolation && a.warp === b.warp && sameQuad(a.quad, b.quad) && Math.hypot(a.reference.x - b.reference.x, a.reference.y - b.reference.y) < 1e-6

/** The options bar's Warp numbers, in %. */
export type WarpNumbers = { bend: number; horizontal: number; vertical: number }

/**
 * Free Transform: Cmd+T or Edit › Free Transform (or Edit › Transform's
 * Scale, Rotate, Skew, Distort and Perspective, the same box in that mode) opens a box on the
 * active layer (its selected part when there is a selection) with eight handles, a rotation zone
 * outside and a reference point; Edit › Transform › Warp, or the bar's switch, turns the box into a
 * grid that bends the layer. Every drag previews on the canvas, one history step for the whole box;
 * Enter (or a double click inside, or choosing another tool) commits it, Escape takes it back, and
 * Undo and Redo step through what was done to the box while it is open. An untouched box commits
 * nothing. Select › Transform Selection opens the same box on the selection: the outline changes,
 * no pixel does.
 */
export function useFreeTransform({ info, run, revision, say, redraw, release }: { release: () => void; info: () => PhotoInfo | null | undefined; run: Run; revision: () => number; say: (key: string) => void; redraw: () => void }) {
  const [box, setBox] = useState<TransformBox | null>(null)
  const [linked, setLinked] = useState(true)
  const boxNow = useRef<TransformBox | null>(null)
  const linkedNow = useRef(linked)
  linkedNow.current = linked
  const live = useRef<LivePreview | null>(null)
  // The box as each finished change left it, and what Undo took back; `rest` is the last finished one.
  const past = useRef<TransformBox[]>([])
  const future = useRef<TransformBox[]>([])
  const rest = useRef<TransformBox | null>(null)
  // Only the latest question to the engine about a grid is answered on the box.
  const asked = useRef(0)
  // The revision the box's own last run left: an edit by anyone else after it (a menu command, an
  // agent) means the box's step is no longer the last, so closing leaves the history as it is.
  const ours = useRef<number | null>(null)
  const tracked = useCallback<Run>(
    async (command, params) => {
      const result = await run(command, params)
      ours.current = revision()
      return result
    },
    [run, revision],
  )
  const show = useCallback(
    (next: TransformBox | null, settled: boolean) => {
      boxNow.current = next
      redraw()
      if (settled) setBox(next)
    },
    [redraw],
  )
  /** The box after a change: on the canvas at once, and when `settled` in the bar and a step Undo takes back. */
  const change = useCallback(
    (next: TransformBox, settled: boolean) => {
      asked.current += 1
      show(next, settled)
      if (untouched(next)) live.current?.back()
      else live.current?.push(transformParams(next))
      if (!settled) return
      if (rest.current && !same(rest.current, next)) {
        past.current.push(rest.current)
        future.current = []
      }
      rest.current = next
    },
    [show],
  )
  /** Undo or Redo while the box is open: its last change back (or again); with none left, nothing. */
  const step = useCallback(
    (redo: boolean) => {
      const open = boxNow.current
      const [from, to] = redo ? [future.current, past.current] : [past.current, future.current]
      const next = from.pop()
      if (!open || !next) return
      to.push(rest.current ?? open)
      rest.current = next
      change(next, true)
    },
    [change],
  )
  const enterWarp = (open: TransformBox): TransformBox => ({ ...open, warp: { style: 'custom', bend: 50, horizontal: 0, vertical: 0, upright: false, mesh: boxMesh(open.quad), split: null } })
  const start = useCallback(
    (mode?: TransformMode | 'warp', selection = false) => {
      const open = boxNow.current
      const refused = (whole: boolean) => {
        if (!whole || (mode !== 'warp' && mode !== 'distort' && mode !== 'perspective')) return false
        say('transform.needsPixels')
        return true
      }
      // Edit › Transform › Skew on an open box switches its handles' mode; Warp turns it into a grid, and any other mode back.
      if (open) {
        if (!mode || refused(open.whole)) return true
        if (mode === 'warp') {
          if (!open.warp) change(enterWarp(open), true)
        } else if (mode !== open.mode || open.warp) change({ ...open, mode, warp: null }, true)
        return true
      }
      const now = info()
      const active = now?.layers.find((layer) => layer.id === now.activeLayer)
      if (!now || !active || active.id == null) return false
      const whole = !selection && WHOLE_KINDS.has(active.kind)
      if (refused(whole)) return false
      if (!selection && (active.background || active.locks.position || active.locks.all)) {
        say('transform.locked')
        return false
      }
      const bounds = now.activeBounds
      const selected = now.selectionBounds
      let rect: [number, number, number, number] | null = selection ? (selected ? [selected[0], selected[1], selected[0] + selected[2], selected[1] + selected[3]] : null) : bounds ? [bounds.x0, bounds.y0, bounds.x1, bounds.y1] : null
      if (rect && selected && !selection) rect = [Math.max(rect[0], selected[0]), Math.max(rect[1], selected[1]), Math.min(rect[2], selected[0] + selected[2]), Math.min(rect[3], selected[1] + selected[3])]
      if (!rect || rect[2] <= rect[0] || rect[3] <= rect[1]) {
        say('transform.empty')
        return false
      }
      const quad = rectQuad(...rect)
      ours.current = null
      live.current = livePreview(previewEngine(commandOf, tracked, revision), () => say('transform.failed'))
      const opened: TransformBox = { layer: selection ? null : active.id, whole, rect, quad, reference: quadCentre(quad), mode: mode && mode !== 'warp' ? mode : 'free', interpolation: 'bicubic', warp: null }
      past.current = []
      future.current = []
      rest.current = mode === 'warp' ? enterWarp(opened) : opened
      show(rest.current, true)
      return true
    },
    [change, info, revision, show, tracked, say],
  )
  const update = useCallback(
    (quad: Quad, reference: Point, settled: boolean) => {
      const open = boxNow.current
      if (open) change({ ...open, quad, reference }, settled)
    },
    [change],
  )
  const bend = useCallback(
    (warp: BoxWarp, settled: boolean) => {
      const open = boxNow.current
      if (open) change({ ...open, warp }, settled)
    },
    [change],
  )
  /** The engine's answer to a grid command, on the box if it is still the one that asked. */
  const askMesh = useCallback(
    async (command: string, params: Record<string, unknown>, then: (open: TransformBox & { warp: BoxWarp }, mesh: WarpMesh) => BoxWarp) => {
      const turn = ++asked.current
      const mesh = (answerOf(await run(command, params))?.warp as { mesh?: WarpMesh } | undefined)?.mesh
      const open = boxNow.current
      if (turn === asked.current && mesh && open?.warp) change({ ...open, warp: then(open as TransformBox & { warp: BoxWarp }, mesh) }, true)
    },
    [change, run],
  )
  /** A preset style or its numbers: the engine bends the grid, the canvas shows it. */
  const setPreset = useCallback(
    (patch: Partial<BoxWarp>) => {
      const open = boxNow.current
      if (!open?.warp) return
      const warp = { ...open.warp, split: null, ...patch }
      // The bar shows the new numbers at once; the grid follows with the engine's answer.
      boxNow.current = { ...open, warp }
      setBox(boxNow.current)
      void askMesh('edit.transform.warpGrid', { warp: engineWarp(warp, open.rect), size: 4 }, (now, mesh) => ({ ...now.warp, mesh: carriedMesh(mesh, now.rect, now.quad) }))
    },
    [askMesh],
  )
  const setStyle = useCallback(
    (style: WarpStyle) => {
      const open = boxNow.current
      if (!open?.warp || style === open.warp.style) return
      const { warp } = open
      if (style === 'none') change({ ...open, warp: { ...warp, style: 'custom', mesh: boxMesh(open.quad), split: null } }, true)
      // The grid takes over the preset's bend, one patch with the points to drag.
      else if (style === 'custom') change({ ...open, warp: { ...warp, style, mesh: fitMesh((s, t) => meshPoint(warp.mesh, s, t)) } }, true)
      else setPreset({ style, ...(warp.style === 'custom' ? { bend: 50, horizontal: 0, vertical: 0, upright: false } : {}) })
    },
    [change, setPreset],
  )
  const setGrid = useCallback(
    (size: string) => {
      const open = boxNow.current
      if (open?.warp) void askMesh('edit.transform.warpGrid', { warp: engineWarp({ ...open.warp, style: 'custom' }, open.rect), size }, (now, mesh) => ({ ...now.warp, style: 'custom', mesh }))
    },
    [askMesh],
  )
  const splitAt = useCallback(
    (kind: SplitKind | 'remove', at?: Point) => {
      const open = boxNow.current
      if (!open?.warp) return
      const command = kind === 'remove' ? 'edit.transform.removeWarpSplit' : `edit.transform.splitWarp${kind[0].toUpperCase()}${kind.slice(1)}`
      void askMesh(command, { warp: engineWarp({ ...open.warp, style: 'custom' }, open.rect), ...(at ? { at: [at.x, at.y] } : {}) }, (now, mesh) => ({ ...now.warp, style: 'custom', mesh }))
    },
    [askMesh],
  )
  /** Arms a split tool (the bar's icons), or puts it down. */
  const armSplit = useCallback(
    (split: SplitKind | null) => {
      const open = boxNow.current
      if (!open?.warp) return
      const next = { ...open, warp: { ...open.warp, split } }
      rest.current = next
      show(next, true)
    },
    [show],
  )
  /** Every point of the box, and of its grid, taken somewhere: an arrow key's nudge, a turn, a flip. */
  const map = useCallback(
    (to: (p: Point) => Point) => {
      const open = boxNow.current
      if (!open) return
      const quad = open.quad.map(to) as Quad
      change({ ...open, quad, reference: to(open.reference), warp: open.warp && { ...open.warp, mesh: mapMesh(open.warp.mesh, to) } }, true)
    },
    [change],
  )
  const move = useCallback((dx: number, dy: number) => map((p) => ({ x: p.x + dx, y: p.y + dy })), [map])
  const turn = useCallback(
    (kind: BoxTurn) => {
      const about = boxNow.current?.reference
      if (about) map((p) => turnedPoint(p, about, kind))
    },
    [map],
  )
  const setInterpolation = useCallback(
    (interpolation: Interpolation) => {
      if (boxNow.current) change({ ...boxNow.current, interpolation }, true)
    },
    [change],
  )
  const clear = useCallback(() => {
    live.current = null
    past.current = []
    future.current = []
    rest.current = null
    asked.current += 1
    show(null, true)
  }, [show])
  /** Ends the box: kept (one step, none when untouched) or taken back. */
  const close = useCallback(
    async (keep: boolean) => {
      const open = boxNow.current
      const preview = live.current
      clear()
      try {
        if (!open || !preview) return
        if (ours.current !== null && revision() !== ours.current) return
        if (keep && !untouched(open)) await preview.finish(transformParams(open))
        else await preview.cancel()
      } finally { release() }
    },
    [clear, revision, release],
  )
  /** The options bar's numbers for the open box, and their setter. */
  const fields = box ? transformFields(box.quad, box.rect, box.reference) : null
  const setFields = useCallback(
    (patch: Partial<TransformNumbers>) => {
      const open = boxNow.current
      if (!open) return
      const next = typedTransform(open.quad, open.rect, open.reference, patch, linkedNow.current)
      update(next.quad, next.reference, true)
    },
    [update],
  )
  /** Drops the box without touching the history (the document was replaced). */
  const forget = useCallback(() => {
    clear()
    release()
  }, [clear, release])
  return { box, boxNow, start, update, bend, commit: () => close(true), cancel: () => close(false), step, move, turn, fields, setFields, linked, setLinked, setInterpolation, setStyle, setNumbers: setPreset as (patch: Partial<WarpNumbers & { upright: boolean }>) => void, setGrid, splitAt, armSplit, forget }
}

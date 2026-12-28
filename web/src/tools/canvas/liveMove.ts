/**
 * The Move tool's drag drawn by the engine while the pointer moves: the engine's `dragShow` and
 * `dragEnd` (`bindings/wasm`, see its `drag.rs`) show the document with the moving layers, or the
 * selected pixels, already at the pointer, so stacking, blend modes, masks and layer styles look
 * as the release leaves them. Offsets go one at a time, once per animation frame, and only the
 * latest: a fast pointer never queues up work in the engine. The release runs the tool's command
 * as before; Escape ends the preview, and the canvas draws the area again from the document.
 */
import type { RasterRect } from '@kition/base/editor'
import { areaOf } from './stroke.ts'

/** What moves: the selected layers, or the active layer's selected `pixels`; with `copy` a duplicate. */
export type MoveRequest = { pixels?: boolean; copy?: boolean }

/** What a live move needs from the editor: the engine's calls and the canvas's repaint. */
export type MoveEngine = {
  /** `dragShow`: the area to draw again, `[x0, y0, x1, y1]`. */
  show: (request: string, dx: number, dy: number) => Promise<ArrayLike<number>>
  /** `dragEnd`: the area the preview covered. */
  end: () => Promise<ArrayLike<number>>
  /** Draws `area` of the canvas again from the engine. */
  repaint: (area: RasterRect) => Promise<unknown>
  /** Runs `callback` before the next frame is drawn (`requestAnimationFrame`). */
  frame?: (callback: () => void) => void
}

export type LiveMove = {
  /** The drag is at (`dx`, `dy`) whole pixels from where it began. */
  to: (dx: number, dy: number) => void
  /** The offset the canvas shows now. */
  readonly shown: { x: number; y: number }
  /** Whether the engine shows no preview (it refused the move, or a step failed). */
  readonly failed: boolean
  /** Ends the preview: after the command that moves for good (`committed`), or without one, which draws the area again. */
  close: (committed: boolean) => Promise<void>
}

/** Begins showing `request`; `drawn` is called after each offset is on the canvas, and once when the preview stops. */
export function liveMove(engine: MoveEngine, request: MoveRequest, drawn: () => void): LiveMove {
  const frame = engine.frame ?? ((callback: () => void) => void requestAnimationFrame(callback))
  const asked = JSON.stringify(request)
  let shown = { x: 0, y: 0 }
  let next: { x: number; y: number } | null = null
  let busy: Promise<void> | null = null
  let scheduled = false
  let broken = false
  let closed = false
  const schedule = () => {
    if (scheduled) return
    scheduled = true
    frame(() => {
      scheduled = false
      pump()
    })
  }
  const pump = () => {
    if (busy || broken || closed || !next) return
    const at = next
    next = null
    busy = (async () => {
      const area = areaOf(await engine.show(asked, at.x, at.y))
      if (area && !closed) await engine.repaint(area)
      shown = at
    })()
      .catch(() => {
        broken = true
      })
      .finally(() => {
        busy = null
        if (!closed) drawn()
        if (next) schedule()
      })
  }
  return {
    to(dx, dy) {
      if (broken || closed || (next ? next.x === dx && next.y === dy : !busy && shown.x === dx && shown.y === dy)) return
      next = { x: dx, y: dy }
      schedule()
    },
    get shown() {
      return shown
    },
    get failed() {
      return broken
    },
    async close(committed) {
      closed = true
      next = null
      while (busy) await busy
      const area = areaOf(await engine.end().catch(() => null))
      if (area && !committed) await engine.repaint(area).catch(() => undefined)
    },
  }
}

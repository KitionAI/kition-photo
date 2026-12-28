/**
 * The view state's shape and timing, without the SDK (`viewState.ts` uses them; a unit test runs
 * them): `{ v: 1, camera, ...Photo's own fields }`, written a pause after the view rests.
 */
import type { KitViewState } from '@kition/base/editor'

export type Camera = { x: number; y: number; zoom: number }

/** How long the view rests before it is written, ms. */
export const VIEW_STATE_PAUSE_MS = 1000

const finite = (value: unknown): value is number => typeof value === 'number' && Number.isFinite(value)

/** The camera a kept view names, or null for none or a malformed one. */
export function cameraOf(state: unknown): Camera | null {
  const camera = (state as { v?: unknown; camera?: { x?: unknown; y?: unknown; zoom?: unknown } } | null)?.camera
  if ((state as { v?: unknown } | null)?.v !== 1 || !camera) return null
  return finite(camera.x) && finite(camera.y) && finite(camera.zoom) && camera.zoom > 0 ? { x: camera.x, y: camera.y, zoom: camera.zoom } : null
}

/** The view as the host keeps it: the engine's part with the camera beside it; null for nothing. */
export function withCamera(engine: KitViewState | undefined, camera: Camera | null): KitViewState {
  const state = engine?.state ?? null
  if (!camera) return engine ?? { state: null }
  const merged = { ...(state ?? { v: 1 }), v: 1, camera: { x: camera.x, y: camera.y, zoom: camera.zoom } }
  return engine?.bytes ? { state: merged, bytes: engine.bytes } : { state: merged }
}

/**
 * Puts a kept view back. The camera goes back as soon as the canvas is laid out (it fits the image
 * first), without waiting for the engine's part: that command stands in line behind the first
 * render, and a person may have zoomed by then. `show` answers false while the canvas is not laid
 * out; `open` is false once the document is no longer the one shown. Resolves when both are done.
 */
export async function putBackView(camera: Camera | null, restore: () => Promise<unknown>, show: (camera: Camera) => boolean, open: () => boolean, frame: (run: () => void) => unknown = (run) => requestAnimationFrame(run)): Promise<void> {
  const placed = new Promise<void>((resolve) => {
    let tries = 0
    const place = () => {
      if (camera && open() && !show(camera) && (tries += 1) < 120) frame(place)
      else resolve()
    }
    place()
  })
  await restore().catch(() => undefined)
  await placed
}

type Timers = { setTimeout: (run: () => void, ms: number) => unknown; clearTimeout: (handle: unknown) => void }

/**
 * Writes the view a pause after it last changed, at once when asked (the page goes away). Nothing
 * is written before `ready` (the kept view is back), so an opening view never overwrites it.
 */
export function viewWriter(write: () => void, timers: Timers = { setTimeout: (run, ms) => globalThis.setTimeout(run, ms), clearTimeout: (handle) => globalThis.clearTimeout(handle as number) }) {
  let timer: unknown = null
  let ready = false
  return {
    ready() {
      ready = true
    },
    moved() {
      if (!ready) return
      if (timer != null) timers.clearTimeout(timer)
      timer = timers.setTimeout(() => {
        timer = null
        write()
      }, VIEW_STATE_PAUSE_MS)
    },
    now() {
      if (timer != null) timers.clearTimeout(timer)
      timer = null
      if (ready) write()
    },
    close() {
      if (timer != null) timers.clearTimeout(timer)
      timer = null
      ready = false
    },
  }
}


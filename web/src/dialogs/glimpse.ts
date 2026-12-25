/**
 * A dialog's values on the canvas without running its command: the engine tries the command out on
 * a copy (`glimpseShow`, `bindings/wasm` `glimpse.rs`) and the canvas draws that copy. The document
 * and its history stay as they are until OK runs the command, once; Cancel only drops the copy.
 *
 * While a value moves (`move`) the engine works out what the canvas shows, at the size it shows it,
 * the latest value first and one at a time, so the picture follows the slider. Once it rests
 * (`show`) the whole is worked out at full size: what the canvas shows then is what OK leaves.
 */
import { END_GRACE_MS, paramsKey, serially, type Preview } from './preview.ts'

export type GlimpseEngine = {
  /** Shows what the dialog's commands would leave, the document staying as it is; `moving`: only as the canvas shows it now. Throws when the engine refuses. */
  show: (params: Record<string, unknown>, moving: boolean) => Promise<unknown>
  /** Shows the document again; `kept`: its commands ran with the values shown. */
  end: (kept: boolean) => Promise<unknown>
  /** Runs the dialog's commands on the document, as one step; throws when refused. */
  run: (params: Record<string, unknown>) => Promise<unknown>
  /** Draws the canvas, and waits until it shows what the engine shows. */
  paint: () => Promise<unknown>
  /** Shows the rest of the editor (the panels) the document as it is. */
  refresh: () => Promise<unknown>
  /** Runs `callback` before the next frame is drawn (`requestAnimationFrame`). */
  frame: (callback: () => void) => void
}

export type GlimpsePreview = Preview & {
  /** Shows values that are still moving. */
  move: (params: Record<string, unknown>) => void
  /** Whether the canvas follows moving values (the engine showed the last ones). */
  readonly follows: boolean
}

/** The commands a glimpse shows: the ones that change pixels or what the layers draw, and nothing an editor's panel must list meanwhile. */
export function glimpses(command: string) {
  return ['filter.', 'image.adjustments.', 'layer.layerStyle.', 'layer.newAdjustmentLayer.', 'layer.newFillLayer.'].some((family) => command.startsWith(family)) && command !== 'filter.lastFilter'
}

export function createGlimpse(engine: GlimpseEngine, schedule: (task: () => void, ms: number) => unknown = setTimeout, unschedule: (handle: unknown) => void = (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>)): GlimpsePreview {
  // The values on the canvas at full size, by their key.
  let shown: string | null = null
  let open = false
  let pendingEnd: unknown = null
  let next: Record<string, unknown> | null = null
  let moving: Promise<void> | null = null
  let follows = false
  const cancelEnd = () => {
    if (pendingEnd !== null) unschedule(pendingEnd)
    pendingEnd = null
  }
  const pump = async () => {
    while (next && open) {
      await new Promise<void>((drawn) => engine.frame(drawn))
      const params = next
      next = null
      if (!params || !open) continue
      try {
        shown = null
        await engine.show(params, true)
        follows = true
        // Newer values are waiting: these are drawn all the same, or a steady drag would show nothing.
        if (open) await engine.paint()
      } catch {
        // Not every filter shows at a smaller size: the values are shown once they rest.
        follows = false
      }
    }
  }
  /** Until no moving value is on its way to the canvas. */
  const still = async () => {
    next = null
    while (moving) await moving
  }
  const close = async (kept: boolean) => {
    open = false
    await still()
    shown = null
    await engine.end(kept)
    await engine.paint()
  }
  const drop = () =>
    serially(async () => {
      if (open) await close(false)
    })
  return {
    get shown() {
      return shown !== null
    },
    get follows() {
      return follows
    },
    move(params) {
      if (!open || pendingEnd !== null) return
      next = params
      moving ??= pump().finally(() => {
        moving = null
      })
    },
    show(params) {
      cancelEnd()
      open = true
      return serially(async () => {
        const key = paramsKey(params)
        if (!open || shown === key) return
        await engine.show(params, false)
        // Values that moved on meanwhile have their own picture on its way.
        if (!moving) shown = key
        await engine.paint()
      })
    },
    end() {
      cancelEnd()
      pendingEnd = schedule(() => {
        pendingEnd = null
        void drop()
      }, END_GRACE_MS)
    },
    drop() {
      cancelEnd()
      return drop()
    },
    commit(params) {
      cancelEnd()
      return serially(async () => {
        await still()
        await engine.run(params)
        await close(true)
        await engine.refresh()
      })
    },
  }
}

/** What the canvas shows: its area of the image in whole pixels, and how many of the image's pixels one of its own stands for. */
export type GlimpseView = { area: [number, number, number, number]; reduction: number }

/** The view of a canvas `width` x `height` CSS pixels at `zoom` from (`x`, `y`), on a screen of `density` device pixels to one. */
export function glimpseView(view: { x: number; y: number; zoom: number; width: number; height: number }, density: number): GlimpseView {
  const drawn = view.zoom * density
  return {
    area: [Math.floor(view.x), Math.floor(view.y), Math.ceil(view.x + view.width / view.zoom), Math.ceil(view.y + view.height / view.zoom)],
    reduction: drawn < 1 ? Math.max(1, Math.floor(1 / drawn)) : 1,
  }
}

/** A value slower than this is followed at half the pixels from then on. */
const SLOW_MS = 110
const FEWEST_PIXELS = 250_000

/** How many pixels a moving value is worked out at: as many as the canvas has, fewer once that proves too slow to follow. */
export function pixelBudget() {
  let pixels = Infinity
  return {
    get pixels() {
      return pixels
    },
    /** A value took `ms` at `reduction` of `view`. */
    took(ms: number, view: GlimpseView, reduction: number) {
      if (ms <= SLOW_MS) return
      const [x0, y0, x1, y1] = view.area
      pixels = Math.max(FEWEST_PIXELS, ((x1 - x0) * (y1 - y0)) / (reduction * reduction) / 2)
    },
  }
}

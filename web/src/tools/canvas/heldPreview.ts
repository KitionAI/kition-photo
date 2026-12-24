import type { KitOverlay } from './common'

type Draw = Parameters<KitOverlay['draw']>[0]

/**
 * A gesture's preview kept on the canvas while the pointer is down. The shared canvas clears the
 * overlay when an earlier edit's pixels arrive, which may be in the middle of the next drag: what
 * that drag had drawn (a path's anchor, a marquee) was gone until the pointer moved again. Here the
 * last drawing is known, and `again` puts it back; `let go` (the release) leaves the overlay to the
 * canvas, whose clearing then hands over to the engine's pixels.
 */
export type HeldPreview = { overlay: KitOverlay; again: () => void; letGo: () => void }

export function holdPreview(overlay: KitOverlay, nextFrame: (run: () => void) => unknown = (run) => requestAnimationFrame(run)): HeldPreview {
  let last: Draw | null = null
  let holding = true
  let waiting = false
  return {
    overlay: {
      ...overlay,
      draw(draw) {
        if (holding) last = draw
        overlay.draw(draw)
      },
      clear() {
        last = null
        // A bare overlay, as tests drive a tool with, may have no `clear`.
        ;(overlay as Partial<KitOverlay>).clear?.()
      },
    },
    // Once a frame however often it is asked, after whatever cleared the overlay in this one.
    again() {
      if (!last || waiting) return
      waiting = true
      nextFrame(() => {
        waiting = false
        if (last) overlay.draw(last)
      })
    },
    letGo() {
      holding = false
      last = null
    },
  }
}

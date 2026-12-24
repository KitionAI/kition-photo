import type { KitTool } from '@kition/sdk/editor'

type Viewport = Parameters<KitTool['begin']>[1]['viewport']
type View = { x: number; y: number; zoom: number }
/** The parts of the shared viewport this corrects, and what it reads for that. */
export type Placed = {
  readonly view: View
  readonly canvas: { getBoundingClientRect: () => { left: number; top: number } }
  /** The view as it is drawn, its top left on a whole device pixel. */
  place: (view: View) => View
  toScreen: (x: number, y: number) => { x: number; y: number }
  toImage: (clientX: number, clientY: number) => { x: number; y: number }
}

const corrected = new WeakSet<object>()

/**
 * Makes `viewport` map every point between the canvas and the image the same way, and answers it.
 * The shared viewport (@kition/sdk 0.2.12) takes a negative coordinate for one in a frozen pane
 * even where nothing is frozen, and then leaves the view's origin out: what a tool drew across the
 * image's left or top edge came out stretched, and a drag that left the canvas on that side
 * jumped. A photo has no frozen panes. This goes when the pinned SDK has the correction.
 */
export function plainViewport(viewport: Viewport): Viewport {
  if (corrected.has(viewport)) return viewport
  corrected.add(viewport)
  const placed = viewport as unknown as Placed
  placed.toScreen = (x, y) => {
    const shown = placed.place(placed.view)
    return { x: (x - shown.x) * shown.zoom, y: (y - shown.y) * shown.zoom }
  }
  placed.toImage = (clientX, clientY) => {
    const shown = placed.place(placed.view)
    const { left, top } = placed.canvas.getBoundingClientRect()
    return { x: shown.x + (clientX - left) / shown.zoom, y: shown.y + (clientY - top) / shown.zoom }
  }
  return viewport
}

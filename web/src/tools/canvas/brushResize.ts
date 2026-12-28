import type { KitPointer } from '@kition/base/editor'
import { drawReadout, type KitGesture, type KitOverlay, type KitViewport } from './common'
import { resizedBrush, type BrushTip } from './brushTip'

/** The tip's colour while it is resized, as strong as its hardness. */
const TIP_COLOR = '255, 0, 0'
const TIP_ALPHA = 0.43

/**
 * The brush changed on the canvas: a drag with Ctrl and Alt held sets its size left and right (the
 * circle's edge follows the pointer) and its hardness up and down (down is harder), and paints
 * nothing. The circle stays where the press was, tinted as the tip lays paint, with the numbers by
 * the pointer. `hardness` null: the tool has none.
 */
export function brushResizeGesture(
  tip: BrushTip,
  start: KitPointer,
  { overlay, viewport }: { overlay: KitOverlay; viewport: KitViewport },
  labels: { diameter: string; hardness: string },
  change: (tip: BrushTip) => void,
  done: () => void,
): KitGesture {
  const zoom = viewport.view.zoom || 1
  const show = (now: BrushTip, pointer: KitPointer) =>
    overlay.draw((context, toScreen) => {
      const centre = toScreen(start.x, start.y)
      const radius = Math.max(1, (now.size / 2) * viewport.view.zoom)
      const tint = context.createRadialGradient(centre.x, centre.y, 0, centre.x, centre.y, radius)
      const solid = Math.min(0.999, (now.hardness ?? 100) / 100)
      tint.addColorStop(0, `rgba(${TIP_COLOR}, ${TIP_ALPHA})`)
      tint.addColorStop(solid, `rgba(${TIP_COLOR}, ${TIP_ALPHA})`)
      tint.addColorStop(1, `rgba(${TIP_COLOR}, 0)`)
      context.beginPath()
      context.arc(centre.x, centre.y, radius, 0, Math.PI * 2)
      context.fillStyle = tint
      context.fill()
      context.setLineDash([])
      context.lineWidth = 2.5
      context.strokeStyle = 'rgba(0, 0, 0, 0.55)'
      context.stroke()
      context.lineWidth = 1
      context.strokeStyle = 'rgba(255, 255, 255, 0.9)'
      context.stroke()
      const at = toScreen(pointer.x, pointer.y)
      drawReadout(context, [`${labels.diameter} ${now.size} px`, ...(now.hardness == null ? [] : [`${labels.hardness} ${now.hardness} %`])], at)
    })
  let shown = tip
  show(tip, start)
  const move = (pointer: KitPointer) => {
    const next = resizedBrush(tip, pointer.x - start.x, (pointer.y - start.y) * zoom)
    if (next.size !== shown.size || next.hardness !== shown.hardness) change(next)
    shown = next
    show(next, pointer)
  }
  return {
    move,
    end: (pointer) => {
      move(pointer)
      overlay.clear()
      done()
    },
    cancel: () => {
      change(tip)
      done()
    },
  }
}

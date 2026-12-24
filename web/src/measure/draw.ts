import { accent } from '../tools/canvas/common'
import { HANDLE_AT } from '../tools/canvas/geometry'
import type { PhotoSymmetry } from '../photo'
import type { MeasureView, Pt } from './marks'

type ToScreen = (x: number, y: number) => { x: number; y: number }

/** A line readable on any picture: white over a dark halo. */
function haloed(context: CanvasRenderingContext2D) {
  context.setLineDash([])
  context.lineWidth = 3
  context.strokeStyle = 'rgba(0, 0, 0, 0.6)'
  context.stroke()
  context.lineWidth = 1
  context.strokeStyle = '#ffffff'
  context.stroke()
}

/** The ruler's line, its second arm, and a small cross at each end. */
function drawRuler(context: CanvasRenderingContext2D, toScreen: ToScreen, view: MeasureView) {
  if (!view.ruler) return
  const { start, end, protractor } = view.ruler
  const at = (p: Pt) => toScreen(p[0], p[1])
  const from = at(start)
  context.beginPath()
  for (const arm of [end, ...(protractor ? [protractor] : [])]) {
    const to = at(arm)
    context.moveTo(from.x, from.y)
    context.lineTo(to.x, to.y)
  }
  for (const point of [start, end, ...(protractor ? [protractor] : [])]) {
    const { x, y } = at(point)
    context.moveTo(x - 6, y)
    context.lineTo(x + 6, y)
    context.moveTo(x, y - 6)
    context.lineTo(x, y + 6)
  }
  haloed(context)
}

/** The count groups' marks, each with its number. */
function drawCounts(context: CanvasRenderingContext2D, toScreen: ToScreen, view: MeasureView) {
  for (const group of view.counts) {
    if (group.hidden) continue
    // The sizes are in points, as type's: the smallest label (8 pt) still reads.
    context.font = `600 ${Math.round((group.labelSize * 4) / 3)}px system-ui, sans-serif`
    context.textBaseline = 'bottom'
    context.setLineDash([])
    group.points.forEach((point, index) => {
      const { x, y } = toScreen(point[0], point[1])
      const radius = 2 + group.markerSize * 1.5
      context.beginPath()
      context.arc(x, y, radius, 0, Math.PI * 2)
      context.fillStyle = group.color
      context.fill()
      context.lineWidth = 1
      context.strokeStyle = 'rgba(255, 255, 255, 0.9)'
      context.stroke()
      // The number reads on its own colour too: a thin light outline around it.
      context.lineWidth = 3
      context.lineJoin = 'round'
      context.strokeText(String(index + 1), x + radius + 2, y)
      context.fillText(String(index + 1), x + radius + 2, y)
    })
  }
}

/** The slices' frames with their numbers: a person's in the accent colour, the automatic ones between them grey; the chosen one with handles. */
function drawSlices(context: CanvasRenderingContext2D, toScreen: ToScreen, view: MeasureView) {
  const own = accent()
  context.font = '600 10px system-ui, sans-serif'
  context.textBaseline = 'middle'
  const ordered = [...view.slices].sort((a, b) => Number(a.origin !== 'auto') - Number(b.origin !== 'auto') || Number(a.number === view.chosen) - Number(b.number === view.chosen))
  for (const slice of ordered) {
    if (view.autoHidden && slice.origin === 'auto') continue
    const { x, y, width, height } = slice.frame
    const a = toScreen(x, y)
    const b = toScreen(x + width, y + height)
    const auto = slice.origin === 'auto'
    const chosen = slice.number === view.chosen
    const left = Math.round(a.x) + 0.5
    const top = Math.round(a.y) + 0.5
    context.setLineDash(auto ? [3, 3] : [])
    context.lineWidth = chosen ? 2 : 1
    context.strokeStyle = auto ? 'rgba(130, 130, 140, 0.8)' : own
    context.strokeRect(left, top, Math.round(b.x - a.x), Math.round(b.y - a.y))
    context.setLineDash([])
    const text = String(slice.number).padStart(2, '0')
    context.fillStyle = auto ? 'rgba(130, 130, 140, 0.9)' : own
    context.fillRect(left, top, context.measureText(text).width + 8, 14)
    context.fillStyle = '#ffffff'
    context.fillText(text, left + 4, top + 7.5)
    if (!chosen) continue
    context.lineWidth = 1
    for (const [s, t] of Object.values(HANDLE_AT)) {
      const hx = Math.round(a.x + (b.x - a.x) * s - 3.5) + 0.5
      const hy = Math.round(a.y + (b.y - a.y) * t - 3.5) + 0.5
      context.fillStyle = '#ffffff'
      context.fillRect(hx, hy, 7, 7)
      context.strokeStyle = '#1b1b1f'
      context.strokeRect(hx, hy, 7, 7)
    }
  }
}

/** The measuring tools whose marks the canvas shows. */
export const MEASURE_TOOLS: ReadonlySet<string> = new Set(['Ruler', 'Count', 'Slice', 'SliceSelect'])

/** What the chosen measuring tool keeps in the document, over the image. */
export function drawMeasures(context: CanvasRenderingContext2D, toScreen: ToScreen, view: MeasureView, tool: string) {
  if (tool === 'Ruler') drawRuler(context, toScreen, view)
  else if (tool === 'Count') drawCounts(context, toScreen, view)
  else if (tool === 'Slice' || tool === 'SliceSelect') drawSlices(context, toScreen, view)
}

/** The tools whose strokes a painting symmetry mirrors. */
export const SYMMETRY_TOOLS: ReadonlySet<string> = new Set(['Brush', 'Pencil', 'Eraser'])

/** The painting symmetry's axes across the image (the engine's directions: upright, level, both, or diagonal, turned by `rotation`). A path's own outline is the path tools'. */
export function drawSymmetry(context: CanvasRenderingContext2D, toScreen: ToScreen, symmetry: PhotoSymmetry, size: { width: number; height: number }) {
  if (!symmetry.center) return
  const [cx, cy] = symmetry.center
  const initial = symmetry.mode === 'horizontal' ? 0 : symmetry.mode === 'diagonal' ? 45 : 90
  const turn = ((initial + (symmetry.rotation ?? 0)) * Math.PI) / 180
  const reach = size.width + size.height
  const a = toScreen(0, 0)
  const b = toScreen(size.width, size.height)
  context.save()
  context.beginPath()
  context.rect(a.x, a.y, b.x - a.x, b.y - a.y)
  context.clip()
  context.beginPath()
  for (const angle of symmetry.mode === 'dual' ? [turn, turn + Math.PI / 2] : [turn]) {
    const from = toScreen(cx - Math.cos(angle) * reach, cy - Math.sin(angle) * reach)
    const to = toScreen(cx + Math.cos(angle) * reach, cy + Math.sin(angle) * reach)
    context.moveTo(from.x, from.y)
    context.lineTo(to.x, to.y)
  }
  context.lineWidth = 3
  context.setLineDash([])
  context.strokeStyle = 'rgba(0, 0, 0, 0.3)'
  context.stroke()
  context.lineWidth = 1
  context.strokeStyle = accent()
  context.stroke()
  context.restore()
}

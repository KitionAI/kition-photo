import type { KitPointer, KitTool } from '@kition/base/editor'
import { shapeStyle } from '../options'
import { SOFT_EDGE, dashed, lineDrag, rectArea, rectDrag, type Area, type PhotoToolEnv, type ToScreen } from './common'
import { snap45 } from './geometry'
import { linePoints, shapeBox, tracePoints, traceShape, type ShapeKind } from './shapePreview'

/** What each shape tool asks `shape.add` for, beyond its box, fill, and stroke (upstream's `shape_geometry`). */
function kind(id: string, env: PhotoToolEnv): ShapeKind {
  const o = env.options
  if (id === 'Rectangle') return o.radius > 0 ? { kind: 'roundedRectangle', radii: o.radius } : { kind: 'rectangle' }
  if (id === 'EllipseShape') return { kind: 'ellipse' }
  if (id === 'Triangle') return { kind: 'polygon', sides: 3 }
  return { kind: 'polygon', sides: Math.max(3, o.sides) }
}

/** Fills and strokes the traced shape as the options bar says, as the engine will, under its outline. */
function paintShape(context: CanvasRenderingContext2D, env: PhotoToolEnv, zoom: number) {
  const { shapeFill, strokeWidth } = env.options
  if (shapeFill) {
    context.fillStyle = env.foreground
    context.fill()
  }
  if (strokeWidth > 0) {
    context.setLineDash([])
    context.lineJoin = 'miter'
    context.lineWidth = strokeWidth * zoom
    context.strokeStyle = env.background
    context.stroke()
  }
  dashed(context)
}

/** How many screen pixels a document pixel takes. */
const zoomOf = (toScreen: ToScreen) => Math.abs(toScreen(1, 0).x - toScreen(0, 0).x)

/**
 * Rectangle, Ellipse, Triangle, Polygon, and Custom Shape: a drag makes a shape layer, filled with
 * the foreground colour and stroked with the background colour as the options bar says, and shows it
 * meanwhile (Shift squares it, Alt draws it from its middle).
 */
export function shapeTool(id: string, env: PhotoToolEnv): KitTool {
  const style = () => shapeStyle(env.options, env.foreground, env.background)
  return rectDrag(
    id,
    'crosshair',
    (area, start) => {
      if (area.width < 1 || area.height < 1) return false
      const frame = { x: area.x, y: area.y, width: area.width, height: area.height }
      const appearance = style()
      // The engine owns stroke bounds, including miter joins that extend beyond half the width.
      const damage = appearance.stroke ? null : rectArea(area, SOFT_EDGE)
      if (id === 'CustomShape') void env.run('shape.presets.place', { preset: env.options.customShape, frame, keepAspect: start.shift, ...appearance }, damage)
      else void env.run('shape.add', { ...kind(id, env), frame, ...appearance }, damage)
    },
    {
      area: (start, pointer) => {
        const [x, y, width, height] = shapeBox(start, pointer, pointer.shift, pointer.alt)
        return { x, y, width, height }
      },
      show: (context, toScreen, { x, y, width, height }: Area) => {
        // A custom shape's outline is the engine's: its box shows until the release.
        traceShape(context, toScreen, id === 'CustomShape' ? { kind: 'rectangle' } : kind(id, env), [x, y, width, height])
        if (id === 'CustomShape') dashed(context)
        else paintShape(context, env, zoomOf(toScreen))
      },
    },
  )
}

/** The Line tool: a drag makes a line shape layer, and shows it as wide as it will be (Shift snaps it to 45°). */
export function lineTool(env: PhotoToolEnv): KitTool {
  const weight = () => Math.max(1, env.options.weight)
  const endOf = (start: KitPointer, end: KitPointer) => (end.shift ? snap45(start, end) : { x: end.x, y: end.y })
  return lineDrag(
    'Line',
    'crosshair',
    (start, pointer) => {
      const end = endOf(start, pointer)
      if (Math.hypot(end.x - start.x, end.y - start.y) < 1) return
      void env.run('shape.add', { kind: 'line', from: [start.x, start.y], to: [end.x, end.y], strokeWidth: weight(), ...shapeStyle(env.options, env.foreground, env.background) })
    },
    (context, toScreen, start, pointer) => {
      context.beginPath()
      tracePoints(context, toScreen, linePoints(start, endOf(start, pointer), weight()))
      paintShape(context, env, zoomOf(toScreen))
    },
  )
}

// The Pen, Path Selection and Direct Selection edit paths: `pathTools.ts`.
export { directSelectionTool, pathSelectionTool, penTool } from './pathTools'

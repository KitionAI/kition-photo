import type { Point } from './geometry.ts'

/** A box as [x, y, width, height]. */
export type Box = readonly [number, number, number, number]

/** The box of a shape dragged from `start` to `end`: Shift makes it as wide as high, Alt draws it from its middle. */
export function shapeBox(start: Point, end: Point, square: boolean, centred: boolean): Box {
  let w = end.x - start.x, h = end.y - start.y
  if (square) {
    const most = Math.max(Math.abs(w), Math.abs(h))
    w = most * (w < 0 ? -1 : 1)
    h = most * (h < 0 ? -1 : 1)
  }
  const x = centred ? start.x - w : start.x, y = centred ? start.y - h : start.y
  if (centred) {
    w *= 2
    h *= 2
  }
  return [Math.round(Math.min(x, x + w)), Math.round(Math.min(y, y + h)), Math.round(Math.abs(w)), Math.round(Math.abs(h))]
}

/** A polygon of `sides` in the box, its first corner at the top (the engine's polygon). */
export function polygonPoints([x, y, w, h]: Box, sides: number): Point[] {
  const count = Math.min(100, Math.max(3, Math.round(sides)))
  return Array.from({ length: count }, (_, index) => {
    const angle = -Math.PI / 2 + (Math.PI * 2 * index) / count
    return { x: x + w / 2 + (w / 2) * Math.cos(angle), y: y + h / 2 + (h / 2) * Math.sin(angle) }
  })
}

/** The four corners of a line `weight` wide (the engine draws a line as a filled bar). */
export function linePoints(from: Point, to: Point, weight: number): Point[] {
  const dx = to.x - from.x, dy = to.y - from.y
  const length = Math.hypot(dx, dy) || 1
  const nx = (-dy / length) * (weight / 2), ny = (dx / length) * (weight / 2)
  return [
    { x: from.x + nx, y: from.y + ny },
    { x: to.x + nx, y: to.y + ny },
    { x: to.x - nx, y: to.y - ny },
    { x: from.x - nx, y: from.y - ny },
  ]
}

/** The shape a tool draws in a box, as `shape.add` takes it. */
export type ShapeKind = { kind: 'rectangle' } | { kind: 'roundedRectangle'; radii: number } | { kind: 'ellipse' } | { kind: 'polygon'; sides: number }

/** Traces the shape in `box` (document pixels) as the engine will draw it. */
export function traceShape(context: CanvasRenderingContext2D, toScreen: (x: number, y: number) => Point, shape: ShapeKind, box: Box) {
  const [x, y, w, h] = box
  const a = toScreen(x, y), b = toScreen(x + w, y + h)
  context.beginPath()
  if (shape.kind === 'ellipse') context.ellipse((a.x + b.x) / 2, (a.y + b.y) / 2, Math.abs(b.x - a.x) / 2, Math.abs(b.y - a.y) / 2, 0, 0, Math.PI * 2)
  else if (shape.kind === 'polygon') tracePoints(context, toScreen, polygonPoints(box, shape.sides))
  else {
    const zoom = w > 0 ? Math.abs(b.x - a.x) / w : 1
    const radius = shape.kind === 'roundedRectangle' ? Math.min(shape.radii, w / 2, h / 2) * zoom : 0
    context.roundRect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y), radius)
  }
}

/** Traces a closed outline through document points. */
export function tracePoints(context: CanvasRenderingContext2D, toScreen: (x: number, y: number) => Point, points: readonly Point[]) {
  points.forEach((point, index) => {
    const p = toScreen(point.x, point.y)
    if (index === 0) context.moveTo(p.x, p.y)
    else context.lineTo(p.x, p.y)
  })
  context.closePath()
}

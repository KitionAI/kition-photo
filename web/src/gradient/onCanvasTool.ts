import type { KitPointer } from '@kition/base/editor'
import { accent, type KitGesture, type PhotoToolEnv, type ToScreen } from '../tools/canvas/common'
import type { LivePreview } from '../tools/canvas/live'
import { dragGradient, gradientGrab, gradientPoint, midpointAt, stopOf, withStop, type CanvasGradient, type GradientEdit, type GradientGrab } from './onCanvas'

/** The active gradient fill layer's gradient on the canvas, and what of it is in the hand. */
export type GradientView = { gradient: CanvasGradient | null; grab: GradientGrab | null }
export const NO_GRADIENT: GradientView = { gradient: null, grab: null }

/** The gradient on the canvas as the Gradient tool reaches it. */
export type GradientControl = {
  get: () => GradientView
  /** Shows a gradient under way; the engine's own is not read again until `done`. */
  show: (view: GradientView) => void
  done: () => void
  /** Until the gradient of the drag before is read from the engine, or null when it is known already. */
  reading: () => Promise<void> | null
  /** Asks for a stop's colour (the Color Picker). */
  recolor: (gradient: CanvasGradient, stop: number) => void
}

/** How far (screen pixels) a press runs before it is a drag. */
const DRAG_AFTER_PX = 2

const screenOf = (pointer: KitPointer) => ({ x: pointer.canvasX, y: pointer.canvasY })

/** The part of the gradient under the pointer, if any. */
export function gradientUnder(env: PhotoToolEnv, pointer: KitPointer, toScreen: ToScreen): GradientGrab | null {
  const gradient = env.gradient?.get().gradient
  return gradient ? gradientGrab(gradient, toScreen, screenOf(pointer)) : null
}

/**
 * A press on the active gradient fill layer's gradient: an end, a stop or a midpoint is dragged, the
 * line moves the whole gradient, and a click on the line adds a stop there. The picture follows; a
 * drag is one history step.
 */
export function gradientEditGesture(env: PhotoToolEnv, grab: GradientGrab, start: KitPointer, zoom: number): KitGesture | void {
  const control = env.gradient
  const gradient = control?.get().gradient
  if (!control || !gradient) return
  let live: LivePreview | null = null
  let edit: GradientEdit | null = null
  let dragged = false
  const place = (pointer: KitPointer) => {
    dragged ||= Math.hypot(pointer.clientX - start.clientX, pointer.clientY - start.clientY) >= DRAG_AFTER_PX
    if (!dragged) return
    edit = dragGradient(gradient, grab, start, pointer, zoom, pointer.shift)
    if (edit) control.show({ gradient: edit.after, grab: edit.grab })
  }
  control.show({ gradient, grab })
  return {
    move: (pointer) => {
      place(pointer)
      if (!edit) return
      live ??= env.preview(edit.command)
      live.push(edit.params)
    },
    cancel: () => {
      control.show({ gradient, grab: null })
      void Promise.resolve(live?.cancel()).then(() => control.done())
    },
    end: async (pointer) => {
      place(pointer)
      if (edit) {
        control.show({ gradient: edit.after, grab: null })
        if (live) await live.finish(edit.params)
        else await env.run(edit.command, edit.params)
      } else if (grab.part === 'line') {
        // Shown at once, so the second press of a double click takes the new stop.
        control.show({ gradient: withStop(gradient, grab.at), grab: null })
        await env.run('gradient.fill.stop', { layer: gradient.layer, action: 'add', location: grab.at })
      } else control.show({ gradient, grab: null })
      control.done()
    },
  }
}

/** A double click on a stop, or on an end for the stop there: its colour. */
export function gradientDoubleClick(env: PhotoToolEnv, pointer: KitPointer, toScreen: ToScreen) {
  const gradient = env.gradient?.get().gradient
  const grab = gradientUnder(env, pointer, toScreen)
  const stop = gradient && grab ? stopOf(gradient, grab) : null
  if (gradient && stop !== null) env.gradient?.recolor(gradient, stop)
}

/** The cursor over the gradient: a stop to take, or a place on the line where a click adds one. */
export function gradientHover(env: PhotoToolEnv, pointer: KitPointer, toScreen: ToScreen) {
  const grab = gradientUnder(env, pointer, toScreen)
  env.setCursor(!grab ? null : grab.part === 'line' ? 'copy' : 'grab')
}

/** Strokes the path white on a dark halo. */
function halo(context: CanvasRenderingContext2D, width = 1.5, color = '#ffffff') {
  context.lineWidth = width + 1.5
  context.strokeStyle = 'rgba(0, 0, 0, 0.4)'
  context.stroke()
  context.lineWidth = width
  context.strokeStyle = color
  context.stroke()
}

/** The gradient over the picture: its shape (a circle, a diamond, the mirrored half), the line, the midpoints, the ends and the colour stops. */
export function drawGradient(context: CanvasRenderingContext2D, toScreen: ToScreen, { gradient, grab }: GradientView) {
  if (!gradient) return
  const from = toScreen(gradient.from.x, gradient.from.y)
  const to = toScreen(gradient.to.x, gradient.to.y)
  const dx = to.x - from.x, dy = to.y - from.y
  context.save()
  context.setLineDash([])
  context.beginPath()
  if (gradient.style === 'radial' || gradient.style === 'angle') context.arc(from.x, from.y, Math.hypot(dx, dy), 0, Math.PI * 2)
  else if (gradient.style === 'diamond') {
    context.moveTo(to.x, to.y)
    context.lineTo(from.x - dy, from.y + dx)
    context.lineTo(from.x - dx, from.y - dy)
    context.lineTo(from.x + dy, from.y - dx)
    context.closePath()
  } else if (gradient.style === 'reflected') {
    context.setLineDash([5, 4])
    context.moveTo(from.x, from.y)
    context.lineTo(from.x - dx, from.y - dy)
  }
  halo(context)
  context.setLineDash([])
  context.beginPath()
  context.moveTo(from.x, from.y)
  context.lineTo(to.x, to.y)
  halo(context)
  const held = (part: GradientGrab['part'], index?: number) => grab?.part === part && (index === undefined || (grab as { index?: number }).index === index)
  for (let index = 0; index + 1 < gradient.stops.length; index += 1) {
    const at = midpointAt(gradient, index)
    if (at === null) continue
    const middle = gradientPoint(gradient, at)
    const p = toScreen(middle.x, middle.y)
    context.beginPath()
    context.moveTo(p.x, p.y - 4.5)
    context.lineTo(p.x + 4.5, p.y)
    context.lineTo(p.x, p.y + 4.5)
    context.lineTo(p.x - 4.5, p.y)
    context.closePath()
    context.fillStyle = held('midpoint', index) ? accent() : '#ffffff'
    context.fill()
    context.lineWidth = 1
    context.strokeStyle = 'rgba(0, 0, 0, 0.65)'
    context.stroke()
  }
  for (const [p, part] of [[from, 'from'], [to, 'to']] as const) {
    context.beginPath()
    context.arc(p.x, p.y, 8, 0, Math.PI * 2)
    halo(context, 2, held(part) ? accent() : '#ffffff')
  }
  gradient.stops.forEach((stop, index) => {
    const place = gradientPoint(gradient, stop.at)
    const p = toScreen(place.x, place.y)
    context.beginPath()
    context.arc(p.x, p.y, 5, 0, Math.PI * 2)
    context.fillStyle = stop.color
    context.fill()
    halo(context, 1.5, held('stop', index) ? accent() : '#ffffff')
  })
  context.restore()
}

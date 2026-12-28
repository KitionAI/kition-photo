import type { KitPointer } from '@kition/base/editor'
import { hexToRgb } from '../../color/colorMath'
import { toolParams } from '../options'
import type { KitGesture, KitOverlay, PhotoToolEnv } from './common'

type Rgb = [number, number, number]

/** The ring's middle radius and width, and the gap between its halves (radians), in screen pixels. */
const RING = 15
const RING_WIDTH = 6
const RING_GAP = 0.14

const css = ([r, g, b]: Rgb) => `rgb(${r}, ${g}, ${b})`

/** A ring about the pointer: the colour under it above, the one it replaces below. */
function drawRing(context: CanvasRenderingContext2D, at: { x: number; y: number }, picked: Rgb, before: Rgb) {
  context.save()
  context.setLineDash([])
  context.lineCap = 'butt'
  for (const [from, to, color] of [[Math.PI + RING_GAP, Math.PI * 2 - RING_GAP, picked], [RING_GAP, Math.PI - RING_GAP, before]] as const) {
    context.beginPath()
    context.arc(at.x, at.y, RING, from, to)
    context.lineWidth = RING_WIDTH + 3
    context.strokeStyle = 'rgba(0, 0, 0, 0.55)'
    context.stroke()
    context.lineWidth = RING_WIDTH + 1.5
    context.strokeStyle = '#ffffff'
    context.stroke()
    context.lineWidth = RING_WIDTH
    context.strokeStyle = css(color)
    context.stroke()
  }
  context.restore()
}

/** The latest press for each colour: an earlier press's answer that comes after it is not used. */
const latest = { foreground: 0, background: 0 }

/**
 * The Eyedropper's press and the drag after it (also Alt with a painting tool): the foreground
 * colour, or the background's, follows the colour under the pointer, sampled as the options bar
 * says, with a ring that compares it with the colour before. Escape gives that colour back.
 */
export function eyedropperGesture(env: PhotoToolEnv, start: KitPointer, overlay: KitOverlay, background = false): KitGesture {
  const target = background ? 'background' : 'foreground'
  const press = ++latest[target]
  const before = (hexToRgb(background ? env.background : env.foreground) ?? [0, 0, 0]) as Rgb
  let picked: Rgb | null = null
  let pointer = start
  let next: KitPointer | null = null
  let asking = false
  let dropped = false
  const show = () => {
    if (picked && !dropped) overlay.draw((context, toScreen) => picked && drawRing(context, toScreen(pointer.x, pointer.y), picked, before))
  }
  // One question at a time: a fast drag asks again for the latest place only.
  const ask = () => {
    if (asking || !next || dropped) return
    const at = next
    next = null
    const x = Math.floor(at.x), y = Math.floor(at.y)
    const { width, height } = env.documentSize
    if (x < 0 || y < 0 || x >= width || y >= height) return
    asking = true
    void env.query<number[]>('file.sampleColor', { x, y, ...toolParams('Eyedropper', env.options) }).then((rgba) => {
      asking = false
      if (dropped || press !== latest[target]) return
      if (rgba) {
        picked = [0, 1, 2].map((channel) => Math.round(rgba[channel] * 255)) as Rgb
        env.pick(picked, background)
        if (!released) show()
      }
      ask()
    })
  }
  let released = false
  const sample = (at: KitPointer) => {
    pointer = at
    next = at
    show()
    ask()
  }
  sample(start)
  return {
    move: sample,
    end: (at) => {
      released = true
      pointer = at
      next = at
      ask()
      overlay.clear()
    },
    cancel: () => {
      dropped = true
      if (picked) env.pick(before, background)
    },
  }
}

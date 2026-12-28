import type { KitPointer, KitTool } from '@kition/base/editor'
import type { PhotoToolId } from '../catalog'
import { selectionModeFor, toolParams } from '../options'
import { NO_REPAINT, accentTint, clipToDocument, dashed, strokeArea, tracePolyline, type KitGesture, type PhotoToolEnv } from './common'
import { lockAxis, snap45 } from './geometry'
import { NO_GRADIENT, gradientDoubleClick, gradientEditGesture, gradientHover, gradientUnder } from '../../gradient/onCanvasTool'
import { picksColour } from '../altPicks'
import { toEngine } from '../../engineColor'
import type { LivePreview } from './live'
import { LIVE_COMMANDS, timedPoint } from './stroke'
import { eyedropperGesture } from './eyedropper'

/** Brush-like tools with no colour of their own show their reach in the accent at this opacity while painting. */
const REACH_ALPHA = 0.35
const ERASE_TINT = '#f3f3f6'

/** Tools that paint the foreground colour, and preview in it. */
const COLOURED = new Set(['Brush', 'Pencil', 'MixerBrush', 'ColorReplacement'])
/** Tools that sample from a source set with Alt-click. */
const SOURCED = new Set(['CloneStamp', 'Healing'])

/** The tools with the airbrush switch, and how often (ms) a resting one sprays. */
const AIRBRUSHED = new Set(['Brush', 'Eraser'])
const AIRBRUSH_EVERY_MS = 50

/** Half the crosshair on the Clone Stamp's source (screen pixels). */
const SOURCE_MARK = 7

/** The crosshair where the Clone Stamp and the Healing Brush copy from. */
function drawSourceMark(context: CanvasRenderingContext2D, source: { x: number; y: number }) {
  // On whole pixels, so its thin lines stay thin.
  const at = { x: Math.floor(source.x) + 0.5, y: Math.floor(source.y) + 0.5 }
  context.beginPath()
  context.moveTo(at.x - SOURCE_MARK, at.y)
  context.lineTo(at.x + SOURCE_MARK, at.y)
  context.moveTo(at.x, at.y - SOURCE_MARK)
  context.lineTo(at.x, at.y + SOURCE_MARK)
  context.setLineDash([])
  context.lineWidth = 3
  context.strokeStyle = 'rgba(0, 0, 0, 0.65)'
  context.stroke()
  context.lineWidth = 1
  context.strokeStyle = '#ffffff'
  context.stroke()
}

/** What a tool adds to its stroke besides the brush options, or null when the press is not a stroke (Alt-click sets a source). */
function strokeExtras(id: string, env: PhotoToolEnv, start: KitPointer): Record<string, unknown> | null {
  if (COLOURED.has(id)) return { color: toEngine(env.foreground) }
  // The Eraser takes no colour: on a locked layer it paints the background colour, the engine's.
  if (id === 'Eraser') return { erase: true }
  if (!SOURCED.has(id)) return {}
  if (start.alt) {
    env.setCloneSource({ x: start.x, y: start.y })
    return null
  }
  if (!env.cloneSource) {
    // Nothing to copy from yet: say how to set the source, instead of painting nothing in silence.
    env.say?.('clone.noSource')
    return null
  }
  // The source keeps its offset from the brush's first point; with Aligned on, from the first point
  // of the first stroke since the source was set, so a later stroke goes on with the same picture.
  const kept = env.options.aligned ? env.cloneOffset?.current : null
  const offset = kept ?? { x: Math.round(env.cloneSource.x - start.x), y: Math.round(env.cloneSource.y - start.y) }
  return { offset: [offset.x, offset.y] }
}

/**
 * Where the last brush stroke of the document ended, as [x, y, pressure] (a Shift-click
 * draws a straight stroke from there): shared by every brush tool and layer; the editor forgets it
 * when another document opens (`forgetStrokeEnd`).
 */
let strokeEnd: number[] | null = null

export function forgetStrokeEnd() {
  strokeEnd = null
}


/**
 * The one factory every brush-like tool shares: it collects the stroke's points and runs
 * `command` with the tool's options (`toolParams`) and its own extras. While the pointer moves the
 * engine paints the stroke so far (`env.liveStroke`), for the commands it
 * can preview; for the others, or when the preview cannot run, a line of the brush's width marks
 * the stroke until the release paints it. The release runs the command once with every point;
 * Escape drops the stroke. Shift keeps a drag to the axis it set out along (after 3 screen pixels)
 * and a Shift-press starts with a straight line from the last stroke's end; Alt picks the
 * foreground colour on the tools that have no Alt of their own. With the airbrush on, the paint
 * builds up while the pointer rests: the stroke's points carry their time, and a resting pointer
 * adds one every `AIRBRUSH_EVERY_MS`.
 */
export function brushTool(id: PhotoToolId, command: string, env: PhotoToolEnv): KitTool {
  return {
    id,
    cursor: 'crosshair',
    begin: (start, context) => {
      if (picksColour(id, start)) return eyedropperGesture(env, start, context.overlay)
      const { overlay, viewport } = context
      const size = env.options.size
      const extras = strokeExtras(id, env, start)
      if (!extras) return
      // The options as the press found them: the preview and the commit paint with the same.
      const params = { ...toolParams(id, env.options), ...extras }
      const from = start.shift && strokeEnd ? strokeEnd : null
      const airbrush = env.options.airbrush && AIRBRUSHED.has(id)
      const pressed = performance.now()
      const pointAt = (x: number, y: number, pressure: number, time = airbrush ? Math.round(performance.now() - pressed) : 0) => (airbrush ? timedPoint(x, y, pressure, time) : [x, y, pressure])
      const points: number[][] = from ? [pointAt(from[0], from[1], from[2], 0), pointAt(start.x, start.y, start.pressure, 0)] : [pointAt(start.x, start.y, start.pressure, 0)]
      // Shift's lock: from where the drag (or Shift, pressed mid-drag) began.
      let origin: { x: number; y: number } | null = null
      let locked: 'h' | 'v' | null = null
      const segment = (a: readonly number[], b: readonly number[]) =>
        overlay.add((canvas, toScreen) => {
          const p = toScreen(a[0], a[1])
          const q = toScreen(b[0], b[1])
          clipToDocument(canvas, toScreen, env.documentSize)
          canvas.lineCap = id === 'Pencil' ? 'square' : 'round'
          canvas.lineJoin = 'round'
          canvas.lineWidth = Math.max(1, size * viewport.view.zoom)
          canvas.strokeStyle = COLOURED.has(id) ? env.foreground : id === 'Eraser' ? ERASE_TINT : accentTint(REACH_ALPHA)
          canvas.beginPath()
          canvas.moveTo(p.x, p.y)
          canvas.lineTo(q.x, q.y)
          canvas.stroke()
        })
      // The line of the points so far, when the engine shows no preview (from the press, or from
      // where it stopped).
      const drawLine = () => points.forEach((point, index) => segment(points[Math.max(0, index - 1)], point))
      const live = LIVE_COMMANDS.has(command) && env.liveStroke ? env.liveStroke(command, { points: points.map((point) => [...point]), ...params }, viewport, drawLine) : null
      if (!live) drawLine()
      const offset = SOURCED.has(id) ? (extras.offset as [number, number]) : null
      /** Where the stroke copies from, while the engine shows it (else the stroke's own line has the overlay). */
      const markSource = (at: { x: number; y: number }) => {
        if (offset && live && !live.failed) overlay.draw((canvas, toScreen) => drawSourceMark(canvas, toScreen(at.x + offset[0], at.y + offset[1])))
      }
      markSource(start)
      const lastPoint = () => points[points.length - 1]
      const place = (pointer: KitPointer, zoom: number) => {
        if (!pointer.shift) {
          origin = null
          locked = null
          return { x: pointer.x, y: pointer.y }
        }
        const last = lastPoint()
        origin ??= { x: last[0], y: last[1] }
        const held = lockAxis(origin, pointer, zoom, locked)
        locked = held.locked
        return held.point
      }
      const add = (point: number[]) => {
        const previous = lastPoint()
        points.push(point)
        if (live && !live.failed) live.add(point)
        else segment(previous, point)
      }
      // The airbrush sprays on where the pointer rests.
      let resting: ReturnType<typeof setTimeout> | undefined
      const rest = () => {
        if (!airbrush) return
        clearTimeout(resting)
        resting = setTimeout(() => {
          const [x, y, pressure] = lastPoint()
          add(pointAt(x, y, pressure))
          rest()
        }, AIRBRUSH_EVERY_MS)
      }
      rest()
      return {
        move: (pointer, now) => {
          const at = place(pointer, now.viewport.view.zoom)
          add(pointAt(at.x, at.y, pointer.pressure))
          markSource(at)
          rest()
        },
        cancel: () => {
          clearTimeout(resting)
          void live?.close(false)
        },
        end: (pointer, now) => {
          clearTimeout(resting)
          // Release may be newer than the last move; a click must still produce only one dab.
          const at = place(pointer, now.viewport.view.zoom)
          const last = lastPoint()
          if (at.x !== last[0] || at.y !== last[1]) add(pointAt(at.x, at.y, pointer.pressure))
          strokeEnd = lastPoint()
          if (offset) {
            if (live && !live.failed) overlay.clear()
            if (env.cloneOffset) env.cloneOffset.current = env.options.aligned ? { x: offset[0], y: offset[1] } : null
          }
          // Effects on this layer, its group or a clipped layer can extend beyond the brush tip.
          const damage = env.hasLayerEffects ? null : strokeArea(points, size)
          if (!live) return env.run(command, { points, ...params }, damage)
          // The seed the preview drew its jitter with goes to the commit, so the release changes nothing on screen.
          return live.settled
            .then((added) => env.run(command, { points, ...params, ...added }, damage))
            .then((ran) => live.close(ran), () => live.close(false))
        },
      }
    },
  }
}

/** A tool whose Alt-press picks the foreground colour (Paint Bucket, Gradient) and otherwise does its own. */
export function withAltPick(id: PhotoToolId, tool: KitTool, env: PhotoToolEnv): KitTool {
  return { ...tool, begin: (pointer, context) => (picksColour(id, pointer) ? eyedropperGesture(env, pointer, context.overlay) : tool.begin(pointer, context)) }
}

/** How often (ms) Quick Selection grows the selection during a drag. */
const QUICK_EVERY_MS = 120

/**
 * Quick Selection: brushes a selection on (Alt brushes it off). The selection grows while the
 * drag runs (the editor previews `select.quick` with the points so far, one history step for the
 * stroke); a click runs it once.
 */
export function quickSelectionTool(env: PhotoToolEnv): KitTool {
  return {
    id: 'QuickSelection',
    cursor: 'crosshair',
    begin: (start, { overlay, viewport }) => {
      const points: number[][] = [[Math.round(start.x), Math.round(start.y)]]
      const mode = selectionModeFor('QuickSelection', 'add', start)
      const params = () => ({ points: points.map((point) => [...point]), ...toolParams('QuickSelection', env.options), mode })
      let live: LivePreview | null = null
      let shownAt = 0
      // The ants stay on screen from the press until the stroke's last step has run (each step
      // takes the one before away first, which would blink them out for a moment).
      const release = env.holdSelection?.() ?? (() => undefined)
      const draw = () =>
        overlay.draw((context, toScreen) => {
          clipToDocument(context, toScreen, env.documentSize)
          tracePolyline(context, toScreen, points)
          context.lineCap = 'round'
          context.lineJoin = 'round'
          context.lineWidth = Math.max(1, env.options.size * viewport.view.zoom)
          context.strokeStyle = accentTint(REACH_ALPHA)
          context.stroke()
        })
      draw()
      return {
        move: (pointer) => {
          points.push([Math.round(pointer.x), Math.round(pointer.y)])
          draw()
          const now = Date.now()
          if (now - shownAt < QUICK_EVERY_MS) return
          shownAt = now
          live ??= env.preview('select.quick')
          live.push(params())
        },
        cancel: () => void (live ? live.cancel() : Promise.resolve()).finally(release),
        end: (pointer) => {
          const x = Math.round(pointer.x), y = Math.round(pointer.y)
          const last = points[points.length - 1]
          if (x !== last[0] || y !== last[1]) points.push([x, y])
          if (live) void live.finish(params()).then(() => overlay.clear()).finally(release)
          else void env.run('select.quick', params(), NO_REPAINT).finally(release)
        },
      }
    },
  }
}

/** A click that runs `command` at the pixel under the pointer (Paint Bucket, Magic Eraser). */
export function clickFill(id: string, command: string, params: () => Record<string, unknown>, env: PhotoToolEnv): KitTool {
  return {
    id,
    cursor: 'crosshair',
    begin: (pointer) => void env.run(command, { x: Math.floor(pointer.x), y: Math.floor(pointer.y), ...params() }),
  }
}

/** How often (ms) the Gradient shows the gradient under the drag. */
const GRADIENT_EVERY_MS = 60

/**
 * The Gradient: a drag makes a Gradient Fill layer of the current gradient (upstream's live
 * "Gradient"), or with "Classic gradient" paints it into the pixels; a targeted mask, alpha channel
 * or Quick Mask is painted either way, as it holds no layers. The gradient shows while the
 * drag runs (the editor previews the command with the line so far, one
 * history step for the drag); Shift holds it to 45° steps, Escape takes it away. While a gradient
 * fill layer is selected its gradient stays on the canvas: a press on it edits it
 * (`gradientEditGesture`), and a drag elsewhere draws that gradient again instead of a second one,
 * also when it follows so soon that the engine is still making the first.
 */
export function gradientTool(env: PhotoToolEnv): KitTool {
  return {
    id: 'Gradient',
    cursor: 'crosshair',
    begin: (start, { overlay, viewport }) => {
      const known = () => (env.options.gradientClassic ? null : (env.gradient?.get().gradient ?? null))
      let selected = known()
      const grab = selected && gradientUnder(env, start, (x, y) => viewport.toScreen(x, y))
      if (grab) return gradientEditGesture(env, grab, start, viewport.view.zoom)
      const commandOf = () => (selected ? 'gradient.fill.set' : env.options.gradientClassic || !env.paintsLayer() ? 'paint.gradient' : 'gradient.fill.add')
      let command = commandOf()
      const endOf = (pointer: KitPointer) => (pointer.shift ? snap45(start, pointer) : { x: pointer.x, y: pointer.y })
      const params = (pointer: KitPointer) => {
        const end = endOf(pointer)
        const line = { from: [start.x, start.y], to: [end.x, end.y] }
        return selected ? { layer: selected.layer, ...line } : { ...line, ...toolParams('Gradient', env.options) }
      }
      let live: LivePreview | null = null
      let shownAt = 0
      let latest: KitPointer | null = null
      let later: ReturnType<typeof setTimeout> | null = null
      const show = () => {
        later = null
        if (!latest || waits) return
        shownAt = Date.now()
        live ??= env.preview(command)
        live.push(params(latest))
      }
      const stop = () => {
        if (later) clearTimeout(later)
        later = null
        latest = null
      }
      const line = (pointer: KitPointer) => {
        const end = endOf(pointer)
        // The gradient drawn again moves with its stops; a new one is a line until it is there.
        if (!waits) env.gradient?.show(selected ? { gradient: { ...selected, from: { x: start.x, y: start.y }, to: end }, grab: { part: 'to' } } : NO_GRADIENT)
        if (selected) return
        overlay.draw((context, toScreen) => {
          tracePolyline(context, toScreen, [
            [start.x, start.y],
            [end.x, end.y],
          ])
          dashed(context)
        })
      }
      /** The gradient on the canvas is the document's again, once the drag's last run is in. */
      const settled = (run: Promise<unknown> | undefined) => void Promise.resolve(run).then(() => env.gradient?.done())
      const finish = (pointer: KitPointer) => {
        if (Math.hypot(pointer.x - start.x, pointer.y - start.y) < 1) {
          if (selected) env.gradient?.show({ gradient: selected, grab: null })
          return settled(live?.cancel())
        }
        if (selected) env.gradient?.show({ gradient: { ...selected, from: { x: start.x, y: start.y }, to: endOf(pointer) }, grab: null })
        settled(live ? live.finish(params(pointer)) : env.run(command, params(pointer)))
      }
      // The drag before has not shown its gradient yet: this one is a line until it has.
      const before = selected || env.options.gradientClassic ? null : (env.gradient?.reading() ?? null)
      let waits = before !== null
      let released: KitPointer | null = null
      void before?.then(() => {
        waits = false
        selected = known()
        command = commandOf()
        if (released) return finish(released)
        if (!latest) return
        overlay.clear()
        line(latest)
        show()
      })
      return {
        move: (pointer) => {
          line(pointer)
          if (Math.hypot(pointer.x - start.x, pointer.y - start.y) < 1) return
          latest = pointer
          // At most one run per interval; the last position of a fast drag still shows.
          const wait = GRADIENT_EVERY_MS - (Date.now() - shownAt)
          if (wait <= 0) show()
          else later ??= setTimeout(show, wait)
        },
        cancel: () => {
          stop()
          overlay.clear()
          if (waits) return
          if (selected) env.gradient?.show({ gradient: selected, grab: null })
          settled(live?.cancel())
        },
        end: (pointer) => {
          stop()
          overlay.clear()
          released = pointer
          if (!waits) finish(pointer)
        },
      }
    },
    hover: (pointer, { viewport }) => {
      if (!env.options.gradientClassic) gradientHover(env, pointer, (x, y) => viewport.toScreen(x, y))
    },
    leave: () => env.setCursor(null),
    doubleClick: (pointer, { viewport }) => {
      if (!env.options.gradientClassic) gradientDoubleClick(env, pointer, (x, y) => viewport.toScreen(x, y))
    },
  }
}

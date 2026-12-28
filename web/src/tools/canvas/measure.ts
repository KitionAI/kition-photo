import type { KitPointer, KitTool } from '@kition/base/editor'
import { NO_MEASURES, countAt, dragRuler, rulerPart, rulerReading, sliceAt, slicesOf, type MeasureView, type Pt, type RulerLine, type SliceFrame, type SliceMark } from '../../measure/marks'
import { HIT_RADIUS, NO_REPAINT, drawReadout, rectDrag, type PhotoToolEnv } from './common'
import { dragCrop, handleAt, handleCursor, rectQuad, snap45, type Handle, type Quad } from './geometry'

/**
 * The measuring tools: the Ruler's line, the Count tool's marks and the slices stay on the canvas
 * (`measure/draw.ts`) and are dragged there; a release runs the engine's command once.
 */
const NONE = (): MeasureView => NO_MEASURES
const viewOf = (env: PhotoToolEnv) => env.measures?.get() ?? NONE()
const show = (env: PhotoToolEnv, patch: Partial<MeasureView>) => env.measures?.set({ ...viewOf(env), ...patch })

/**
 * The Ruler: a drag measures; an end drags to its new place, the line moves whole, and Alt from an
 * end pulls a second arm that measures the angle between the two. Shift holds 45° steps.
 */
export function rulerTool(env: PhotoToolEnv): KitTool {
  const partAt = (pointer: KitPointer, zoom: number) => {
    const { ruler } = viewOf(env)
    return ruler ? rulerPart(ruler, [pointer.x, pointer.y], HIT_RADIUS / zoom) : null
  }
  return {
    id: 'Ruler',
    cursor: 'crosshair',
    begin: (start, { overlay, viewport }) => {
      const zoom = viewport?.view.zoom || 1
      const before = viewOf(env).ruler
      const grabbed = partAt(start, zoom)
      const snapped = (pointer: KitPointer): Pt => {
        const at = env.snap ? env.snap.point({ x: pointer.x, y: pointer.y }, zoom) : pointer
        return [at.x, at.y]
      }
      const press = snapped(start)
      let from: RulerLine = { start: press, end: press }
      let part: 'start' | 'end' | 'protractor' | 'line' = 'end'
      if (before && start.alt && (grabbed === 'start' || grabbed === 'end')) {
        // The end pressed becomes the corner of the angle.
        from = grabbed === 'end' ? { start: before.end, end: before.start, protractor: press } : { ...before, protractor: press }
        part = 'protractor'
      } else if (before && grabbed) {
        from = before
        part = grabbed
      }
      const fresh = from !== before
      let ruler = from
      const place = (pointer: KitPointer) => {
        let to = snapped(pointer)
        // Shift holds the dragged end to 45° from the line's other end.
        if (pointer.shift && part !== 'line') {
          const pivot = part === 'start' ? from.end : from.start
          const held = snap45({ x: pivot[0], y: pivot[1] }, { x: to[0], y: to[1] })
          to = [held.x, held.y]
        }
        ruler = dragRuler(from, part, to, pointer.x - start.x, pointer.y - start.y)
        show(env, { ruler })
        const { length, angle } = rulerReading(ruler)
        overlay.draw((context) => drawReadout(context, `${Math.round(length * 10) / 10} px   ${Math.round(angle * 10) / 10}°`, { x: pointer.canvasX, y: pointer.canvasY }))
      }
      const stop = () => {
        env.snap?.done()
        ;(overlay as Partial<typeof overlay>).clear?.()
      }
      return {
        move: place,
        cancel: () => {
          stop()
          show(env, { ruler: before })
        },
        end: (pointer) => {
          place(pointer)
          stop()
          const run = Math.hypot(pointer.x - start.x, pointer.y - start.y)
          if (run < 1 || (fresh && part === 'end' && rulerReading(ruler).length < 1)) return show(env, { ruler: before })
          void env.run('image.analysis.rulerTool', { ...ruler }, NO_REPAINT).then((ran) => ran || show(env, { ruler: before }))
        },
      }
    },
    hover: (pointer, { viewport }) => {
      const part = partAt(pointer, viewport.view.zoom || 1)
      env.setCursor(part === 'line' ? 'move' : part ? 'grab' : null)
    },
    leave: () => env.setCursor(null),
  }
}

/** The Count tool: a click adds a mark, a drag moves one, Alt-click takes one away. */
export function countTool(env: PhotoToolEnv): KitTool {
  const markAt = (pointer: KitPointer, zoom: number) => countAt(viewOf(env).counts, [pointer.x, pointer.y], (HIT_RADIUS + 2) / zoom)
  return {
    id: 'Count',
    cursor: 'crosshair',
    begin: (start, { viewport }) => {
      const at = { x: Math.round(start.x), y: Math.round(start.y) }
      const mark = markAt(start, viewport?.view.zoom || 1)
      if (!mark) return void (start.alt ? undefined : env.run('count.add', at, NO_REPAINT))
      if (start.alt) return void env.run('count.remove', { ...mark }, NO_REPAINT)
      const before = viewOf(env).counts
      const moved = (pointer: KitPointer): Pt => {
        const from = before[mark.group].points[mark.index]
        return [Math.round(from[0] + pointer.x - start.x), Math.round(from[1] + pointer.y - start.y)]
      }
      const place = (to: Pt) => show(env, { counts: before.map((group, g) => (g === mark.group ? { ...group, points: group.points.map((point, index) => (index === mark.index ? to : point)) } : group)) })
      return {
        move: (pointer) => place(moved(pointer)),
        cancel: () => show(env, { counts: before }),
        end: (pointer) => {
          const to = moved(pointer)
          const from = before[mark.group].points[mark.index]
          if (Math.hypot(to[0] - from[0], to[1] - from[1]) < 1) return show(env, { counts: before })
          place(to)
          void env.run('count.move', { ...mark, to }, NO_REPAINT).then((ran) => ran || show(env, { counts: before }))
        },
      }
    },
    hover: (pointer, { viewport }) => env.setCursor(markAt(pointer, viewport.view.zoom || 1) ? (pointer.alt ? 'not-allowed' : 'grab') : null),
    leave: () => env.setCursor(null),
  }
}

/** Slice: the dragged area becomes a user slice; its frame stays until the slice itself shows. */
export function sliceTool(env: PhotoToolEnv): KitTool {
  return {
    id: 'Slice',
    cursor: 'crosshair',
    begin: (pressed, context) => rectDrag('Slice', 'crosshair', (area) => {
      if (area.width < 1 || area.height < 1) return false
      void env.run('slice.new', { frame: { x: area.x, y: area.y, width: area.width, height: area.height } }, NO_REPAINT).then(() => context.overlay.clear())
    }).begin(pressed, context),
  }
}

const quadOf = ({ x, y, width, height }: SliceFrame) => rectQuad(x, y, x + width, y + height)
const rounded = (frame: SliceFrame): SliceFrame => {
  const x = Math.round(frame.x)
  const y = Math.round(frame.y)
  return { x, y, width: Math.max(1, Math.round(frame.x + frame.width) - x), height: Math.max(1, Math.round(frame.y + frame.height) - y) }
}

/**
 * Slice Select: a press chooses the slice under it (one a person drew before the automatic ones)
 * and a drag moves it; the chosen slice's handles size it. Delete takes it away.
 */
export function sliceSelectTool(env: PhotoToolEnv): KitTool {
  /** The chosen slice's handle under the pointer. */
  const handleOf = (pointer: KitPointer, toScreen: (x: number, y: number) => { x: number; y: number }): { slice: SliceMark; handle: Handle } | null => {
    const view = viewOf(env)
    const slice = view.slices.find((item) => item.number === view.chosen)
    if (!slice) return null
    const handle = handleAt(quadOf(slice.frame).map((p) => toScreen(p.x, p.y)) as Quad, null, { x: pointer.canvasX, y: pointer.canvasY }, false)
    return handle && handle !== 'inside' ? { slice, handle } : null
  }
  return {
    id: 'SliceSelect',
    cursor: 'default',
    begin: (start, { viewport }) => {
      const sized = handleOf(start, (x, y) => viewport.toScreen(x, y))
      const all = viewOf(env)
      const shown = all.slices
      const reachable = all.autoHidden ? shown.filter((item) => item.origin !== 'auto') : shown
      // Without the editor's store (a tool driven on its own) the engine says where the slices are.
      const listed = env.measures ? null : env.query('slice.list').then(slicesOf)
      const slice = sized?.slice ?? sliceAt(reachable, [start.x, start.y])
      if (env.measures && !slice) return void show(env, { chosen: null })
      if (slice) show(env, { chosen: slice.number })
      const frameAt = (from: SliceFrame, pointer: KitPointer): SliceFrame => {
        const by = { x: Math.round(pointer.x) - Math.round(start.x), y: Math.round(pointer.y) - Math.round(start.y) }
        if (!sized) return { ...from, x: from.x + by.x, y: from.y + by.y }
        return rounded(dragCrop({ ...from, angle: 0 }, sized.handle, { x: 0, y: 0 }, by, { shift: pointer.shift }, null))
      }
      const place = (frame: SliceFrame) => slice && show(env, { slices: shown.map((item) => (item.number === slice.number ? { ...item, frame } : item)) })
      return {
        move: (pointer) => void (slice && place(frameAt(slice.frame, pointer))),
        cancel: () => show(env, { slices: shown }),
        end: async (pointer) => {
          const target = slice ?? sliceAt((await listed) ?? [], [start.x, start.y])
          if (!target) return
          const frame = frameAt(target.frame, pointer)
          if (JSON.stringify(frame) === JSON.stringify({ ...target.frame })) return show(env, { slices: shown })
          place(frame)
          if (!(await env.run('slice.set', { number: target.number, frame: { x: frame.x, y: frame.y, width: frame.width, height: frame.height } }, NO_REPAINT))) show(env, { slices: shown })
        },
      }
    },
    hover: (pointer, { viewport }) => {
      const sized = handleOf(pointer, (x, y) => viewport.toScreen(x, y))
      env.setCursor(sized ? handleCursor(sized.handle, 0) : sliceAt(viewOf(env).slices, [pointer.x, pointer.y]) ? 'move' : null)
    },
    leave: () => env.setCursor(null),
  }
}

/** Delete with a slice chosen: it goes (an automatic slice cannot). True when the key was the slice's. */
export async function deleteChosenSlice(env: Pick<PhotoToolEnv, 'measures' | 'run'>): Promise<void> {
  const view = env.measures?.get()
  if (view?.chosen == null) return
  const slice = view.slices.find((item) => item.number === view.chosen)
  if (!slice || slice.origin === 'auto') return
  if (await env.run('slice.delete', { number: slice.number }, NO_REPAINT)) env.measures?.set({ ...env.measures.get(), chosen: null })
}

import type { KitPointer, KitTool } from '@kition/base/editor'
import { NO_REPAINT, accent, dashed, drawReadout, type KitGesture, type KitViewport, type PhotoToolEnv, type TransformBox } from './common'
import { constrainEight, dragTransform, handleAt, handleCursor, isParallelogram, quadAngle, quadCentre, rectQuad, transformFields, type Handle, type Point, type Quad } from './geometry'
import type { LiveMove } from './liveMove'
import { boxAround, layersInFrame, movingLayers, pressTakes, type MoveLayer } from './moveChoice'
import { drawMovedAnts } from './select'
import { warpGesture, warpHover } from './warpTool'
import type { Box } from '../../guides/snap'

type Overlay = Parameters<KitTool['begin']>[1]['overlay']
type ToScreen = (x: number, y: number) => Point

/** How far (screen pixels) a press runs before it is a drag: an Alt-click copies nothing, a click on an empty place draws no frame. */
const DRAG_AFTER_PX = 2

/** Whether a press or a hover picks the layer under the pointer: Auto-Select, or Cmd held while it is off. */
const picksLayer = (env: PhotoToolEnv, pointer: KitPointer) => env.options.autoSelect !== pointer.meta

/** The layer (or, as the options bar asks, the group) under the pointer, or null. */
async function layerUnder(env: PhotoToolEnv, pointer: KitPointer): Promise<number | null> {
  const at = { x: Math.floor(pointer.x), y: Math.floor(pointer.y), target: env.options.autoSelectTarget }
  return (await env.query<{ layer: number | null }>('layer.pickAt', { ...at, select: false }))?.layer ?? null
}

/** The Show Transform Controls handle under a press on the active layer's box, or null. */
function boxHandle(env: PhotoToolEnv, pointer: KitPointer, toScreen: ToScreen): Handle | null {
  const layer = env.layer
  if (!env.options.showTransform || !layer?.bounds || layer.locked) return null
  const { x0, y0, x1, y1 } = layer.bounds
  const screen = rectQuad(x0, y0, x1, y1).map((p) => toScreen(p.x, p.y)) as Quad
  const handle = handleAt(screen, null, { x: pointer.canvasX, y: pointer.canvasY }, false)
  return handle && handle !== 'inside' ? handle : null
}

/** A layer's box in the accent, on whole pixels. */
function strokeBox(canvas: CanvasRenderingContext2D, toScreen: ToScreen, box: Box) {
  const a = toScreen(box.x0, box.y0)
  const b = toScreen(box.x1, box.y1)
  canvas.setLineDash([])
  canvas.lineWidth = 1
  canvas.strokeStyle = accent()
  canvas.strokeRect(Math.round(a.x) + 0.5, Math.round(a.y) + 0.5, Math.round(b.x - a.x), Math.round(b.y - a.y))
}

const moved = (start: KitPointer, pointer: KitPointer) => Math.hypot(pointer.clientX - start.clientX, pointer.clientY - start.clientY) >= DRAG_AFTER_PX

/** A frame drawn from an empty place, or from a layer that may not move: it selects the layers it touches (Shift adds them). */
function layerFrame(env: PhotoToolEnv, start: KitPointer, under: number | null, overlay: Overlay): KitGesture {
  let dragged = false
  const frameTo = (pointer: KitPointer): Box => ({ x0: Math.min(start.x, pointer.x), y0: Math.min(start.y, pointer.y), x1: Math.max(start.x, pointer.x), y1: Math.max(start.y, pointer.y) })
  const caught = (frame: Box) => layersInFrame(env.layers, frame, env.options.autoSelectTarget === 'group' ? 'group' : 'layer')
  return {
    move: (pointer) => {
      dragged ||= moved(start, pointer)
      if (!dragged) return
      const frame = frameTo(pointer)
      const found = new Set(caught(frame))
      overlay.draw((canvas, toScreen) => {
        for (const layer of env.layers) if (found.has(layer.id) && layer.bounds) strokeBox(canvas, toScreen, layer.bounds)
        const a = toScreen(frame.x0, frame.y0)
        const b = toScreen(frame.x1, frame.y1)
        canvas.beginPath()
        canvas.rect(Math.round(a.x) + 0.5, Math.round(a.y) + 0.5, Math.round(b.x - a.x), Math.round(b.y - a.y))
        dashed(canvas)
      })
    },
    end: async (pointer) => {
      dragged ||= moved(start, pointer)
      overlay.clear()
      if (!dragged) {
        // A click selects even a layer that may not move.
        if (under != null && under !== env.layer?.id) await env.selectLayers?.([under], start.shift)
        return
      }
      const found = caught(frameTo(pointer))
      if (found.length) await env.selectLayers?.(found, start.shift)
      // The drag was for the selected layer, which may not move.
      else if (under != null && under === env.layer?.id) env.say('move.locked')
    },
  }
}

/**
 * Move: drags the selected layers, the canvas showing them at the pointer as the release leaves
 * them (`env.liveMove`), in one history step; Shift holds the drag to eight directions; Alt drags a
 * copy; with a selection it drags the selected pixels (`select.float`, Alt: a copy of them). With
 * Auto-Select a press takes the layer under it, unless that one is selected already, and a drag
 * from an empty place or the Background draws a frame that selects the layers it touches; the layer
 * a press would take is outlined under the pointer. A layer whose position is locked says so and
 * moves nothing. With Show Transform Controls, a press on a handle of the box opens Free Transform.
 */
export function moveTool(env: PhotoToolEnv): KitTool {
  // The layer outlined under the pointer, and the question on its way to the engine.
  let hovered: number | null = null
  let asking = false
  let pointed: KitPointer | null = null
  const outlineUnder = (overlay: Overlay) => {
    if (asking || !pointed) return
    const pointer = pointed
    asking = true
    void layerUnder(env, pointer).then((under) => {
      asking = false
      if (!pointed) return
      if (pointed !== pointer) outlineUnder(overlay)
      const layer = env.layers.find((item) => item.id === under)
      const shown = layer && !layer.locked && !layer.selected ? layer : null
      if ((shown?.id ?? null) === hovered) return
      hovered = shown?.id ?? null
      const box = shown && boxAround(movingLayers(env.layers.map((item) => ({ ...item, selected: item.id === shown.id }))).map((item) => item.bounds))
      if (box) overlay.draw((canvas, toScreen) => strokeBox(canvas, toScreen, box))
      else overlay.clear()
    })
  }
  const forget = (overlay?: Overlay) => {
    pointed = null
    if (hovered != null) overlay?.clear()
    hovered = null
  }
  return {
    id: 'Move',
    cursor: 'move',
    begin: (start, { overlay, viewport }) => {
      forget()
      const handle = boxHandle(env, start, (x, y) => viewport.toScreen(x, y))
      if (handle && env.transform.start()) return transformGesture(env, handle, start, viewport.view.zoom, overlay)
      // With a selection the selected pixels move: Auto-Select does not pick another layer.
      const pixels = env.selection != null && env.layer?.kind === 'Pixel'
      if (pixels || !picksLayer(env, start)) return moveGesture(env, start, overlay, viewport, pixels)
      // What the press takes is known once the engine says what is there; the drag waits for it.
      let gesture: KitGesture | null = null
      let last: KitPointer | null = null
      let dropped = false
      const context = { overlay, viewport }
      const chosen = layerUnder(env, start).then(async (under) => {
        const before = env.layers
        const takes = pressTakes(before, under)
        if (takes === 'select') await env.run('layer.pickAt', { x: Math.floor(start.x), y: Math.floor(start.y), target: env.options.autoSelectTarget, mode: start.shift ? 'add' : 'replace' }, NO_REPAINT)
        if (dropped) return
        // The editor may not show the new choice yet; the engine moves what is selected there.
        const layers = takes === 'select' ? before.map((layer) => ({ ...layer, selected: layer.id === under || (start.shift && layer.selected) })) : before
        gesture = takes === 'frame' ? layerFrame(env, start, under, overlay) : moveGesture(env, start, overlay, viewport, false, layers, takes === 'keep' ? under : null)
        if (last) gesture.move?.(last, context as never)
      })
      return {
        move: (pointer, current) => {
          last = pointer
          gesture?.move?.(pointer, current)
        },
        end: async (pointer, current) => {
          await chosen
          await gesture?.end?.(pointer, current)
        },
        cancel: (current) => {
          dropped = true
          gesture?.cancel?.(current)
        },
      }
    },
    hover: (pointer, { overlay, viewport }) => {
      const handle = boxHandle(env, pointer, (x, y) => viewport.toScreen(x, y))
      env.setCursor(handle ? handleCursor(handle, 0) : null)
      if (handle || env.selection != null || !picksLayer(env, pointer)) return forget(overlay)
      pointed = pointer
      outlineUnder(overlay)
    },
    leave: ({ overlay }) => {
      env.setCursor(null)
      forget(overlay)
    },
    // A double click on type: the Type tool edits it, the caret at the character there.
    doubleClick: (pointer) => env.editTextAt?.(pointer),
  }
}

/** One drag of the selected layers, or of the selected `pixels`. A click on `clicked`, one of several selected layers, selects it alone. */
function moveGesture(env: PhotoToolEnv, start: KitPointer, overlay: Overlay, viewport: KitViewport, pixels: boolean, layers: readonly MoveLayer[] = env.layers, clicked: number | null = null): KitGesture {
  const selection = pixels ? env.selection : null
  const outline = pixels ? env.selectionOutline : null
  const moving = pixels ? [] : movingLayers(layers)
  const ids = new Set(moving.map((layer) => layer.id))
  const box: Box | null = selection ? { x0: selection[0], y0: selection[1], x1: selection[0] + selection[2], y1: selection[1] + selection[3] } : boxAround(moving.map((layer) => layer.bounds))
  // A locked layer stays (the Background's selected pixels may still move, leaving the background colour).
  const refused = pixels ? Boolean(env.layer?.locked && !env.layer.background) : !moving.length || moving.some((layer) => layer.selected && layer.locked)
  let live: LiveMove | null = null
  let delta = { x: 0, y: 0 }
  let last = start
  let dragged = false
  let over = false
  const offsetOf = (pointer: KitPointer) => {
    const dx = pointer.x - start.x
    const dy = pointer.y - start.y
    const free = pointer.shift ? constrainEight(dx, dy) : { x: Math.round(dx), y: Math.round(dy) }
    // Snapping: the moved box's edges or centre to guides, the grid, other layers, the document.
    if (!env.snap || !box) return free
    const snapped = env.snap.move(box, free.x, free.y, viewport.view.zoom, pixels ? null : ids)
    // An axis Shift holds stays held.
    return { x: pointer.shift && free.x === 0 ? 0 : Math.round(snapped.dx), y: pointer.shift && free.y === 0 ? 0 : Math.round(snapped.dy) }
  }
  const draw = () => {
    if (over) return
    // The box goes with the pixels the canvas shows; without a preview, with the pointer.
    const at = live && !live.failed ? live.shown : delta
    overlay.draw((canvas, toScreen) => {
      if (outline) drawMovedAnts(outline, at.x, at.y, canvas, toScreen)
      else if (box) strokeBox(canvas, toScreen, { x0: box.x0 + at.x, y0: box.y0 + at.y, x1: box.x1 + at.x, y1: box.y1 + at.y })
      canvas.setLineDash([])
      drawReadout(canvas, `ΔX: ${delta.x} px   ΔY: ${delta.y} px`, { x: last.canvasX + 6, y: last.canvasY + 6 })
    })
  }
  /** The drag's first move: a locked layer says why nothing moves, else the preview begins. */
  const begin = () => {
    if (dragged) return
    dragged = true
    if (refused) return env.say('move.locked')
    env.moving(true)
    if (pixels) env.hideSelection(true)
    live = env.liveMove?.({ ...(pixels ? { pixels } : {}), ...(start.alt ? { copy: true } : {}) }, viewport, draw) ?? null
  }
  const released = () => {
    over = true
    env.snap?.done()
  }
  const settle = async (committed: boolean) => {
    await live?.close(committed)
    if (pixels) env.hideSelection(false)
    env.moving(false)
    overlay.clear()
  }
  return {
    move: (pointer) => {
      if (!dragged && !moved(start, pointer)) return
      begin()
      if (refused) return
      last = pointer
      delta = offsetOf(pointer)
      live?.to(delta.x, delta.y)
      draw()
    },
    cancel: () => {
      released()
      if (dragged && !refused) void settle(false)
    },
    end: async (pointer) => {
      // A release may come with no move before it (sparse input): its own position counts.
      if (dragged || moved(start, pointer)) begin()
      if (!dragged) {
        // A click on one of several selected layers selects it alone.
        if (clicked != null && !start.shift && layers.filter((layer) => layer.selected).length > 1) await env.selectLayers?.([clicked], false)
        return
      }
      if (refused) return
      delta = offsetOf(pointer)
      released()
      const { x: dx, y: dy } = delta
      if (!dx && !dy && !start.alt) return settle(false)
      let ran: boolean
      if (pixels) ran = await env.run('select.float', { dx, dy, copy: start.alt })
      else if (start.alt) {
        // The copy and its move are one history step.
        const coalesce = `photo-move-copy-${Date.now()}`
        ran = await env.run('layer.duplicate', { coalesce }, NO_REPAINT)
        if (ran && (dx || dy)) ran = await env.run('layer.translate', { dx, dy, coalesce })
      } else ran = await env.run('layer.translate', { dx, dy })
      await settle(ran)
    },
  }
}

/** What a drag on the box changes, by the pointer: the new size in %, the turn, or the distance. */
function transformReadout(box: TransformBox, handle: Handle, start: Quad, quad: Quad, reference: Point): string | null {
  const number = (value: number, digits = 1) => String(Number(value.toFixed(digits)))
  if (handle === 'inside') return `ΔX: ${number(quad[0].x - start[0].x)} px   ΔY: ${number(quad[0].y - start[0].y)} px`
  // A distorted box has no one width, height or turn.
  if (handle === 'centre' || !isParallelogram(quad)) return null
  const fields = transformFields(quad, box.rect, reference)
  return handle === 'rotate' ? `${number(fields.angle)}°` : `W: ${number(fields.w)}%   H: ${number(fields.h)}%`
}

/**
 * One drag on Free Transform's box: a handle scales (a corner in proportion, Shift freeing it, unless
 * Preferences turns the two round; Alt about the reference point; Cmd moves a corner alone or slides an edge; Cmd, Alt and Shift on a corner give
 * perspective), inside moves, outside rotates (Shift: 15°), the reference point moves itself, and
 * Alt away from the handles puts it under the pointer. The layer follows live (the editor previews
 * `edit.transform`), with the numbers by the pointer.
 */
export function transformGesture(env: PhotoToolEnv, grabbed: Handle, start: KitPointer, zoom = 1, overlay: Overlay | null = null): KitGesture | void {
  const box = env.transform.box
  if (!box) return
  // Alt away from the handles takes the reference point there.
  const fetched = start.alt && !start.meta && (grabbed === 'inside' || grabbed === 'rotate')
  // Edit › Transform's modes: Rotate turns from any handle, Scale never turns.
  const handle = fetched ? 'centre' : modeHandle(box.mode, grabbed)
  if (!handle) return
  const from = { x: start.x, y: start.y }
  const startQuad = box.quad
  const startReference = box.reference
  // A reference point left at the centre stays at the centre of the box.
  const centred = Math.hypot(startReference.x - quadCentre(startQuad).x, startReference.y - quadCentre(startQuad).y) < 1e-6
  const corner = !EDGE_HANDLES.has(handle) && handle !== 'inside' && handle !== 'rotate' && handle !== 'centre'
  /** The keys a drag acts by: Distort moves a corner or an edge alone, Skew slides an edge (its corners scale as Free Transform's), Perspective moves a side's two corners, as the keys do. */
  const keysOf = (pointer: KitPointer) => {
    if (box.mode === 'perspective' && corner) return { shift: true, alt: true, meta: true }
    const meta = pointer.meta || box.mode === 'distort' || (box.mode === 'skew' && EDGE_HANDLES.has(handle))
    // A corner keeps the proportions and Shift frees it; with the preference off, Shift keeps them.
    return { shift: pointer.shift !== (corner && !meta && env.transform.proportional), alt: pointer.alt, meta }
  }
  // Type and shapes keep their corners square to each other until they are rasterized.
  if (corner && box.whole && keysOf(start).meta) return env.say('transform.needsPixels')
  let quad = startQuad
  let reference = startReference
  const bbox = { x0: Math.min(...startQuad.map((p) => p.x)), y0: Math.min(...startQuad.map((p) => p.y)), x1: Math.max(...startQuad.map((p) => p.x)), y1: Math.max(...startQuad.map((p) => p.y)) }
  /** The pointer snapped: a moved box by its edges and centre, a handle by itself; a turn is not snapped. */
  const snapped = (pointer: KitPointer): KitPointer => {
    if (!env.snap || handle === 'rotate' || handle === 'centre') return pointer
    if (handle === 'inside') {
      const moved = env.snap.move(bbox, pointer.x - from.x, pointer.y - from.y, zoom, new Set(box.layer === null ? [] : [box.layer]))
      return { ...pointer, x: from.x + moved.dx, y: from.y + moved.dy }
    }
    const at = env.snap.point({ x: pointer.x, y: pointer.y }, zoom)
    return { ...pointer, x: at.x, y: at.y }
  }
  const place = (raw: KitPointer) => {
    if (handle === 'centre') {
      reference = { x: raw.x, y: raw.y }
      return
    }
    const pointer = snapped(raw)
    quad = dragTransform(startQuad, startReference, handle, from, pointer, keysOf(pointer))
    if (centred) reference = quadCentre(quad)
    else if (handle === 'inside') reference = { x: startReference.x + (quad[0].x - startQuad[0].x), y: startReference.y + (quad[0].y - startQuad[0].y) }
  }
  if (fetched) {
    place(start)
    env.transform.update(quad, reference, false)
  }
  return {
    move: (pointer) => {
      place(pointer)
      env.transform.update(quad, reference, false)
      const text = transformReadout(box, handle, startQuad, quad, reference)
      if (text) overlay?.draw((canvas) => drawReadout(canvas, text, { x: pointer.canvasX + 6, y: pointer.canvasY + 6 }))
      else overlay?.clear()
    },
    end: (pointer) => {
      place(pointer)
      env.snap?.done()
      overlay?.clear()
      env.transform.update(quad, reference, true)
    },
    cancel: () => {
      env.snap?.done()
      overlay?.clear()
      env.transform.update(startQuad, startReference, true)
    },
  }
}

const EDGE_HANDLES: ReadonlySet<Handle> = new Set(['n', 'e', 's', 'w'])

/** What a grab on `handle` does in a box's `mode`: Rotate turns from every handle but the reference point; Scale has no turning zone (null: nothing). */
export function modeHandle(mode: TransformBox['mode'], handle: Handle): Handle | null {
  if (mode === 'rotate') return handle === 'centre' ? handle : 'rotate'
  if (mode === 'scale' && handle === 'rotate') return null
  return handle
}

/**
 * The canvas while Free Transform's box is open: drags on it (see `transformGesture`), or with Warp
 * on, on its grid (`warpGesture`); the handles' cursors, and a double click inside commits (as Enter
 * does).
 */
export function transformTool(env: PhotoToolEnv, commit: () => void): KitTool {
  const handleOf = (pointer: KitPointer, toScreen: ToScreen) => {
    const box = env.transform.box
    if (!box || box.warp) return null
    const screen = box.quad.map((p) => toScreen(p.x, p.y)) as Quad
    return handleAt(screen, toScreen(box.reference.x, box.reference.y), { x: pointer.canvasX, y: pointer.canvasY })
  }
  return {
    id: 'FreeTransform',
    cursor: 'default',
    begin: (pointer, { viewport, overlay }) => {
      const toScreen: ToScreen = (x, y) => viewport.toScreen(x, y)
      if (env.transform.box?.warp) return warpGesture(env, pointer, toScreen, overlay)
      const handle = handleOf(pointer, toScreen)
      return handle ? transformGesture(env, handle, pointer, viewport.view.zoom, overlay) : undefined
    },
    hover: (pointer, { viewport, overlay }) => {
      const toScreen: ToScreen = (x, y) => viewport.toScreen(x, y)
      if (env.transform.box?.warp) return warpHover(env, pointer, toScreen, overlay)
      const handle = handleOf(pointer, toScreen)
      const box = env.transform.box
      const acts = handle && box ? modeHandle(box.mode, handle) : null
      env.setCursor(acts && box ? (pointer.alt && !pointer.meta && (acts === 'inside' || acts === 'rotate') ? handleCursor('centre', 0) : handleCursor(acts, quadAngle(box.quad))) : null)
    },
    leave: ({ overlay }) => {
      env.setCursor(null)
      if (env.transform.box?.warp) overlay.clear()
    },
    doubleClick: (pointer, { viewport }) => {
      if (handleOf(pointer, (x, y) => viewport.toScreen(x, y)) === 'inside') commit()
    },
  }
}

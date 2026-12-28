import { useEffect, useRef, useState, type MutableRefObject, type PointerEvent as ReactPointerEvent } from 'react'
import { CommentMarker, useFrameComments, type CommentAnchor, type KitCanvasView } from '@kition/base/editor'
import { useLive, type Live } from './panels/live'
import type { PlaceRequest } from './commentTarget'

/** A pin's size (Tessera's `CommentMarker`); pins on one spot step aside by this. */
const PIN = 24
/** How far the mark of a place being commented keeps out from its layer or area (screen pixels). */
const PENDING_GAP = 3

/** Where a thread's anchor puts its pin: `point` in image pixels (`{ x, y }` or `[x, y]`), or null. */
export function anchorPoint(anchor: { point?: unknown } | undefined): { x: number; y: number } | null {
  const point = anchor?.point as { x?: unknown; y?: unknown } | readonly unknown[] | undefined
  const [x, y] = Array.isArray(point) ? point : [(point as { x?: unknown } | undefined)?.x, (point as { y?: unknown } | undefined)?.y]
  return typeof x === 'number' && typeof y === 'number' && Number.isFinite(x) && Number.isFinite(y) ? { x, y } : null
}

/** An anchor's `area` (`{ x, y, width, height }` in image pixels), or null. */
export function anchorArea(anchor: unknown): { x: number; y: number; width: number; height: number } | null {
  const area = (anchor as { area?: { x?: unknown; y?: unknown; width?: unknown; height?: unknown } } | null)?.area
  if (!area) return null
  const { x, y, width, height } = area
  return [x, y, width, height].every((n) => typeof n === 'number' && Number.isFinite(n)) ? { x: x as number, y: y as number, width: width as number, height: height as number } : null
}

/** The new thread's field and its Send in the comments panel. */
const INPUT = '[data-testid$="-comments-panel-new-thread"] [data-testid$="-comments-panel-composer-input"]'
const SEND = '[data-testid$="-comments-panel-new-thread"] [data-testid$="-comments-panel-composer-send"]'

/** The field of the panel's new thread, which takes the keyboard once its place is chosen. */
const focusComposer = () => window.setTimeout(() => document.querySelector<HTMLTextAreaElement>(INPUT)?.focus({ preventScroll: true }), 0)

type Props = {
  views: Live<KitCanvasView | null>
  /** Set to what starts a new thread in the comments panel (the Note tool's click, the menus' New Comment). */
  start: MutableRefObject<(() => void) | null>
  /** New Comment asks for a place on the image. */
  place: PlaceRequest | null
  /** Each layer's area `[x, y, width, height]` in image pixels, by its object id (the anchor's `ids`). */
  areas: ReadonlyMap<string, readonly [number, number, number, number]>
  /** The comment field closed (sent or cancelled): the keyboard goes back to the image. */
  onFieldClosed: () => void
}

/**
 * The comment marks on the canvas (KitCommon CM-C8; comments-by-hand-1216, H2-H7, H10):
 *
 * - a pin (Tessera's `CommentMarker`) for each open thread (the editor frame's, `comment.list`) at
 *   its point of the image, its bottom-left corner on the point, so it stays on that pixel as the
 *   view zooms and pans. A thread on a layer has its point on the layer's top-right corner, and the
 *   engine keeps it there as the layer moves. A thread whose layers are gone has none (the panel
 *   says so), nor has a resolved one, unless the person selected it in the panel after it was
 *   resolved; the selected thread's pin is drawn stronger.
 * - A press on a pin shows its thread beside the pin (`markers: 'kit'`, Tessera's popover), not
 *   over what it is about, and selects it in the panel; closing it lets go of the selection.
 * - While a new comment is written its place stays marked: its layers or its area outlined, or a
 *   pending mark at its point.
 * - New Comment with nothing selected opens its field and asks for a place: the field says "Click
 *   to place a comment" and its Send waits until a press on the image answers it; Escape cancels
 *   it (and the new comment with it); the pointer is a crosshair and a hint says so.
 * - When the comment field closes, the keyboard goes back to the image.
 */
export function CommentPins({ views, start, place, areas, onFieldClosed }: Props) {
  const comments = useFrameComments()
  const view = useLive(views)
  const startNew = comments?.startNew
  useEffect(() => {
    start.current = startNew ?? null
    return () => {
      start.current = null
    }
  }, [start, startNew])
  const pending = (comments?.panelProps.newThread ?? null) as CommentAnchor | null
  const cancelNew = comments?.panelProps.onCancelNew
  // The new comment's field closed (sent or cancelled): a place still asked for is not any more,
  // and the keyboard goes back to the image.
  const writing = pending !== null
  const armed = useRef(place)
  armed.current = place
  const wasWriting = useRef(writing)
  const closed = useRef(onFieldClosed)
  closed.current = onFieldClosed
  useEffect(() => {
    if (wasWriting.current && !writing) {
      armed.current?.answer(null)
      closed.current()
    }
    wasWriting.current = writing
  }, [writing])
  // Escape while a place is asked for cancels it, and the new comment with it.
  useEffect(() => {
    if (!place) return undefined
    const key = (event: KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopPropagation()
      place.answer(null)
      cancelNew?.()
    }
    window.addEventListener('keydown', key, true)
    return () => window.removeEventListener('keydown', key, true)
  }, [place, cancelNew])
  // While a place is asked for, the new comment's field says so and its Send waits (and Mod+Enter
  // sends nothing): a thread never goes to a place the person did not point at (plan 5.2 D5, D10).
  // The installed panel takes no `disabled` for Send, so the field is held here, in the page.
  const placeField = place?.field ?? null
  useEffect(() => {
    if (placeField === null) return undefined
    let held: { send: HTMLButtonElement; input: HTMLTextAreaElement; placeholder: string } | null = null
    const hold = () => {
      const send = document.querySelector<HTMLButtonElement>(SEND)
      const input = document.querySelector<HTMLTextAreaElement>(INPUT)
      if (!send || !input) return
      if (!held || held.send !== send || held.input !== input) held = { send, input, placeholder: input.placeholder }
      if (!send.disabled) send.disabled = true
      if (input.placeholder !== placeField) input.placeholder = placeField
    }
    hold()
    const observer = new MutationObserver(hold)
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, attributeFilter: ['disabled', 'placeholder'] })
    const keys = (event: KeyboardEvent) => {
      if (event.key !== 'Enter' || !(event.metaKey || event.ctrlKey)) return
      if (!(event.target instanceof Element) || !event.target.matches(INPUT)) return
      event.preventDefault()
      event.stopPropagation()
    }
    window.addEventListener('keydown', keys, true)
    return () => {
      observer.disconnect()
      window.removeEventListener('keydown', keys, true)
      // The field as the panel draws it again: its own placeholder, Send as its text allows.
      if (held?.input.isConnected) {
        held.input.placeholder = held.placeholder
        held.send.disabled = !held.input.value.trim()
      }
    }
  }, [placeField])
  // The resolved thread the person selected (in the panel or by a pin), whose pin shows while it
  // stays selected and resolved.
  const selected = comments?.selected ?? null
  const selectedResolved = selected !== null && comments?.threads.find((thread) => thread.id === selected)?.resolved === true
  const [revealed, setRevealed] = useState<string | null>(null)
  const lastSelected = useRef(selected)
  useEffect(() => {
    if (lastSelected.current !== selected) {
      lastSelected.current = selected
      setRevealed(selected !== null && selectedResolved ? selected : null)
    } else if (!selectedResolved) setRevealed(null)
  }, [selected, selectedResolved])
  if (!comments || !view) return null
  const orphaned = comments.panelProps.isOrphaned
  const screen = (x: number, y: number) => ({ x: (x - view.x) * view.zoom, y: (y - view.y) * view.zoom })
  const taken = new Map<string, number>()
  const pins = comments.threads.flatMap((thread) => {
    if (thread.resolved && thread.id !== revealed) return []
    if (orphaned?.(thread)) return []
    const point = anchorPoint(thread.anchor)
    if (!point) return []
    const { x, y } = screen(point.x, point.y)
    if (x < -PIN || y < 0 || x > view.width || y > view.height + PIN) return []
    const key = `${Math.round(x)},${Math.round(y)}`
    const stack = taken.get(key) ?? 0
    taken.set(key, stack + 1)
    return [{ thread: thread.id, x: x + stack * (PIN + 2), y }]
  })
  // The place of the comment being written: its layers, its area, or its point.
  const box = (x: number, y: number, width: number, height: number) => {
    const a = screen(x, y)
    return { x: a.x - PENDING_GAP, y: a.y - PENDING_GAP, width: width * view.zoom + 2 * PENDING_GAP, height: height * view.zoom + 2 * PENDING_GAP }
  }
  const pendingArea = pending ? anchorArea(pending) : null
  const outlines = pendingArea
    ? [{ key: 'area', ...box(pendingArea.x, pendingArea.y, pendingArea.width, pendingArea.height) }]
    : (pending?.ids ?? []).flatMap((id) => {
        const found = areas.get(id)
        return found ? [{ key: id, ...box(found[0], found[1], found[2], found[3]) }] : []
      })
  const pendingPoint = pending && !outlines.length ? anchorPoint(pending) : null
  const pendingSpot = pendingPoint ? screen(pendingPoint.x, pendingPoint.y) : null
  // The thread beside its pin closed: it is not the selected one any more.
  const shut = (thread: string) => (open: boolean) => {
    if (!open && comments.selected === thread) comments.select(null)
  }
  const press = (event: ReactPointerEvent<HTMLDivElement>) => {
    const request = armed.current
    if (!request || event.button !== 0) return
    event.preventDefault()
    event.stopPropagation()
    const area = event.currentTarget.getBoundingClientRect()
    request.answer({ x: Math.round(view.x + (event.clientX - area.left) / view.zoom), y: Math.round(view.y + (event.clientY - area.top) / view.zoom) })
    focusComposer()
  }
  return (
    <>
      {pins.length || outlines.length || pendingSpot ? (
        <div className="photo-comment-pins" data-testid="photo-comment-pins">
          {pins.map(({ thread, x, y }) => {
            const props = comments.markerProps(thread, { onThreadOpenChange: shut(thread) })
            return props ? (
              <span key={thread} className="photo-comment-pin" data-thread={thread} style={{ left: x, top: y }} onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
                <CommentMarker {...props} />
              </span>
            ) : null
          })}
          {outlines.map((outline) => (
            <span key={outline.key} className="photo-comment-pending photo-comment-pending-area" data-testid="photo-comment-pending" style={{ left: outline.x, top: outline.y, width: outline.width, height: outline.height }} />
          ))}
          {pendingSpot ? <span className="photo-comment-pending photo-comment-pending-spot" data-testid="photo-comment-pending" style={{ left: pendingSpot.x, top: pendingSpot.y }} /> : null}
        </div>
      ) : null}
      {place ? (
        <div className="photo-comment-place" data-testid="photo-comment-place" onPointerDown={press}>
          <span className="photo-comment-place-hint">{place.hint}</span>
        </div>
      ) : null}
    </>
  )
}

import { useEffect, type MutableRefObject } from 'react'
import { CommentMarker, useFrameComments, type KitCanvasView } from '@kition/sdk/editor'
import { useLive, type Live } from './panels/live'

/** A pin's size (Tessera's `CommentMarker`); pins on one spot step aside by this. */
const PIN = 24

/** Where a thread's anchor puts its pin: `point` in image pixels (`{ x, y }` or `[x, y]`), or null. */
export function anchorPoint(anchor: { point?: unknown } | undefined): { x: number; y: number } | null {
  const point = anchor?.point as { x?: unknown; y?: unknown } | readonly unknown[] | undefined
  const [x, y] = Array.isArray(point) ? point : [(point as { x?: unknown } | undefined)?.x, (point as { y?: unknown } | undefined)?.y]
  return typeof x === 'number' && typeof y === 'number' && Number.isFinite(x) && Number.isFinite(y) ? { x, y } : null
}

type Props = {
  views: Live<KitCanvasView | null>
  /** Set to what starts a new thread in the comments panel (the Note tool's click). */
  start: MutableRefObject<(() => void) | null>
}

/**
 * The comment pins on the canvas (KitCommon CM-C8): Tessera's `CommentMarker` for each open thread
 * (the editor frame's, `comment.list`) at its point of the image, its bottom-left corner on the
 * point, so it stays on that pixel as the view zooms and pans. A press opens the thread in the
 * comments panel. It also lends the Note tool the frame's New Comment.
 */
export function CommentPins({ views, start }: Props) {
  const comments = useFrameComments()
  const view = useLive(views)
  const startNew = comments?.startNew
  useEffect(() => {
    start.current = startNew ?? null
    return () => {
      start.current = null
    }
  }, [start, startNew])
  if (!comments || !view || !comments.threads.length) return null
  const taken = new Map<string, number>()
  const pins = comments.threads.flatMap((thread) => {
    if (thread.resolved) return []
    const point = anchorPoint(thread.anchor)
    if (!point) return []
    const x = (point.x - view.x) * view.zoom
    const y = (point.y - view.y) * view.zoom
    if (x < -PIN || y < 0 || x > view.width || y > view.height + PIN) return []
    const key = `${Math.round(x)},${Math.round(y)}`
    const stack = taken.get(key) ?? 0
    taken.set(key, stack + 1)
    return [{ thread: thread.id, x: x + stack * (PIN + 2), y }]
  })
  if (!pins.length) return null
  return (
    <div className="photo-comment-pins" data-testid="photo-comment-pins">
      {pins.map(({ thread, x, y }) => {
        const props = comments.markerProps(thread)
        return props ? (
          <span key={thread} className="photo-comment-pin" data-thread={thread} style={{ left: x, top: y }} onPointerDown={(event) => event.stopPropagation()} onDoubleClick={(event) => event.stopPropagation()}>
            <CommentMarker {...props} />
          </span>
        ) : null
      })}
    </div>
  )
}

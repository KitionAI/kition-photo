/**
 * The person's view of the image, kept by the host apart from the file (Kit UI protocol section
 * 7n, capability `view-state`), in the shape every kit keeps (`{ v: 1, camera }`, as Board's):
 * the camera (`x`, `y`: the view's top-left corner in image pixels; `zoom`), and Photo's own
 * fields the engine answers: which groups are collapsed, open notes, the timeline's playhead and
 * the last applied layer comp. Never the selection or the quick mask: an image opens with none.
 * The `.kphoto` holds none of it, so two people's saves of the same image are the same bytes;
 * without the capability the view is simply not kept between sessions.
 *
 * The engine answers its part (`viewState`: `[json length u32 LE][json][bytes]`) and puts one
 * back (the editor's own `photo.restoreViewState` command, no edit; it ignores the camera), read
 * again after each change. The view is written a second after it stops changing, when the page
 * goes away and after each save (the session's `viewState` option).
 */
import { useCallback, useEffect, useRef } from 'react'
import { readViewState, writeViewState, type HostConnection, type KitEngine, type KitViewState } from '@kition/sdk/editor'
import { cameraOf, viewWriter, withCamera, type Camera } from './viewStateShape'

export type { Camera } from './viewStateShape'

/** The engine command that puts a kept view back. */
export const RESTORE_VIEW_STATE = 'photo.restoreViewState'

/** The view the engine answered, as the host keeps it. */
export function unpackViewState(packed: Uint8Array): KitViewState {
  const view = new DataView(packed.buffer, packed.byteOffset, packed.byteLength)
  const length = view.getUint32(0, true)
  const state = JSON.parse(new TextDecoder().decode(packed.subarray(4, 4 + length))) as Record<string, unknown> | null
  if (state === null) return { state: null }
  const rest = packed.subarray(4 + length)
  return rest.length > 0 ? { state, bytes: new Uint8Array(rest).buffer as ArrayBuffer } : { state }
}

/** Standard base64 of `bytes`, as the restore command takes them. */
export function base64(bytes: ArrayBuffer | undefined): string {
  if (!bytes) return ''
  const all = new Uint8Array(bytes)
  let text = ''
  for (let at = 0; at < all.length; at += 0x8000) text += String.fromCharCode(...all.subarray(at, at + 0x8000))
  return btoa(text)
}

type ViewSession = {
  doc: KitEngine | null
  change: unknown
  path: string
  run: (command: string, params?: Record<string, unknown>) => Promise<unknown>
}

type Camera_ = {
  /** The canvas's camera now, or null before it is laid out. */
  get: () => Camera | null
  /** Shows the kept camera; false while the canvas is not laid out yet. */
  show: (camera: Camera) => boolean
  /** Calls `listener` when the canvas's view moves; answers the unsubscribe. */
  subscribe: (listener: () => void) => () => void
}

/**
 * Puts back the view the host kept for `session`'s document once each time it opens (the engine's
 * part, then the camera once the canvas is laid out), then keeps the view current and writes it
 * as it rests. Answers the view as kept now, for the session's `viewState` option (undefined until
 * the kept view is back, so a save in between writes no view over it).
 */
export function usePhotoViewState(host: HostConnection, session: ViewSession, camera: Camera_): () => KitViewState | undefined {
  const { doc, change, path, run } = session
  const opened = useRef<KitEngine | null>(null)
  const ready = useRef(false)
  const reading = useRef(false)
  const again = useRef(false)
  const engineView = useRef<KitViewState | undefined>(undefined)
  const cameraNow = useRef(camera)
  cameraNow.current = camera
  const current = useCallback((): KitViewState | undefined => (ready.current ? withCamera(engineView.current, cameraNow.current.get()) : undefined), [])
  const writer = useRef<ReturnType<typeof viewWriter> | null>(null)

  const read = useCallback(() => {
    const open = opened.current
    if (!open || !ready.current) return
    if (reading.current) {
      again.current = true
      return
    }
    reading.current = true
    void open
      .invoke<Uint8Array>('viewState')
      .then((packed) => {
        if (opened.current === open) engineView.current = unpackViewState(packed)
      })
      .catch(() => undefined)
      .finally(() => {
        reading.current = false
        if (again.current) {
          again.current = false
          read()
        }
      })
  }, [])

  useEffect(() => {
    if (!doc || opened.current === doc) return
    opened.current = doc
    ready.current = false
    engineView.current = undefined
    writer.current?.close()
    const keeps = host.files.viewState !== undefined
    const write = viewWriter(() => {
      const view = current()
      if (keeps && view && opened.current === doc) void writeViewState(host.files, path, view).catch(() => undefined)
    })
    writer.current = write
    let shown: Camera | null = null
    void readViewState(host.files, path)
      .then(async (view) => {
        if (!view?.state || opened.current !== doc) return
        shown = cameraOf(view.state)
        await run(RESTORE_VIEW_STATE, { state: view.state, bytes: base64(view.bytes) })
      })
      .catch(() => undefined)
      .finally(() => {
        if (opened.current !== doc) return
        // The camera once the canvas is laid out (it fits the image first).
        let tries = 0
        const place = () => {
          if (opened.current !== doc) return
          if (shown && !cameraNow.current.show(shown) && (tries += 1) < 120) {
            requestAnimationFrame(place)
            return
          }
          ready.current = true
          write.ready()
          read()
        }
        place()
      })
  }, [doc, host, path, run, read, current])

  // The view moved or the image changed (a group collapsed, the playhead): written once it rests.
  useEffect(() => camera.subscribe(() => writer.current?.moved()), [camera])
  useEffect(() => {
    read()
    writer.current?.moved()
  }, [change, read])
  // The page goes away: the view as it is now.
  useEffect(() => {
    const away = () => writer.current?.now()
    window.addEventListener('pagehide', away)
    return () => {
      window.removeEventListener('pagehide', away)
      writer.current?.now()
    }
  }, [])
  return current
}

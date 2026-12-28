import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from 'react'
import type { KitEngine, RasterRect } from '@kition/base/editor'
import type { PhotoInfo } from '../photo'
import { NO_REPAINT } from '../tools/canvas/common'
import { disabledWithMaskTarget, maskAdded, maskedLayers, maskTargetApplies, maskTargeted, usesUpSelection, withMaskTarget, type MaskChoice, type MaskTargetCommands } from './maskTarget'

type Session = { doc: KitEngine | null; state: PhotoInfo | null; run: (command: string, params?: Record<string, unknown>, damage?: RasterRect | null, options?: { refresh?: 'all' | 'repaint' | 'none' }) => Promise<unknown> }

/** The engine's `maskTargetCommands` answer, or none when it cannot give one (an older engine). */
async function aimed(doc: KitEngine): Promise<MaskTargetCommands> {
  try {
    const answer = JSON.parse(await doc.invoke<string>('maskTargetCommands')) as Partial<MaskTargetCommands>
    return { follows: answer.follows ?? [], disabled: answer.disabled ?? [] }
  } catch {
    // An older, live engine can lack this extra. A disposed engine must not turn a
    // pending command into an untargeted edit of whichever document opened next.
    await doc.disabledCommands()
    return { follows: [], disabled: [] }
  }
}

/**
 * The mask target, and the session the editor runs through: every command it runs (canvas tools,
 * menus, keys, dialogs) is aimed at the active layer's mask while the mask is the target, as
 * upstream's central `run` does, and its enabled checks ask the engine with that aim (a targeted
 * mask enables Invert on an adjustment layer). A mask just added is the target, and so is an
 * adjustment or fill layer's own (they have no pixels); selecting another layer starts over from
 * there. Viewing a mask targets it too. The agent's runs
 * (`ai/run`) are not aimed: they name their own target. The checks are asked again after every change, and every way the target
 * changes (a thumbnail or channel click) runs a command first.
 */
export function useMaskTarget<S extends Session>(session: S) {
  const [choice, setChoice] = useState<MaskChoice | null>(null)
  const { doc } = session
  const documentNow = useRef(doc)
  documentNow.current = doc
  const active = session.state?.activeLayer
  const activeNow = useRef(active)
  activeNow.current = active
  /** Targets the mask (or the pixels) of `layer`, the active one unless the caller is just selecting it. */
  const setMaskTarget = useCallback((mask: boolean, layer = activeNow.current) => setChoice(layer == null ? null : { layer, mask }), [])
  useLayoutEffect(() => { setChoice(null) }, [doc])
  // Another layer became the active one: the pick was for the last.
  useLayoutEffect(() => { setChoice((kept) => (kept && kept.layer === active ? kept : null)) }, [active])
  const masks = useRef<{ doc: KitEngine | null; masked: ReadonlyMap<number, boolean> }>({ doc: null, masked: new Map() })
  useLayoutEffect(() => {
    const added = masks.current.doc === doc ? maskAdded(masks.current.masked, session.state) : null
    masks.current = { doc, masked: maskedLayers(session.state) }
    if (added !== null) setChoice({ layer: added, mask: true })
  }, [doc, session.state])
  // Viewing a layer mask (Alt-click, the Channels mask eye, or anything else that sets the view) targets it, as upstream's `sync_mask_targets`.
  const view = session.state?.channels?.layerMaskView
  const viewKey = view ? `${view.layer}:${view.mode}` : null
  useEffect(() => {
    if (viewKey) setMaskTarget(true)
  }, [doc, viewKey, setMaskTarget])
  const applies = maskTargetApplies(maskTargeted(choice, session.state), session.state)
  const appliesNow = useRef(applies)
  appliesNow.current = applies
  // The commands that follow the target are the engine's, fixed for its build: asked once per document.
  const follows = useMemo(() => (doc ? aimed(doc).then((answer) => new Set(answer.follows), () => null) : Promise.resolve(null)), [doc])
  const aimedDoc = useMemo(
    () =>
      doc
        ? new Proxy(doc, {
            get(target, property) {
              if (property === 'disabledCommands') {
                return async () => {
                  const disabled = await target.disabledCommands()
                  return appliesNow.current ? disabledWithMaskTarget(disabled, await aimed(target)) : disabled
                }
              }
              const value: unknown = Reflect.get(target, property, target)
              return typeof value === 'function' ? value.bind(target) : value
            },
          })
        : null,
    [doc],
  )
  const followsNow = useRef(follows)
  followsNow.current = follows
  // Stable, as the session's own `run` is: callers keep it across documents.
  const baseRun = session.run
  /** `params` aimed as `run` aims them; null when the document changed meanwhile. */
  const aim = useCallback(async (command: string, params: Record<string, unknown>) => {
    const open = documentNow.current
    const targeted = appliesNow.current
    const commands = await followsNow.current
    if (!commands || documentNow.current !== open) return null
    return withMaskTarget(command, params, commands, targeted)
  }, [])
  const run = useCallback(
    async (command: string, params: Record<string, unknown> = {}, damage: RasterRect | null = null, options?: { refresh?: 'all' | 'repaint' | 'none' }) => {
      const aimed = await aim(command, params)
      if (!aimed) return null
      const open = documentNow.current
      if (!open || !usesUpSelection(command, aimed) || (await open.disabledCommands()).includes('edit.deselectAll')) return baseRun(command, aimed, damage, options)
      const coalesce = typeof aimed.coalesce === 'string' ? aimed.coalesce : `photo-selection-to-mask-${Date.now()}`
      const answer = await baseRun(command, { ...aimed, coalesce }, damage, options)
      if (answer !== null && documentNow.current === open) await baseRun('edit.deselectAll', { coalesce }, NO_REPAINT)
      return answer
    },
    [aim, baseRun],
  )
  const aimedSession = { ...session, doc: aimedDoc, run } as S
  // `aim` is for what reaches the engine beside `run`: a live stroke's begin.
  return { session: aimedSession, maskTarget: applies, setMaskTarget, aim }
}

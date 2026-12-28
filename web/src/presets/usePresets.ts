import { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react'
import { useKitStore } from '@kition/base/editor'
import { parseGradients, rebuildSteps, type GradientLibrary } from './library'

type Query = <R>(id: string, params?: Record<string, unknown>) => Promise<R | null>

/** The largest gradient library every Photo tab shares; a larger one stays with the tab that made it. */
export const GRADIENTS_MAX_BYTES = 256 * 1024

/**
 * The gradient and pattern libraries. The engine's session holds them (`presets.gradients`, the
 * pattern library); the panels and the options bar read them with `gradient.presets.list` and
 * `pattern.presets.list`, again whenever `version` changes.
 *
 * The gradient library is kept in the kit store once it is changed by hand, so it lasts and every
 * Photo tab has it: a document's session takes the stored one when the document opens
 * ([`rebuildSteps`]). The patterns a person defines stay with the session (their pixels are too
 * large for the store); an image keeps the ones it uses.
 */
export function usePhotoPresets(doc: unknown, query: Query) {
  const [version, setVersion] = useState(0)
  const changed = useCallback(() => setVersion((count) => count + 1), [])
  /** The library as this session last had it, to tell another tab's change from ours. */
  const held = useRef<string | null>(null)

  const take = useCallback(
    async (stored: string | null) => {
      if (stored === held.current) return
      const wanted = stored == null ? null : parseGradients(stored)
      if (stored != null && !wanted) return
      held.current = stored
      if (!wanted) await query('gradient.presets.reset')
      else {
        const now = await query<GradientLibrary>('gradient.presets.list')
        for (const [command, params] of rebuildSteps(now?.groups ?? [], wanted)) await query(command, params)
      }
      changed()
    },
    [changed, query],
  )
  const [stored, store] = useKitStore<string | null>('kit.photo', 'gradients', {
    initial: null,
    validate: (raw) => (raw === null || (typeof raw === 'string' && parseGradients(raw)) ? (raw as string | null) : undefined),
    maxBytes: GRADIENTS_MAX_BYTES,
    onExternal: (next) => void take(next),
  })
  const storedNow = useRef(stored)
  storedNow.current = stored

  // A newly opened document's session starts with the engine's own library.
  useEffect(() => {
    if (!doc) return
    held.current = null
    void take(storedNow.current)
    changed()
  }, [changed, doc, take])

  /** Changes the gradient library with one of its commands, then keeps it; `gradient.presets.reset` forgets the stored one. */
  const editGradients = useCallback(
    async <R,>(command: string, params: Record<string, unknown> = {}) => {
      const answer = await query<R>(command, params)
      const library = await query<GradientLibrary>('gradient.presets.list')
      if (library) {
        held.current = command === 'gradient.presets.reset' ? null : JSON.stringify(library.groups)
        store(held.current)
      }
      changed()
      return answer
    },
    [changed, query, store],
  )

  return useMemo(() => ({ version, changed, editGradients }), [version, changed, editGradients])
}

export type PhotoPresets = ReturnType<typeof usePhotoPresets>

const PresetsContext = createContext<PhotoPresets>({ version: 0, changed: () => undefined, editGradients: async () => null })
export const PresetsProvider = PresetsContext.Provider
/** The libraries' version and edits, for whatever shows or chooses a preset. */
export const usePresets = () => useContext(PresetsContext)

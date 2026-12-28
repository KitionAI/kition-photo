import { useSyncExternalStore } from 'react'
import { pageFonts } from '@kition/base/editor'
import { engineManifest } from '../engine'
import { parseManifest, type FontCatalog, type ServedFile } from './catalog'
import { MANIFEST } from './manifest'

/**
 * The Type tool's list at run time. The engine knows these families and names the file of the one its
 * type needs, which the SDK reads (engine contract E9c); the page registers their faces for itself, so
 * the field that shows a family and the new-text field draw it in its own face.
 */

type Snapshot = { catalog: FontCatalog; loading: ReadonlySet<string> }

const catalog = parseManifest(MANIFEST)
let snapshot: Snapshot = { catalog, loading: new Set() }
const listeners = new Set<() => void>()

const update = (loading: ReadonlySet<string>) => {
  snapshot = { ...snapshot, loading }
  for (const listener of listeners) listener()
}

/** The list and the families loading now. */
export function useServedFonts(): Snapshot {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => snapshot,
  )
}

/** A face's CSS descriptors from its manifest style (a variable file covers every weight). */
function descriptors(file: ServedFile): FontFaceDescriptors {
  const style = file.style.toLowerCase()
  const weight = /variable/i.test(file.file) ? '100 900' : style.includes('bold') ? '700' : '400'
  return { weight, style: style.includes('italic') ? 'italic' : 'normal' }
}

/** Gives the page the faces of the list, each read when a field first shows it. Call it once, with the host there. */
export function showServedFonts() {
  pageFonts(engineManifest(), [...catalog.values()].flat().map((file) => ({ path: file.file, fontFamily: file.family, descriptors: descriptors(file) })))
}

/** How long a command may take before the family it waits for is said to be loading (milliseconds): one whose file is there takes less. */
const SOON_MS = 150

/** Says that `family` is loading while `work`, a command that sets type in it, waits for its file. */
export async function whileLoading<T>(family: string, work: Promise<T>): Promise<T> {
  const say = setTimeout(() => update(new Set([...snapshot.loading, family])), SOON_MS)
  try {
    return await work
  } finally {
    clearTimeout(say)
    if (snapshot.loading.has(family)) update(new Set([...snapshot.loading].filter((loading) => loading !== family)))
  }
}

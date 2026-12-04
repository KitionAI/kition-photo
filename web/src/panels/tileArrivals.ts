import { createContext, useContext } from 'react'

/**
 * How many times tile bytes arrived late (a collaborator's tiles, an image opened from its content,
 * `assets.ts`): what the engine shows changed without a new revision, so the panels' thumbnails
 * are asked for again. The panels key their thumbnails with [`thumbnailRevision`].
 */
export const TileArrivals = createContext(0)

/** The key a panel's thumbnails are read at: the document's revision and the late tiles since. */
export function useThumbnailRevision(revision: number): number {
  return revision + useContext(TileArrivals) * 1_000_000_000
}

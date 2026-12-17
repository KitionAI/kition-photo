import { createContext, useContext } from 'react'

/**
 * What a New Comment row pointed at (comments-by-hand-1216, H1, H3): a point of the image (the
 * canvas's menu, opened there), the words selected in the type being edited (the canvas's menu
 * opened on them) or a layer (a Layers row's menu). The panel's New and the shortcut
 * give none: the thread then goes on what is selected.
 */
export type CommentTarget = { kind: 'point'; x: number; y: number } | { kind: 'layer'; layer: number } | { kind: 'words'; layer: number; quote: string }

/**
 * New Comment asking for a place: answered with the image point pressed, or null (Escape, or the
 * field closed). `hint` is shown over the image, `field` in the comment field, whose Send waits.
 */
export type PlaceRequest = { hint: string; field: string; answer: (point: { x: number; y: number } | null) => void }

export type PhotoComments = {
  /** The person may comment: the menus have New Comment. */
  canComment: boolean
  /** Starts a thread on `target`, or on what is selected. */
  start: (target: CommentTarget | null) => void
}

export const PhotoCommentsContext = createContext<PhotoComments>({ canComment: false, start: () => undefined })

/** The editor's New Comment, for the panels' menus. */
export const usePhotoComments = () => useContext(PhotoCommentsContext)

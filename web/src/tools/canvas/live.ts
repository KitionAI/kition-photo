import type { Preview } from '../../dialogs/preview'

/**
 * A gesture's result on the canvas while it is under way: the Move
 * tool's layer, Free Transform's box, a nudge, Quick Selection's stroke. Each `push` runs the
 * command with the gesture's values so far, taking the previous run's step away first (as a
 * dialog's preview: `history.deleteState`), so the history holds one step for the whole gesture. Pushes
 * that arrive while a run is under way wait, and only the latest runs: a fast pointer never
 * queues up runs. `finish` leaves exactly one step with the final values (keeping the last run
 * when it already has them); `cancel` leaves none; `back` takes the run on the canvas away while the
 * gesture goes on (its values are what the document has). Both take their place in the previews'
 * queue when they are called, right after the run under way: the next gesture's runs, however soon it
 * follows, come after this one's step.
 */
export type LivePreview = {
  push: (params: Record<string, unknown>) => void
  back: () => void
  finish: (params: Record<string, unknown>) => Promise<void>
  cancel: () => Promise<void>
  /** Whether a run is on the canvas (its step in the history). */
  readonly shown: boolean
}

export function livePreview(preview: Preview, failed: (error: unknown) => void = () => undefined): LivePreview {
  let running: Promise<void> | null = null
  let next: Record<string, unknown> | 'back' | null = null
  let closed = false
  const pump = () => {
    if (running || !next || closed) return
    const params = next
    next = null
    running = (params === 'back' ? preview.drop() : preview.show(params, () => next !== null))
      .catch(failed)
      .finally(() => {
        running = null
        pump()
      })
  }
  return {
    get shown() {
      return preview.shown
    },
    push(params) {
      next = params
      pump()
    },
    back() {
      next = 'back'
      pump()
    },
    finish(params) {
      closed = true
      next = null
      return preview.commit(params).catch(failed)
    },
    cancel() {
      closed = true
      next = null
      return preview.drop()
    },
  }
}

/**
 * A dialog's live preview on the canvas, by running its command and taking its step away again:
 * `show` runs the command with the dialog's values (dropping the last
 * preview first), `drop` takes the preview's step away, and `commit` leaves exactly one history
 * step with the final values, keeping the preview when it already shows them, so OK does not run
 * a slow filter twice.
 *
 * Every call runs after the one before (any dialog's). A preview is undone only while the document
 * is still at the revision it left (nobody edited since): otherwise the undo would take someone
 * else's step.
 * A run that changed nothing (no new revision) has nothing to undo.
 *
 * `end` is the dialog's "the preview is over" (`PreviewDialog` calls it before OK and when Preview
 * is turned off): it drops the preview a moment later unless `commit` claims it first, which OK does
 * right after.
 */

export type PreviewEngine = {
  /** Runs the command with `params`; throws when the engine refuses it. */
  run: (params: Record<string, unknown>) => Promise<unknown>
  /** Takes the last step away (the editor deletes the history state, so Redo cannot bring it back). */
  undo: () => Promise<unknown>
  /**
   * Draws the canvas, and waits until it shows the document as it is. An engine with this draws
   * nothing for its `run` and `undo` themselves: a preview takes its last step away and runs again,
   * and the document between the two, unchanged, must never be seen.
   */
  paint?: () => Promise<unknown>
  /** The document's revision now (it moves with every change, an undo too). */
  revision: () => number
}

/** The editor's `run`, with the area the canvas repaints after it (everything when not given). */
export type PreviewRun = (command: string, params: Record<string, unknown>, damage?: { x0: number; y0: number; x1: number; y1: number } | null) => Promise<unknown>

/** How the open editor draws its canvas for a preview (`PreviewEngine.paint`), set by the editor; null without a canvas. */
export const previewCanvas: { paint: (() => Promise<unknown>) | null } = { paint: null }

/** The parts of a `PreviewEngine` every editor preview shares: `run` for its commands, and taking the step away, drawn when `createPreview` asks. */
export function previewSteps(run: PreviewRun) {
  const quietly = (command: string, params: Record<string, unknown>) => run(command, params, previewCanvas.paint ? { x0: 0, y0: 0, x1: 0, y1: 0 } : null)
  return {
    quietly,
    // The step leaves the history, Redo included (History's delete), so a cancelled preview cannot
    // come back by Redo; where the host denies that, it is undone instead.
    undo: async () => {
      if ((await quietly('history.deleteState', {})) === null) await quietly('edit.undo', {})
    },
    paint: async () => previewCanvas.paint?.(),
  }
}

export type Preview = {
  show: (params: Record<string, unknown>) => Promise<void>
  end: () => void
  drop: () => Promise<void>
  commit: (params: Record<string, unknown>) => Promise<void>
  /** Whether a preview is on the canvas (for tests). */
  readonly shown: boolean
}

/** How long `end` waits for a `commit` before it drops the preview. */
export const END_GRACE_MS = 40

/** The identity of a set of values: their JSON with the keys sorted. */
export function paramsKey(params: Record<string, unknown>) {
  return JSON.stringify(Object.keys(params).sort().map((key) => [key, params[key]]))
}

/**
 * Every preview's calls, one after another, across dialogs: a dialog closed while its preview runs
 * drops it before the next dialog's preview runs, so a drop never takes the next one's step.
 */
let queue: Promise<unknown> = Promise.resolve()

export function createPreview(engine: PreviewEngine, schedule: (task: () => void, ms: number) => unknown = setTimeout, unschedule: (handle: unknown) => void = (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>)): Preview {
  // The preview on the canvas: its values and the revision its run left.
  let applied: { key: string; revision: number } | null = null
  let pendingEnd: unknown = null
  const serial = <T>(task: () => Promise<T>): Promise<T> => {
    const next = queue.then(task, task)
    queue = next.catch(() => undefined)
    return next
  }
  const cancelEnd = () => {
    if (pendingEnd !== null) unschedule(pendingEnd)
    pendingEnd = null
  }
  const undoApplied = async () => {
    const mine = applied
    applied = null
    if (mine && engine.revision() === mine.revision) await engine.undo()
  }
  /** `task`, then the canvas as it left the document, refused or not. */
  const painted = async <T>(task: () => Promise<T>): Promise<T> => {
    try {
      return await task()
    } finally {
      await engine.paint?.()
    }
  }
  const drop = () => serial(() => (applied ? painted(undoApplied) : Promise.resolve()))
  const runOnce = async (params: Record<string, unknown>) => {
    const before = engine.revision()
    await engine.run(params)
    const after = engine.revision()
    return after !== before ? after : null
  }
  return {
    get shown() {
      return applied !== null
    },
    show(params) {
      cancelEnd()
      return serial(() =>
        painted(async () => {
          await undoApplied()
          const revision = await runOnce(params)
          applied = revision === null ? null : { key: paramsKey(params), revision }
        }),
      )
    },
    end() {
      cancelEnd()
      pendingEnd = schedule(() => {
        pendingEnd = null
        void drop()
      }, END_GRACE_MS)
    },
    drop() {
      cancelEnd()
      return drop()
    },
    commit(params) {
      cancelEnd()
      return serial(async () => {
        const kept = applied
        if (kept && kept.key === paramsKey(params) && engine.revision() === kept.revision) {
          applied = null
          return
        }
        await painted(async () => {
          await undoApplied()
          await engine.run(params)
        })
      })
    },
  }
}

/** How long the values must stay the same before the preview runs again. */
export const PREVIEW_DEBOUNCE_MS = 150

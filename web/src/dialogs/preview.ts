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

import type { GlimpseView } from './glimpse.ts'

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
  /**
   * Shows the rest of the editor (the panels) the document as it is. An engine with this refreshes
   * nothing for its `run` and `undo` either; it is asked once the values stop changing, so a drag
   * is as fast as the canvas alone.
   */
  refresh?: () => Promise<unknown>
  /** The document's revision now (it moves with every change, an undo too). */
  revision: () => number
}

/** The editor's `run`, with the area the canvas repaints after it (everything when not given). */
export type PreviewRun = (command: string, params: Record<string, unknown>, damage?: { x0: number; y0: number; x1: number; y1: number } | null, options?: { refresh: 'none' }) => Promise<unknown>

/** Set while a preview's last step is gone and its next one is not there yet; kept until that one has run. */
let between: Promise<void> | null = null

/** The part of an open document that gives the canvas its pixels. */
export type PixelSource = {
  render: (...area: [number, number, number, number, number]) => Promise<Uint8Array>
  renderArea: (...area: [number, number, number, number, number, number]) => Promise<Uint8Array>
}

/**
 * Makes `doc` give no pixels of a preview between two of its steps, whoever asks (a scroll, a
 * resize, the panels' refresh, an edit's own repaint): such a request waits for the next step.
 * Answers how to take that away again.
 */
export function wholePreviews(doc: PixelSource) {
  const { render, renderArea } = doc
  const own = { render: Object.hasOwn(doc, 'render'), renderArea: Object.hasOwn(doc, 'renderArea') }
  doc.render = (...area) => (between ? between.then(() => doc.render(...area)) : render.apply(doc, area))
  doc.renderArea = (...area) => (between ? between.then(() => doc.renderArea(...area)) : renderArea.apply(doc, area))
  return () => {
    if (own.render) doc.render = render
    else Reflect.deleteProperty(doc, 'render')
    if (own.renderArea) doc.renderArea = renderArea
    else Reflect.deleteProperty(doc, 'renderArea')
  }
}

/** What a preview needs of the open document's engine to show values without changing the document (`glimpse.ts`). */
export type GlimpseCanvas = {
  /** `glimpseShow`: shows what `request` asks for, `whole` at full size; answers how many image pixels one of the copy's stands for. */
  show: (request: string, whole: boolean) => Promise<number>
  /** `glimpseEnd`. */
  end: (kept: boolean) => Promise<unknown>
  /** A command's params as the editor's session runs it: at the layer mask, when that is what the person edits; null when it runs nowhere. */
  aim: (command: string, params: Record<string, unknown>) => Promise<Record<string, unknown> | null | undefined>
  /** What the canvas shows now; null before it is laid out. */
  view: () => GlimpseView | null
}

/** How the open editor draws its canvas for a preview (`PreviewEngine.paint`), and shows one without changing the document (`glimpse`), set by the editor; null without a canvas. */
export const previewCanvas: { paint: (() => Promise<unknown>) | null; glimpse?: GlimpseCanvas | null } = { paint: null }

/**
 * The parts of a `PreviewEngine` every editor preview shares: `run` for its commands, and taking
 * the step away, neither drawn nor told to the panels until `createPreview` asks.
 */
export function previewSteps(run: PreviewRun) {
  const quietly = (command: string, params: Record<string, unknown>) =>
    previewCanvas.paint ? run(command, params, { x0: 0, y0: 0, x1: 0, y1: 0 }, { refresh: 'none' }) : run(command, params, null)
  return {
    quietly,
    // The step leaves the history, Redo included (History's delete), so a cancelled preview cannot
    // come back by Redo; where the host denies that, it is undone instead.
    undo: async () => {
      if ((await quietly('history.deleteState', {})) === null) await quietly('edit.undo', {})
    },
    paint: async () => previewCanvas.paint?.(),
    // A command that only reads: the refresh every command ends with is what is wanted.
    refresh: async () => (previewCanvas.paint ? run('timeline.info', {}, { x0: 0, y0: 0, x1: 0, y1: 0 }).catch(() => undefined) : undefined),
  }
}

export type Preview = {
  /** `more`: whether newer values are already waiting once these are drawn (the panels then wait for those). */
  show: (params: Record<string, unknown>, more?: () => boolean) => Promise<void>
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
/** How many of those calls are not done yet. */
let waiting = 0

/** `task` after every preview's call so far, whichever dialog's. */
export function serially<T>(task: () => Promise<T>): Promise<T> {
  waiting += 1
  const next = queue.then(task, task).finally(() => {
    waiting -= 1
  })
  queue = next.catch(() => undefined)
  return next
}

/** Until every preview's call so far is done, or null when none is under way: a command run in between would come between a preview and its undo. */
export const previewsUnderWay = (): Promise<unknown> | null => (waiting ? queue : null)

export function createPreview(engine: PreviewEngine, schedule: (task: () => void, ms: number) => unknown = setTimeout, unschedule: (handle: unknown) => void = (handle) => clearTimeout(handle as ReturnType<typeof setTimeout>)): Preview {
  // The preview on the canvas: its values and the revision its run left.
  let applied: { key: string; revision: number } | null = null
  let pendingEnd: unknown = null
  const cancelEnd = () => {
    if (pendingEnd !== null) unschedule(pendingEnd)
    pendingEnd = null
  }
  const undoApplied = async () => {
    const mine = applied
    applied = null
    if (mine && engine.revision() === mine.revision) await engine.undo()
  }
  /** The last preview taken away and `run`; the canvas gets no pixels of the document in between. */
  const replaced = async <T>(run: () => Promise<T>): Promise<T> => {
    let whole = () => {}
    if (applied) between = new Promise((done) => (whole = done))
    try {
      await undoApplied()
      return await run()
    } finally {
      between = null
      whole()
    }
  }
  /** `task`, then the canvas and the panels as it left the document, refused or not. */
  const thenShown = async <T>(task: () => Promise<T>, more: () => boolean = () => false): Promise<T> => {
    let refused = true
    try {
      const answer = await task()
      refused = false
      return answer
    } finally {
      await engine.paint?.()
      if (refused || !more()) await engine.refresh?.()
    }
  }
  const drop = () => serially(() => (applied ? thenShown(undoApplied) : Promise.resolve()))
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
    show(params, more) {
      cancelEnd()
      return serially(() =>
        thenShown(async () => {
          const revision = await replaced(() => runOnce(params))
          applied = revision === null ? null : { key: paramsKey(params), revision }
        }, more),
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
      return serially(async () => {
        const kept = applied
        if (kept && kept.key === paramsKey(params) && engine.revision() === kept.revision) {
          applied = null
          return
        }
        await thenShown(() => replaced(() => engine.run(params)))
      })
    },
  }
}

/** How long the values must stay the same before the preview runs again. */
export const PREVIEW_DEBOUNCE_MS = 150

/** Shows the first values of `preview`. Refused, it is over: the dialog turns it off, and values that move on must not bring it back. */
export async function beginPreview(preview: Preview, params: Record<string, unknown>) {
  try {
    await preview.show(params)
  } catch (error) {
    await preview.drop()
    throw error
  }
}

/**
 * The first edit of an image stores all of its pixels, and every later one those it changed. The
 * engine encodes them while nobody is using it (`encodeAhead`, `bindings/wasm` `glimpse.rs`), a
 * few at a time so a command never waits for more than one turn: the edit itself is then quick.
 */

/** How long the hands rest before a turn. */
const REST_MS = 200
/** Tiles in one turn: about 10 ms. */
const TILES = 2

export type AheadEngine = {
  /** `encodeAhead`: whether anything is left; `again` looks anew at what there is to do. */
  encode: (tiles: number, again: boolean) => Promise<boolean>
  /** Whether nobody has used the editor for that many milliseconds. */
  resting: (ms: number) => boolean
  wait: (ms: number) => Promise<unknown>
}

/** `start` encodes what the next edit will store; called again (an image opened, a dialog's values shown) it looks anew. */
export function encodingAhead({ encode, resting, wait }: AheadEngine) {
  let again = false
  let running: Promise<void> | null = null
  let stopped = false
  const run = async () => {
    for (let more = true; (more || again) && !stopped; ) {
      if (!resting(REST_MS)) {
        await wait(REST_MS)
        continue
      }
      const fresh = again
      again = false
      more = await encode(TILES, fresh)
    }
  }
  return {
    start() {
      again = true
      running ??= run()
        // The image is closed, or its engine is gone: the edit encodes for itself.
        .catch(() => undefined)
        .finally(() => {
          running = null
        })
    },
    stop() {
      stopped = true
    },
    /** Until nothing is left to do (for tests). */
    get done() {
      return running ?? Promise.resolve()
    },
  }
}

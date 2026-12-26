/**
 * The image's tiles and kept parts in the host's asset store (Kit UI protocol section 7k,
 * `asset.put` and `asset.get`; the kit asset standard). The KDM state names every tile of a layer,
 * mask, channel or video frame, and every other binary (the ICC profile, PSD parts kept verbatim,
 * an embedded object's source), by its asset reference (`KitModel` M30:
 * `{ asset: "kition-asset:<sha256>", mime, size? }`); a change carries only that reference, never
 * the bytes. The host keeps the bytes: on the person's machine in the workspace's
 * `.kition/objects/`, on Kition One in its object store.
 *
 * - Every asset the image comes to name is kept in the host's store once ([`PhotoAssets.sync`]):
 *   the engine lists the ones it has not listed before (`newAssets`), so a sync after a stroke puts
 *   the few tiles the stroke made, not the image. Puts run a few at a time ([`CONCURRENCY`]); one
 *   that fails goes back on the engine's list (`assetsNotKept`) and is tried again a moment later
 *   and at the next sync. A `.kphoto` names its tiles and holds none, so it is written only once the
 *   host has them all ([`PhotoAssets.keep`]).
 * - The engine draws the pixels itself, so it is handed the bytes of those it shows and lacks (a
 *   collaborator's new tiles, an image opened from its content), read from the host (`wantedAssets`,
 *   then `addAsset`; not an edit). The SDK reads each hash once per page. A tile the host does not
 *   have yet (its author's put has not landed) is asked for again a moment later ([`RETRY_MS`]);
 *   the editor is told while some are on their way and when the tries end without them (`onPixels`).
 *
 * The host and the engine come in as plain functions, so this module runs without a browser.
 */
import { assetHashOf } from '@kition/sdk/protocol'

/** A reference to bytes the host keeps (`KitModel` M30), as the engine lists them. */
export type AssetRef = { asset: string; mime: string; name?: string; size?: number }

/** The host's asset services, as the SDK offers them (`hostKeepsAssets`, `putAsset`, `getAsset`). */
export type AssetStore = {
  keeps(): boolean
  put(bytes: Uint8Array, mime: string): Promise<string | null>
  get(ref: string): Promise<{ bytes: ArrayBuffer; mime: string } | null>
}

/** The engine's asset members. */
export type AssetEngine = {
  /** The assets it names that it has not listed before, as asset references. */
  fresh(): Promise<AssetRef[]>
  /** Puts references it listed, which could not be kept, back on its list. */
  unkept(refs: string[]): Promise<void>
  /** The bytes of one, when the engine holds them (else empty). */
  bytes(ref: string): Promise<Uint8Array>
  /** The references of the assets it shows and lacks. */
  wanted(): Promise<string[]>
  /** Hands it many assets' bytes at once (it reads again once); answers whether what it shows changed. */
  give(assets: Array<{ ref: string; bytes: Uint8Array }>): Promise<boolean>
}

/** How many puts or gets run at once. */
export const CONCURRENCY = 8
/** How many assets' bytes one hand-over to the engine carries at most. */
export const GIVE_BATCH = 128

/** Asset bytes as the engine's `addAssets` takes them: `(64-byte hex hash, u64 LE length, bytes) * N`. */
export function assetBundle(assets: ReadonlyArray<{ ref: string; bytes: Uint8Array }>): Uint8Array {
  const kept = assets.flatMap(({ ref, bytes }) => {
    const hash = assetHashOf(ref)
    return hash ? [{ hash, bytes }] : []
  })
  const size = kept.reduce((n, a) => n + 72 + a.bytes.byteLength, 0)
  const out = new Uint8Array(size)
  const view = new DataView(out.buffer)
  let at = 0
  for (const { hash, bytes } of kept) {
    out.set(new TextEncoder().encode(hash), at)
    view.setBigUint64(at + 64, BigInt(bytes.byteLength), true)
    out.set(bytes, at + 72)
    at += 72 + bytes.byteLength
  }
  return out
}
/** Why a file that names the image's tiles was not written ([`PhotoAssets.keep`]); `io/errors.ts` words it. */
export const NOT_KEPT = 'the host has not kept all of the image\'s pixels, and a Kition Image names them without holding them: it was not written'

/** How long until a tile the host did not have, or did not keep, is tried again, at most [`RETRIES`] times. */
export const RETRY_MS = 400
export const RETRIES = 8

/** Whether the engine has all it shows: `loading` while it is asked for, `missing` once the tries ended without it. */
export type Pixels = 'here' | 'loading' | 'missing'

type Timers = { setTimeout: (run: () => void, ms: number) => unknown; clearTimeout: (handle: unknown) => void }

/** Runs `work` over `items`, at most `limit` at once; answers the results in order. */
export async function pool<T, R>(items: readonly T[], limit: number, work: (item: T) => Promise<R>): Promise<R[]> {
  const out = new Array<R>(items.length)
  let next = 0
  const lane = async () => {
    while (next < items.length) {
      const i = next++
      out[i] = await work(items[i]!)
    }
  }
  await Promise.all(Array.from({ length: Math.min(limit, items.length) }, lane))
  return out
}

/**
 * Keeps the image's assets in the host's store and hands the engine the ones it lacks. One `sync`
 * runs at a time; a call made meanwhile runs once more after it. `onShown` is told when bytes
 * handed over later (a retry) changed what the engine shows; `onPixels`, whether all it shows is
 * here ([`Pixels`]), when that changes.
 */
export class PhotoAssets {
  private running: Promise<boolean> | null = null
  private again = false
  private retry: unknown = null
  private retries = 0
  private closed = false
  /** Whether the host did not take some of the assets the last sync put. */
  private refused = false
  private pixels: Pixels = 'here'
  private readonly store: AssetStore
  private readonly engine: AssetEngine
  private readonly onShown: () => void
  private readonly timers: Timers
  private readonly onPixels: (pixels: Pixels) => void

  constructor(store: AssetStore, engine: AssetEngine, onShown: () => void = () => undefined, timers: Timers = { setTimeout: (run, ms) => globalThis.setTimeout(run, ms), clearTimeout: (handle) => globalThis.clearTimeout(handle as number) }, onPixels: (pixels: Pixels) => void = () => undefined) {
    this.store = store
    this.engine = engine
    this.onShown = onShown
    this.timers = timers
    this.onPixels = onPixels
  }

  /** Answers whether the engine took bytes (what it shows changed). */
  sync(): Promise<boolean> {
    if (this.running) {
      this.again = true
      return this.running
    }
    const run = async () => {
      let took = false
      do {
        this.again = false
        took = (await this.once()) || took
      } while (this.again && !this.closed)
      return took
    }
    this.running = run().finally(() => {
      this.running = null
    })
    return this.running
  }

  /**
   * Before a file that only names the image's assets is written: puts those the host has not kept
   * yet, and throws ([`NOT_KEPT`]) when it did not take them all, so no such file is.
   */
  async keep(): Promise<void> {
    await this.sync()
    if (this.refused) throw new Error(NOT_KEPT)
  }

  close() {
    this.closed = true
    if (this.retry != null) this.timers.clearTimeout(this.retry)
    this.retry = null
  }

  private async once(): Promise<boolean> {
    if (!this.store.keeps() || this.closed) return false
    const fresh = await this.engine.fresh().catch(() => [] as AssetRef[])
    const failed: string[] = []
    await pool(fresh, CONCURRENCY, async ({ asset: ref, mime }) => {
      const bytes = await this.engine.bytes(ref).catch(() => new Uint8Array())
      const kept = bytes.byteLength ? await this.store.put(bytes, mime).catch(() => null) : null
      if (kept !== ref) failed.push(ref)
    })
    this.refused = failed.length > 0
    if (failed.length) await this.engine.unkept(failed).catch(() => undefined)
    const wanted = await this.engine.wanted().catch(() => [] as string[])
    type Found = { ref: string; bytes: Uint8Array }
    const found = await pool(wanted, CONCURRENCY, async (ref): Promise<Found | null> => {
      const asset = await this.store.get(ref).catch(() => null)
      return asset ? { ref, bytes: new Uint8Array(asset.bytes) } : null
    })
    const got = found.filter((asset): asset is Found => asset !== null)
    let took = false
    // The engine reads what it was given again once per hand-over: a layer's tiles go together.
    for (let i = 0; i < got.length; i += GIVE_BATCH) {
      if (await this.engine.give(got.slice(i, i + GIVE_BATCH)).catch(() => false)) took = true
    }
    // Some were not in the host's store yet (the author's put lands after the change), or the host
    // did not take one: try again.
    const lacking = got.length < wanted.length
    if (lacking || failed.length) this.later()
    else this.retries = 0
    this.tell(!lacking ? 'here' : this.retry != null ? 'loading' : 'missing')
    return took
  }

  private tell(pixels: Pixels) {
    if (this.pixels === pixels || this.closed) return
    this.pixels = pixels
    this.onPixels(pixels)
  }

  private later() {
    if (this.retry != null || this.closed || this.retries >= RETRIES) return
    this.retries++
    this.retry = this.timers.setTimeout(() => {
      this.retry = null
      void this.sync().then((took) => took && this.onShown())
    }, RETRY_MS * this.retries)
  }
}

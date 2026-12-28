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
 *   host has those that very file names ([`PhotoAssets.keep`]), whatever is edited meanwhile.
 * - The engine draws the pixels itself, so it is handed the bytes of those it shows and lacks (a
 *   collaborator's new tiles, an image opened from its content), read from the host (`wantedAssets`,
 *   then `addAsset`; not an edit). The SDK reads each hash once per page. A tile the host does not
 *   have yet (its author's put has not landed) is asked for again a moment later ([`RETRY_MS`]);
 *   the editor is told while some are on their way and when the tries end without them (`onPixels`).
 *   A file that carries its own pixels waits for those on their way, a while at most
 *   ([`PhotoAssets.arrived`]); what nobody has any more never keeps it from being saved.
 *
 * The host and the engine come in as plain functions, so this module runs without a browser.
 */
import { assetHashOf } from '@kition/base/protocol'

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
  /** The assets the bytes of a `.kphoto` name without carrying them; `size` only of those the engine has. */
  named(file: Uint8Array): Promise<AssetRef[]>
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
/** How long a file that carries its own pixels waits for those on their way, at most ([`PhotoAssets.arrived`]). */
export const WAIT_MS = 20_000

/**
 * Whether the engine has all it shows: `loading` while it is asked for, `missing` once the tries, or
 * the wait for them, ended without it; from then on it is `missing` until it is `here`.
 */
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
 * here ([`Pixels`]), when that changes, with how many of its assets are not.
 */
export class PhotoAssets {
  private running: Promise<boolean> | null = null
  private again = false
  private retry: unknown = null
  private retries = 0
  private closed = false
  private pixels: Pixels = 'here'
  /** How many assets the engine shows and lacks, as last asked. */
  private lacking = 0
  /** The assets the host is known to have: it took them, or handed them over. */
  private readonly kept = new Set<string>()
  /** Those being put, so one is put once however many ask for it. */
  private readonly puts = new Map<string, Promise<boolean>>()
  /** Who waits for the pixels on their way, and what ends the wait. */
  private readonly waiting = new Set<() => void>()
  private limit: unknown = null
  private readonly store: AssetStore
  private readonly engine: AssetEngine
  private readonly onShown: () => void
  private readonly timers: Timers
  private readonly onPixels: (pixels: Pixels, lacking: number) => void

  constructor(store: AssetStore, engine: AssetEngine, onShown: () => void = () => undefined, timers: Timers = { setTimeout: (run, ms) => globalThis.setTimeout(run, ms), clearTimeout: (handle) => globalThis.clearTimeout(handle as number) }, onPixels: (pixels: Pixels, lacking: number) => void = () => undefined) {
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
   * Before `file`, the bytes of a `.kphoto`, is written: puts what it names and does not carry in
   * the host's store, and throws ([`NOT_KEPT`]) when the host did not take one the engine has, so
   * that no file names pixels that only this page holds. What the image shows now does not matter to
   * it, and what the engine lacks itself (nobody may have it any more) does not keep it from being
   * written.
   */
  async keep(file: Uint8Array): Promise<void> {
    if (!this.store.keeps()) return
    const ours = (await this.engine.named(file)).filter((named) => named.size !== undefined && !this.kept.has(named.asset))
    const kept = await pool(ours, CONCURRENCY, ({ asset, mime }) => this.put(asset, mime))
    if (kept.includes(false)) throw new Error(NOT_KEPT)
  }

  /**
   * Resolves once the pixels on their way are here, or the wait for them ended ([`WAIT_MS`] at
   * most): what a file that carries its own pixels waits for before it is written. At once when
   * none are on their way.
   */
  arrived(): Promise<void> {
    if (this.pixels !== 'loading' || this.closed) return Promise.resolve()
    this.limit ??= this.timers.setTimeout(() => this.tell('missing'), WAIT_MS)
    return new Promise((resolve) => this.waiting.add(resolve))
  }

  /** Asks once more for what is missing, as a file was just written without it. */
  look() {
    void this.sync().then((took) => took && this.onShown())
  }

  close() {
    this.closed = true
    if (this.retry != null) this.timers.clearTimeout(this.retry)
    this.retry = null
    this.go()
  }

  /** Puts the asset `ref` in the host's store; answers whether the host has it then. */
  private put(ref: string, mime: string): Promise<boolean> {
    if (this.kept.has(ref)) return Promise.resolve(true)
    const under = this.puts.get(ref)
    if (under) return under
    const put = (async () => {
      const bytes = await this.engine.bytes(ref).catch(() => new Uint8Array())
      const kept = bytes.byteLength > 0 && (await this.store.put(bytes, mime).catch(() => null)) === ref
      if (kept) this.kept.add(ref)
      return kept
    })().finally(() => this.puts.delete(ref))
    this.puts.set(ref, put)
    return put
  }

  private async once(): Promise<boolean> {
    if (!this.store.keeps() || this.closed) return false
    const fresh = await this.engine.fresh().catch(() => [] as AssetRef[])
    const failed: string[] = []
    await pool(fresh, CONCURRENCY, async ({ asset: ref, mime }) => {
      if (!(await this.put(ref, mime))) failed.push(ref)
    })
    if (failed.length) await this.engine.unkept(failed).catch(() => undefined)
    const wanted = await this.engine.wanted().catch(() => [] as string[])
    this.lacking = wanted.length
    if (wanted.length) this.tell('loading')
    type Found = { ref: string; bytes: Uint8Array }
    const found = await pool(wanted, CONCURRENCY, async (ref): Promise<Found | null> => {
      const asset = await this.store.get(ref).catch(() => null)
      return asset ? { ref, bytes: new Uint8Array(asset.bytes) } : null
    })
    const got = found.filter((asset): asset is Found => asset !== null)
    for (const { ref } of got) this.kept.add(ref)
    let took = false
    // The engine reads what it was given again once per hand-over: a layer's tiles go together.
    for (let i = 0; i < got.length; i += GIVE_BATCH) {
      if (await this.engine.give(got.slice(i, i + GIVE_BATCH)).catch(() => false)) took = true
    }
    // Some were not in the host's store yet (the author's put lands after the change), or the host
    // did not take one: try again.
    this.lacking = wanted.length - got.length
    if (this.lacking || failed.length) this.later()
    else this.retries = 0
    if (!this.lacking) this.tell('here')
    else if (this.retry == null) this.tell('missing')
    return took
  }

  private tell(pixels: Pixels) {
    if (this.closed || this.pixels === pixels || (this.pixels === 'missing' && pixels === 'loading')) return
    this.pixels = pixels
    this.onPixels(pixels, this.lacking)
    if (pixels !== 'loading') this.go()
  }

  /** Ends the wait of those who wait for the pixels on their way. */
  private go() {
    if (this.limit != null) this.timers.clearTimeout(this.limit)
    this.limit = null
    const waiting = [...this.waiting]
    this.waiting.clear()
    for (const resolve of waiting) resolve()
  }

  private later() {
    if (this.retry != null || this.closed || this.retries >= RETRIES) return
    this.retries++
    this.retry = this.timers.setTimeout(() => {
      this.retry = null
      this.look()
    }, RETRY_MS * this.retries)
  }
}

// The image's assets in the host's store (assets.ts): new tiles kept once, a few at a time; one
// the host could not keep tried again; the engine handed the tiles it shows and lacks; one not in
// the host's store yet asked for again a moment later.
import test from 'node:test'
import assert from 'node:assert/strict'
import { CONCURRENCY, GIVE_BATCH, NOT_KEPT, PhotoAssets, RETRIES, WAIT_MS, assetBundle, pool } from './assets.ts'

const ref = (n) => 'kition-asset:' + String(n).padStart(64, '0')
/** A `.kphoto` of these tests: the references it names. */
const file = (...names) => new TextEncoder().encode(JSON.stringify(names))
const later = (ms = 5) => new Promise((resolve) => setTimeout(resolve, ms))

function fakes({ fresh = [], wanted = [], store = new Map(), failPut = new Set(), lost = new Set() } = {}) {
  const calls = { put: [], get: [], give: [], unkept: [], inFlight: 0, most: 0 }
  const host = {
    keeps: () => true,
    put: async (bytes, mime) => {
      calls.inFlight++
      calls.most = Math.max(calls.most, calls.inFlight)
      await new Promise((resolve) => setTimeout(resolve, 1))
      calls.inFlight--
      const name = 'kition-asset:' + new TextDecoder().decode(bytes)
      calls.put.push([name, mime])
      if (failPut.has(name)) return null
      store.set(name, bytes)
      return name
    },
    get: async (name) => {
      calls.get.push(name)
      return store.has(name) ? { bytes: store.get(name).buffer, mime: 'x' } : null
    },
  }
  let listed = fresh.slice()
  const shown = new Set()
  const engine = {
    fresh: async () => { const out = listed.map((r) => ({ asset: r, mime: 'application/x-kition-photo-tile+zstd' })); listed = []; return out },
    named: async (bytes) => JSON.parse(new TextDecoder().decode(bytes)).map((r) => ({ asset: r, mime: 'application/x-kition-photo-tile+zstd', ...(lost.has(r) ? {} : { size: 64 }) })),
    unkept: async (refs) => { calls.unkept.push(...refs); listed.push(...refs) },
    bytes: async (r) => new TextEncoder().encode(r.slice('kition-asset:'.length)),
    wanted: async () => wanted.filter((r) => !shown.has(r)),
    give: async (assets) => { calls.gives = (calls.gives ?? 0) + 1; for (const { ref: r } of assets) { calls.give.push(r); shown.add(r) } return assets.some(({ bytes }) => bytes.byteLength > 0) },
  }
  return { host, engine, calls, store, shown }
}

function timers() {
  const queued = []
  return { queued, setTimeout: (run, ms) => queued.push({ run, ms }), clearTimeout: () => undefined, fire: () => { for (const t of queued.splice(0)) t.run() } }
}

test('new tiles are kept in the host\'s store once, a few at a time', async () => {
  const many = Array.from({ length: 40 }, (_, i) => ref(i))
  const f = fakes({ fresh: many })
  const assets = new PhotoAssets(f.host, f.engine, undefined, timers())
  await assets.sync()
  assert.equal(f.calls.put.length, 40)
  assert.ok(f.calls.most <= CONCURRENCY, `at most ${CONCURRENCY} at once (${f.calls.most})`)
  await assets.sync()
  assert.equal(f.calls.put.length, 40, 'nothing kept twice')
})

test('a tile the host could not keep is tried again at the next sync', async () => {
  const f = fakes({ fresh: [ref(1), ref(2)], failPut: new Set([ref(2)]) })
  const assets = new PhotoAssets(f.host, f.engine, undefined, timers())
  await assets.sync()
  assert.deepEqual(f.calls.unkept, [ref(2)])
  f.store.clear()
  await assets.sync()
  assert.deepEqual(f.calls.put.map(([name]) => name), [ref(1), ref(2), ref(2)])
})

test('a tile the host could not keep is tried again a moment later, without another change', async () => {
  const failPut = new Set([ref(1)])
  const f = fakes({ fresh: [ref(1)], failPut })
  const clock = timers()
  const assets = new PhotoAssets(f.host, f.engine, undefined, clock)
  await assets.sync()
  assert.equal(clock.queued.length, 1, 'tried again later')
  failPut.clear()
  clock.fire()
  await assets.sync()
  assert.ok(f.store.has(ref(1)))
  assert.equal(clock.queued.length, 0, 'nothing left to try')
})

test('a file that names the tiles waits until the host has them all, and is not written while one is not', async () => {
  const failPut = new Set([ref(2)])
  const f = fakes({ fresh: [ref(1), ref(2)], failPut })
  const assets = new PhotoAssets(f.host, f.engine, undefined, timers())
  const poster = file(ref(1), ref(2))
  // The sync of the last change is still on its way when the save asks: each tile is put once.
  void assets.sync()
  await assert.rejects(assets.keep(poster), { message: NOT_KEPT })
  assert.equal(f.calls.put.length, 2)
  failPut.clear()
  await assets.keep(poster)
  assert.deepEqual([...f.store.keys()].sort(), [ref(1), ref(2)], 'both are there before the file')
  await assets.keep(poster)
  assert.equal(f.calls.put.length, 3, 'and none is put again for the next file')
})

test('a file waits for the tiles it names itself, not for those the image shows since', async () => {
  // The file names tile 1, which the host does not take; an edit has put tile 2 in its place.
  const failPut = new Set([ref(1)])
  const f = fakes({ fresh: [ref(2)], failPut })
  const assets = new PhotoAssets(f.host, f.engine, undefined, timers())
  await assets.sync()
  await assert.rejects(assets.keep(file(ref(1))), { message: NOT_KEPT })
  failPut.clear()
  await assets.keep(file(ref(1)))
  assert.ok(f.store.has(ref(1)))
})

test('edits that go on do not hold a file that is being written', async () => {
  const f = fakes()
  const assets = new PhotoAssets(f.host, f.engine, undefined, timers())
  let edits = 0
  f.engine.fresh = async () => {
    await later(0)
    edits += 1
    if (edits < 60) void assets.sync()
    return [{ asset: ref(100 + edits), mime: 'x' }]
  }
  const editing = assets.sync()
  await assets.keep(file(ref(1)))
  assert.ok(f.store.has(ref(1)) && edits < 60, `written while edits go on (${edits})`)
  await editing
})

test('a tile the engine does not have either does not keep the file from being written', async () => {
  const f = fakes({ lost: new Set([ref(3)]) })
  const assets = new PhotoAssets(f.host, f.engine, undefined, timers())
  await assets.keep(file(ref(1), ref(3)))
  assert.deepEqual(f.calls.put.map(([name]) => name), [ref(1)])
})

test('a file that carries its pixels waits for those on their way, and no longer than a while', async () => {
  const store = new Map()
  const wait = (assets) => { const seen = { done: false }; void assets.arrived().then(() => (seen.done = true)); return seen }
  const f = fakes({ wanted: [ref(8)], store })
  const clock = timers()
  const told = []
  const assets = new PhotoAssets(f.host, f.engine, undefined, clock, (pixels, lacking) => told.push([pixels, lacking]))
  const before = wait(assets)
  await later()
  assert.ok(before.done, 'nothing is on its way')
  await assets.sync()
  const arriving = wait(assets)
  await later()
  assert.ok(!arriving.done, 'one is')
  store.set(ref(8), new TextEncoder().encode('8'))
  await assets.sync()
  await later()
  assert.ok(arriving.done, 'it came')

  // Nobody has it any more: the wait ends, once, and the person is told how many are missing.
  const g = fakes({ wanted: [ref(8), ref(9)], store: new Map([[ref(9), new TextEncoder().encode('9')]]) })
  const lost = new PhotoAssets(g.host, g.engine, undefined, clock, (pixels, lacking) => told.push([pixels, lacking]))
  told.length = clock.queued.length = 0
  await lost.sync()
  const waiting = wait(lost)
  await later()
  assert.ok(!waiting.done)
  const limit = clock.queued.find(({ ms }) => ms === WAIT_MS)
  limit.run()
  await later()
  assert.ok(waiting.done)
  await lost.sync()
  assert.deepEqual(told, [['loading', 2], ['missing', 1]])
  const next = wait(lost)
  await later()
  assert.ok(next.done, 'the next save does not wait again')
})

test('when the tries end with tiles still missing the editor is told, and told again when they come', async () => {
  const store = new Map()
  const f = fakes({ wanted: [ref(8)], store })
  const clock = timers()
  const told = []
  const assets = new PhotoAssets(f.host, f.engine, undefined, clock, (pixels) => told.push(pixels))
  await assets.sync()
  for (let i = 0; i < RETRIES; i++) {
    assert.deepEqual(told, ['loading'], `try ${i}`)
    clock.fire()
    await new Promise((resolve) => setTimeout(resolve, 2))
  }
  assert.deepEqual(told, ['loading', 'missing'])
  await assets.sync()
  assert.deepEqual(told, ['loading', 'missing'], 'once')
  store.set(ref(8), new TextEncoder().encode('8'))
  await assets.sync()
  assert.deepEqual(told, ['loading', 'missing', 'here'])
})

test('the engine is handed the tiles it lacks; one not in the store yet is asked for again', async () => {
  const store = new Map([[ref(7), new TextEncoder().encode('7')]])
  const f = fakes({ wanted: [ref(7), ref(8)], store })
  const clock = timers()
  let redrawn = 0
  const assets = new PhotoAssets(f.host, f.engine, () => redrawn++, clock)
  assert.equal(await assets.sync(), true, 'what the engine shows changed')
  assert.deepEqual(f.calls.give, [ref(7)])
  assert.equal(clock.queued.length, 1, 'the missing one is asked for again later')
  store.set(ref(8), new TextEncoder().encode('8'))
  clock.fire()
  await new Promise((resolve) => setTimeout(resolve, 5))
  assert.deepEqual(f.calls.give, [ref(7), ref(8)])
  assert.equal(redrawn, 1, 'the canvas redraws when it comes')
})

test('a host that keeps no assets is never asked', async () => {
  const f = fakes({ fresh: [ref(1)], wanted: [ref(2)] })
  f.host.keeps = () => false
  const assets = new PhotoAssets(f.host, f.engine, undefined, timers())
  assert.equal(await assets.sync(), false)
  assert.deepEqual([f.calls.put, f.calls.get], [[], []])
})

test('pool keeps the order of its results', async () => {
  assert.deepEqual(await pool([3, 1, 2], 2, async (n) => { await new Promise((r) => setTimeout(r, n)); return n * 10 }), [30, 10, 20])
})

test('the tiles found go to the engine together, a batch at a time', async () => {
  const many = Array.from({ length: GIVE_BATCH + 3 }, (_, i) => ref(i))
  const store = new Map(many.map((r) => [r, new TextEncoder().encode('x')]))
  const f = fakes({ wanted: many, store })
  await new PhotoAssets(f.host, f.engine, undefined, timers()).sync()
  assert.equal(f.calls.give.length, many.length)
  assert.equal(f.calls.gives, 2, 'two hand-overs, not one per tile')
})

test('a bundle is hash, length and bytes per asset', () => {
  const bundle = assetBundle([{ ref: ref(1), bytes: new Uint8Array([7, 8]) }])
  assert.equal(bundle.byteLength, 64 + 8 + 2)
  assert.equal(new TextDecoder().decode(bundle.slice(0, 64)), ref(1).slice('kition-asset:'.length))
  assert.equal(new DataView(bundle.buffer).getBigUint64(64, true), 2n)
  assert.deepEqual([...bundle.slice(72)], [7, 8])
})

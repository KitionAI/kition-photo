// The view state (H9): the shared shape { v: 1, camera } beside Photo's own fields, and written a
// second after the view rests, at once when the page goes away, never before the kept view is back.
import test from 'node:test'
import assert from 'node:assert/strict'
import { VIEW_STATE_PAUSE_MS, cameraOf, viewWriter, withCamera } from './viewStateShape.ts'

test('the camera sits beside the engine\'s fields, and a kept one is read back', () => {
  const engine = { state: { v: 1, collapsed: [3], frame: 5 } }
  const kept = withCamera(engine, { x: 10, y: 20, zoom: 2 })
  assert.deepEqual(kept.state, { v: 1, collapsed: [3], frame: 5, camera: { x: 10, y: 20, zoom: 2 } })
  assert.deepEqual(cameraOf(kept.state), { x: 10, y: 20, zoom: 2 })
  assert.deepEqual(withCamera({ state: null }, { x: 0, y: 0, zoom: 1 }).state, { v: 1, camera: { x: 0, y: 0, zoom: 1 } })
  assert.deepEqual(withCamera(undefined, null), { state: null })
  assert.equal(cameraOf({ v: 2, camera: { x: 0, y: 0, zoom: 1 } }), null, 'another version')
  assert.equal(cameraOf({ v: 1, camera: { x: 0, y: 0, zoom: 0 } }), null, 'no zoom')
})

test('the view is written a pause after it rests, at once when the page goes, never before it is back', () => {
  const queued = []
  const timers = { setTimeout: (run, ms) => queued.push({ run, ms }) - 1, clearTimeout: (i) => { if (queued[i]) queued[i].run = () => {} } }
  let writes = 0
  const writer = viewWriter(() => writes++, timers)
  writer.moved()
  writer.now()
  assert.equal(writes, 0, 'not before the kept view is back')
  writer.ready()
  writer.moved()
  writer.moved()
  assert.equal(queued.at(-1).ms, VIEW_STATE_PAUSE_MS)
  for (const t of queued.splice(0)) t.run()
  assert.equal(writes, 1, 'once, after the last move')
  writer.moved()
  writer.now()
  for (const t of queued.splice(0)) t.run()
  assert.equal(writes, 2, 'the page going writes at once, and the pending pause is dropped')
})

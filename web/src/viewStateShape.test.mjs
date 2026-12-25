// The view state (H9): the shared shape { v: 1, camera } beside Photo's own fields, and written a
// second after the view rests, at once when the page goes away, never before the kept view is back.
import test from 'node:test'
import assert from 'node:assert/strict'
import { VIEW_STATE_PAUSE_MS, cameraOf, putBackView, viewWriter, withCamera } from './viewStateShape.ts'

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

test('the kept camera goes back once the canvas is laid out, not after the engine has answered', async () => {
  const camera = { x: 10, y: 20, zoom: 2 }
  const shown = []
  const frames = []
  let laidOut = false
  let answer
  let done = false
  const put = putBackView(camera, () => new Promise((resolve) => { answer = resolve }), (one) => laidOut && shown.push(one) > 0, () => true, (run) => frames.push(run)).then(() => { done = true })
  frames.shift()()
  assert.deepEqual(shown, [], 'not before the canvas is laid out')
  laidOut = true
  frames.shift()()
  assert.deepEqual(shown, [camera], 'shown while the engine still works')
  assert.equal(frames.length, 0, 'once')
  await Promise.resolve()
  assert.equal(done, false, 'the view is back only with the engine\'s part')
  answer()
  await put
  assert.deepEqual(shown, [camera], 'a zoom made meanwhile stays')
})

test('a kept view without a camera, a refused engine part and a document closed meanwhile end quietly', async () => {
  const never = () => assert.fail('nothing to show')
  await putBackView(null, () => Promise.resolve(), never, () => true, never)
  await putBackView({ x: 0, y: 0, zoom: 1 }, () => Promise.reject(new Error('no')), () => true, () => true, never)
  await putBackView({ x: 0, y: 0, zoom: 1 }, () => Promise.resolve(), never, () => false, never)
})

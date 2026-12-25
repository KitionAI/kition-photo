// Encoding while nobody uses the editor (ahead.ts): when its turns come, and when they end.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { encodingAhead } from './ahead.ts'

function fakeEngine(tiles) {
  const calls = []
  const engine = {
    calls,
    left: tiles,
    busy: 0,
    encode: async (some, again) => {
      if (again) engine.left = tiles
      calls.push(again ? 'again' : 'more')
      engine.left -= some
      return engine.left > 0
    },
    resting: () => engine.busy <= 0,
    wait: async () => void (engine.busy -= 1),
  }
  return engine
}

test('all there is gets encoded, a few tiles a turn', async () => {
  const engine = fakeEngine(5)
  const ahead = encodingAhead(engine)
  ahead.start()
  await ahead.done
  assert.deepEqual(engine.calls, ['again', 'more', 'more'])
  // A dialog's values shown later: looked at anew.
  ahead.start()
  await ahead.done
  assert.deepEqual(engine.calls.slice(3), ['again', 'more', 'more'])
})

test('no turn comes while the editor is used', async () => {
  const engine = fakeEngine(2)
  engine.busy = 3
  const waits = []
  const ahead = encodingAhead({ ...engine, resting: () => engine.busy <= 0, wait: async (ms) => void (waits.push(ms), (engine.busy -= 1)) })
  ahead.start()
  await ahead.done
  assert.equal(waits.length, 3)
  assert.deepEqual(engine.calls, ['again'])
})

test('a start in the middle of a turn looks anew at the next one', async () => {
  const engine = fakeEngine(4)
  const ahead = encodingAhead(engine)
  // The first turn is already under way when the second start comes.
  ahead.start()
  ahead.start()
  await ahead.done
  assert.deepEqual(engine.calls, ['again', 'again', 'more'])
})

test('a closed image ends it, and an engine that is gone', async () => {
  const engine = fakeEngine(100)
  const ahead = encodingAhead({ ...engine, encode: async (...turn) => (engine.calls.length === 2 && ahead.stop(), engine.encode(...turn)) })
  ahead.start()
  await ahead.done
  assert.equal(engine.calls.length, 3)
  const gone = encodingAhead({ ...engine, encode: () => Promise.reject(new Error('closed')) })
  gone.start()
  await gone.done
})

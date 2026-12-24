// The live move's traffic with the engine: one offset at a time and only the latest, the changed
// area drawn again, a refused move that stops asking, and Escape drawing the area from the
// document. Run with `pnpm --dir web test:parity`.
import test from 'node:test'
import assert from 'node:assert/strict'
import { liveMove } from './liveMove.ts'

const tick = () => new Promise((resolve) => setTimeout(resolve, 0))

/** A fake engine: frames run when `nextFrame` is called; an offset is shown on `release`. */
function fakeEngine({ refuse = false } = {}) {
  const calls = []
  const frames = []
  const waiting = []
  return {
    calls,
    engine: {
      show: (request, dx, dy) => {
        calls.push(['show', request, dx, dy])
        if (refuse) return Promise.reject(new Error('position-locked'))
        return new Promise((resolve) => waiting.push(() => resolve([dx, dy, dx + 10, dy + 10])))
      },
      end: async () => {
        calls.push(['end'])
        return [0, 0, 50, 50]
      },
      repaint: async (area) => void calls.push(['repaint', area.x0, area.y0, area.x1, area.y1]),
      frame: (callback) => frames.push(callback),
    },
    nextFrame: async () => {
      for (const callback of frames.splice(0)) callback()
      await tick()
    },
    release: async () => {
      waiting.shift()?.()
      await tick()
      await tick()
    },
  }
}

test('offsets go one at a time, only the latest, each followed by the area it changed', async () => {
  const { engine, calls, nextFrame, release } = fakeEngine()
  let drawn = 0
  const move = liveMove(engine, { copy: true }, () => (drawn += 1))
  move.to(1, 0)
  move.to(2, 0)
  assert.equal(calls.length, 0, 'nothing is asked before the frame')
  await nextFrame()
  move.to(3, 0)
  move.to(4, 1)
  await nextFrame()
  assert.deepEqual(calls, [['show', '{"copy":true}', 2, 0]], 'the next offset waits for the one under way')
  assert.deepEqual(move.shown, { x: 0, y: 0 })
  await release()
  assert.deepEqual(move.shown, { x: 2, y: 0 })
  assert.equal(drawn, 1)
  await nextFrame()
  await release()
  assert.deepEqual(calls.slice(1), [['repaint', 2, 0, 12, 10], ['show', '{"copy":true}', 4, 1], ['repaint', 4, 1, 14, 11]])
  move.to(4, 1)
  await nextFrame()
  assert.equal(calls.length, 4, 'an offset already on the canvas is not asked again')
})

test('Escape draws the area from the document again; a release leaves that to the command', async () => {
  for (const committed of [false, true]) {
    const { engine, calls, nextFrame, release } = fakeEngine()
    const move = liveMove(engine, {}, () => undefined)
    move.to(5, 5)
    await nextFrame()
    const closed = move.close(committed)
    move.to(9, 9)
    await release()
    await closed
    await nextFrame()
    assert.deepEqual(calls, [['show', '{}', 5, 5], ['end'], ...(committed ? [] : [['repaint', 0, 0, 50, 50]])])
  }
})

test('a refused move asks no more and says so', async () => {
  const { engine, calls, nextFrame } = fakeEngine({ refuse: true })
  let drawn = 0
  const move = liveMove(engine, {}, () => (drawn += 1))
  move.to(5, 5)
  await nextFrame()
  await tick()
  assert.equal(move.failed, true)
  assert.equal(drawn, 1)
  move.to(6, 6)
  await nextFrame()
  assert.equal(calls.length, 1)
})

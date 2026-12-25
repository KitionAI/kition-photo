// A dialog's values on the canvas without a run (glimpse.ts): the order of what the engine is
// asked, that nothing runs before OK, and what the canvas asks for while a value moves.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { createGlimpse, glimpses, glimpseView, pixelBudget } from './glimpse.ts'
import { END_GRACE_MS } from './preview.ts'

/** An engine that writes down what it is asked; `hold()` makes the shows wait until it is released. */
function fakeEngine({ refuses = () => false } = {}) {
  const calls = []
  let frames = []
  let gate = Promise.resolve()
  return {
    calls,
    /** The next frame of the page. */
    async frame() {
      const now = frames
      frames = []
      for (const callback of now) callback()
      for (let turn = 0; turn < 20; turn += 1) await Promise.resolve()
    },
    hold() {
      let release
      gate = new Promise((done) => (release = done))
      return release
    },
    api: {
      show: async (params, moving) => {
        await gate
        if (refuses(params, moving)) throw new Error('refused')
        calls.push(`${moving ? 'move' : 'show'} ${params.radius}`)
      },
      end: async (kept) => void calls.push(kept ? 'kept' : 'dropped'),
      run: async (params) => void calls.push(`run ${params.radius}`),
      paint: async () => void calls.push('paint'),
      refresh: async () => void calls.push('refresh'),
      frame: (callback) => void frames.push(callback),
    },
  }
}

function fakeTimers() {
  const tasks = new Map()
  let next = 0
  return {
    schedule: (task, ms) => {
      assert.equal(ms, END_GRACE_MS)
      tasks.set((next += 1), task)
      return next
    },
    unschedule: (handle) => tasks.delete(handle),
    flush: () => {
      const now = [...tasks.values()]
      tasks.clear()
      for (const task of now) task()
    },
  }
}

test('values are shown without a run; OK runs once, and the copy goes after it', async () => {
  const { calls, api } = fakeEngine()
  const timers = fakeTimers()
  const preview = createGlimpse(api, timers.schedule, timers.unschedule)
  await preview.show({ radius: 5 })
  assert.equal(preview.shown, true)
  assert.deepEqual(calls, ['show 5', 'paint'])
  // PreviewDialog ends the preview before OK; the commit right after claims it.
  preview.end()
  await preview.commit({ radius: 5 })
  timers.flush()
  await preview.drop()
  assert.deepEqual(calls, ['show 5', 'paint', 'run 5', 'kept', 'paint', 'refresh'])
  assert.equal(preview.shown, false)
})

test('Cancel, and turning Preview off, only drop the copy', async () => {
  const { calls, api } = fakeEngine()
  const timers = fakeTimers()
  const preview = createGlimpse(api, timers.schedule, timers.unschedule)
  await preview.show({ radius: 5 })
  await preview.drop()
  assert.deepEqual(calls, ['show 5', 'paint', 'dropped', 'paint'])
  await preview.show({ radius: 6 })
  preview.end()
  timers.flush()
  await preview.drop()
  assert.deepEqual(calls.slice(4), ['show 6', 'paint', 'dropped', 'paint'])
  // Nothing is left to drop.
  await preview.drop()
  assert.equal(calls.length, 8)
})

test('the canvas follows moving values, one a frame, the latest first', async () => {
  const { calls, api, frame, hold } = fakeEngine()
  const preview = createGlimpse(api)
  await preview.show({ radius: 1 })
  assert.equal(preview.follows, false)
  calls.length = 0
  preview.move({ radius: 2 })
  preview.move({ radius: 3 })
  await frame()
  assert.deepEqual(calls, ['move 3', 'paint'])
  assert.equal(preview.follows, true)
  // Those that come while one is worked out wait, and only the last of them is shown.
  const release = hold()
  preview.move({ radius: 4 })
  await frame()
  preview.move({ radius: 5 })
  preview.move({ radius: 6 })
  release()
  await frame()
  await frame()
  assert.deepEqual(calls, ['move 3', 'paint', 'move 4', 'paint', 'move 6', 'paint'])
  // The rest value is shown whole, though the canvas showed it small.
  await preview.show({ radius: 6 })
  assert.deepEqual(calls.slice(6), ['show 6', 'paint'])
})

test('OK while a value is on its way runs once, and nothing is shown after it', async () => {
  const { calls, api, frame, hold } = fakeEngine()
  const preview = createGlimpse(api)
  await preview.show({ radius: 1 })
  calls.length = 0
  const release = hold()
  preview.move({ radius: 2 })
  await frame()
  preview.move({ radius: 3 })
  const done = preview.commit({ radius: 3 })
  release()
  await frame()
  await done
  await frame()
  assert.deepEqual(calls, ['move 2', 'paint', 'run 3', 'kept', 'paint', 'refresh'])
  preview.move({ radius: 9 })
  await frame()
  assert.equal(calls.length, 6)
})

test('a value the engine shows only whole waits for the rest', async () => {
  const { calls, api, frame } = fakeEngine({ refuses: (_, moving) => moving })
  const preview = createGlimpse(api)
  await preview.show({ radius: 1 })
  calls.length = 0
  preview.move({ radius: 2 })
  await frame()
  assert.equal(preview.follows, false)
  assert.deepEqual(calls, [])
  await preview.show({ radius: 2 })
  assert.deepEqual(calls, ['show 2', 'paint'])
})

test('values the engine refuses reach the dialog, and the next ones are shown', async () => {
  const { calls, api } = fakeEngine({ refuses: (params) => params.radius < 0 })
  const preview = createGlimpse(api)
  await assert.rejects(preview.show({ radius: -1 }), /refused/)
  await preview.show({ radius: 1 })
  assert.deepEqual(calls, ['show 1', 'paint'])
})

test('the filters, adjustments, styles and the new adjustment and fill layers show without a run', () => {
  for (const id of ['filter.blur.gaussianBlur', 'image.adjustments.levels', 'layer.layerStyle.dropShadow', 'layer.newAdjustmentLayer.curves', 'layer.newFillLayer.gradient']) assert.equal(glimpses(id), true, id)
  for (const id of ['filter.lastFilter', 'image.imageSize', 'edit.fill', 'select.colorRange']) assert.equal(glimpses(id), false, id)
})

test('a canvas asks for the area it shows, at whole steps smaller than the image', () => {
  assert.deepEqual(glimpseView({ x: 0, y: 0, zoom: 0.25, width: 1000, height: 750 }, 1), { area: [0, 0, 4000, 3000], reduction: 4 })
  // Two device pixels to one: twice the detail.
  assert.deepEqual(glimpseView({ x: 0, y: 0, zoom: 0.25, width: 1000, height: 750 }, 2), { area: [0, 0, 4000, 3000], reduction: 2 })
  assert.deepEqual(glimpseView({ x: 10.5, y: -3.2, zoom: 2, width: 101, height: 50 }, 1), { area: [10, -4, 61, 22], reduction: 1 })
  assert.equal(glimpseView({ x: 0, y: 0, zoom: 0.4, width: 10, height: 10 }, 1).reduction, 2)
})

test('a value too slow to follow is followed at half the pixels, never at next to none', () => {
  const view = { area: [0, 0, 4000, 3000], reduction: 2 }
  const budget = pixelBudget()
  budget.took(40, view, 2)
  assert.equal(budget.pixels, Infinity)
  budget.took(300, view, 2)
  assert.equal(budget.pixels, 1_500_000)
  budget.took(300, view, 4)
  assert.equal(budget.pixels, 375_000)
  budget.took(300, view, 16)
  assert.equal(budget.pixels, 250_000)
})

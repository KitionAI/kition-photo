import assert from 'node:assert/strict'
import { test } from 'node:test'
import { canvasGradient, dragGradient, gradientGrab, gradientPoint, stopOf, withStop } from './onCanvas.ts'

/** What `gradient.fill.get` answers for a three-stop gradient from (100, 50) to (300, 50). */
const ANSWER = {
  layer: 7,
  style: 'linear',
  from: [100, 50],
  to: [300, 50],
  reverse: false,
  dither: true,
  stops: [[0, { rgb: '#ff0000' }], [0.5, { rgb: '#00ff00' }], [1, { rgb: '#0000ff' }]],
  opacityStops: [],
  midpoints: [],
}
const at = (over = {}) => canvasGradient({ ...ANSWER, ...over })
/** The canvas at 200 %. */
const twice = (x, y) => ({ x: x * 2, y: y * 2 })

test('a gradient fill layer’s gradient is read for the canvas; anything else is none', () => {
  const gradient = at()
  assert.deepEqual(gradient.stops.map((stop) => stop.color), ['#ff0000', '#00ff00', '#0000ff'])
  assert.deepEqual(gradient.midpoints, [0.5, 0.5])
  assert.equal(canvasGradient(null), null)
  assert.equal(canvasGradient({ layer: 3 }), null)
})

test('a press takes an end before the stop on it, a stop, a midpoint, then the line', () => {
  const gradient = at()
  const take = (x, y) => gradientGrab(gradient, twice, twice(x, y))
  assert.deepEqual(take(300, 50), { part: 'to' })
  assert.deepEqual(take(101, 51), { part: 'from' })
  assert.deepEqual(take(200, 52), { part: 'stop', index: 1 })
  assert.deepEqual(take(150, 50), { part: 'midpoint', index: 0 })
  assert.deepEqual(take(120, 52), { part: 'line', at: 0.1 })
  assert.equal(take(200, 60), null)
  // Reversed, the line's places run from its end.
  assert.deepEqual(gradientGrab(at({ reverse: true }), twice, twice(120, 50)), { part: 'line', at: 0.9 })
  assert.deepEqual(gradientPoint(at({ reverse: true }), 0), { x: 300, y: 50 })
})

test('dragging an end or the line lays the gradient out again', () => {
  const gradient = at()
  const end = dragGradient(gradient, { part: 'to' }, { x: 300, y: 50 }, { x: 260, y: 200 }, 1, false)
  assert.deepEqual([end.command, end.params], ['gradient.fill.set', { layer: 7, from: [100, 50], to: [260, 200] }])
  const held = dragGradient(gradient, { part: 'to' }, { x: 300, y: 50 }, { x: 250, y: 60 }, 1, true).params.to
  assert.ok(Math.abs(held[1] - 50) < 1e-6, `Shift keeps 45° steps: ${held}`)
  const line = dragGradient(gradient, { part: 'line', at: 0.2 }, { x: 140, y: 50 }, { x: 150, y: 80 }, 1, false)
  assert.deepEqual(line.params, { layer: 7, from: [110, 80], to: [310, 80] })
})

test('a stop slides along the line, passes another, and is deleted when dragged off it', () => {
  const gradient = at({ stops: [[0, { rgb: '#ff0000' }], [0.25, { rgb: '#00ff00' }], [0.5, { rgb: '#ffffff' }], [1, { rgb: '#0000ff' }]] })
  const moved = dragGradient(gradient, { part: 'stop', index: 1 }, { x: 150, y: 50 }, { x: 240, y: 55 }, 1, false)
  assert.deepEqual(moved.params, { layer: 7, action: 'move', index: 1, location: 0.7 })
  assert.deepEqual(moved.after.stops.map((stop) => stop.color), ['#ff0000', '#ffffff', '#00ff00', '#0000ff'])
  assert.deepEqual(moved.grab, { part: 'stop', index: 2 })
  const off = dragGradient(gradient, { part: 'stop', index: 1 }, { x: 150, y: 50 }, { x: 150, y: 90 }, 1, false)
  assert.deepEqual(off.params, { layer: 7, action: 'delete', index: 1 })
  assert.equal(off.after.stops.length, 3)
  // The same distance in the document is nearer on the screen at 50 %; the last two stops stay.
  assert.equal(dragGradient(gradient, { part: 'stop', index: 1 }, { x: 150, y: 50 }, { x: 150, y: 90 }, 0.5, false).params.action, 'move')
  assert.equal(dragGradient(at({ stops: [ANSWER.stops[0], ANSWER.stops[2]] }), { part: 'stop', index: 0 }, { x: 100, y: 50 }, { x: 100, y: 200 }, 1, false).params.action, 'move')
})

test('a midpoint moves between its two stops, never onto one', () => {
  const drag = (x) => dragGradient(at(), { part: 'midpoint', index: 1 }, { x: 250, y: 50 }, { x, y: 50 }, 1, false).params
  assert.deepEqual(drag(280), { layer: 7, action: 'midpoint', index: 1, location: 0.8 })
  assert.equal(drag(400).location, 0.95)
  assert.equal(drag(0).location, 0.05)
})

test('a click on the line adds a stop of the colour there, and an end colours the stop it holds', () => {
  const more = withStop(at(), 0.25)
  assert.equal(more.stops.length, 4)
  assert.equal(more.stops[1].color, '#808000')
  assert.equal(stopOf(more, { part: 'to' }), 3)
  assert.equal(stopOf(at({ reverse: true }), { part: 'to' }), 0)
  assert.equal(stopOf(more, { part: 'stop', index: 2 }), 2)
  assert.equal(stopOf(more, { part: 'line', at: 0.4 }), null)
})

// What the Move tool takes hold of. Run with `pnpm --dir web test:parity`.
import test from 'node:test'
import assert from 'node:assert/strict'
import { boxAround, layersInFrame, movingLayers, pressTakes } from './moveChoice.ts'

const layer = (id, bounds, more = {}) => ({ id, kind: 'Pixel', depth: 0, bounds: bounds && { x0: bounds[0], y0: bounds[1], x1: bounds[2], y1: bounds[3] }, locked: false, visible: true, selected: false, ...more })
/** Top first: a title; a group of a badge and an icon; a hidden note; the locked Background. */
const layers = [
  layer(5, [10, 10, 60, 30], { selected: true }),
  layer(4, null, { kind: 'Group' }),
  layer(3, [100, 10, 140, 50], { depth: 1 }),
  layer(2, [100, 60, 140, 90], { depth: 1 }),
  layer(6, [10, 60, 60, 90], { visible: false }),
  layer(1, [0, 0, 200, 100], { locked: true }),
]

test('a press keeps the selected layers, selects another, or draws a frame over what may not move', () => {
  assert.equal(pressTakes(layers, 5), 'keep')
  assert.equal(pressTakes(layers, 3), 'select')
  assert.equal(pressTakes(layers, 1), 'frame')
  assert.equal(pressTakes(layers, null), 'frame')
})

test('a frame selects the shown layers it touches, never a locked one', () => {
  assert.deepEqual(layersInFrame(layers, { x0: 0, y0: 0, x1: 200, y1: 100 }), [5, 3, 2])
  assert.deepEqual(layersInFrame(layers, { x0: 130, y0: 40, x1: 180, y1: 70 }), [3, 2])
  assert.deepEqual(layersInFrame(layers, { x0: 60, y0: 0, x1: 100, y1: 100 }), [], 'an edge that only meets is not touched')
  assert.deepEqual(layersInFrame(layers, { x0: 0, y0: 0, x1: 200, y1: 100 }, 'group'), [5, 4])
  const locked = layers.map((item) => (item.id === 4 ? { ...item, locked: true } : item))
  assert.deepEqual(layersInFrame(locked, { x0: 0, y0: 0, x1: 200, y1: 100 }), [5], 'a locked group keeps its layers')
})

test('a selected group moves with what is in it, in one box', () => {
  const chosen = layers.map((item) => ({ ...item, selected: item.id === 4 }))
  assert.deepEqual(movingLayers(chosen).map((item) => item.id), [4, 3, 2])
  assert.deepEqual(boxAround(movingLayers(chosen).map((item) => item.bounds)), { x0: 100, y0: 10, x1: 140, y1: 90 })
  assert.deepEqual(movingLayers(layers).map((item) => item.id), [5])
  assert.equal(boxAround([null]), null)
})

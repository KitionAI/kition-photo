import assert from 'node:assert/strict'
import { test } from 'node:test'
import { resizedBrush } from './brushTip.ts'
import { linePoints, polygonPoints, shapeBox } from './shapePreview.ts'

test('a shape’s box is squared by Shift and drawn from its middle by Alt', () => {
  const box = (square, centred) => shapeBox({ x: 100, y: 100 }, { x: 60, y: 130 }, square, centred)
  assert.deepEqual(box(false, false), [60, 100, 40, 30])
  assert.deepEqual(box(true, false), [60, 100, 40, 40])
  assert.deepEqual(box(false, true), [60, 70, 80, 60])
  assert.deepEqual(box(true, true), [60, 60, 80, 80])
})

test('a polygon starts at the top and fills its box; a line is a bar of its weight', () => {
  const triangle = polygonPoints([0, 0, 100, 50], 3).map((p) => [Math.round(p.x), Math.round(p.y * 10) / 10])
  assert.deepEqual(triangle, [[50, 0], [93, 37.5], [7, 37.5]])
  assert.equal(polygonPoints([0, 0, 10, 10], 1).length, 3)
  assert.deepEqual(linePoints({ x: 0, y: 0 }, { x: 10, y: 0 }, 4), [{ x: 0, y: 2 }, { x: 10, y: 2 }, { x: 10, y: -2 }, { x: 0, y: -2 }])
})

test('the brush’s edge follows the pointer, and down makes it harder', () => {
  assert.deepEqual(resizedBrush({ size: 40, hardness: 20 }, 15, 0), { size: 70, hardness: 20 })
  assert.deepEqual(resizedBrush({ size: 40, hardness: 20 }, -100, 100), { size: 1, hardness: 70 })
  assert.deepEqual(resizedBrush({ size: 40, hardness: null }, 0, 100), { size: 40, hardness: null })
  assert.equal(resizedBrush({ size: 4000, hardness: 0 }, 900, -50).size, 5000)
  assert.equal(resizedBrush({ size: 40, hardness: 20 }, 0, -500).hardness, 0)
})

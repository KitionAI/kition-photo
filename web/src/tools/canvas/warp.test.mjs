// Warp's grid: the mesh's surface, its points and how a drag moves them, the Grid menu's name, the
// split an Alt-click makes, and what the engine is given. Run with `pnpm --dir web test:parity`.
import assert from 'node:assert/strict'
import test from 'node:test'
import { rectQuad } from './geometry.ts'
import { boxMesh, carriedMesh, dragMesh, engineWarp, fitMesh, gridName, isUnbent, meshHandleAt, meshHandles, meshParam, meshPoint, quickSplit, warpParams } from './warp.ts'

const rect = [0, 0, 300, 150]
const box = rectQuad(...rect)
const near = (a, b, tolerance = 1e-6) => Math.abs(a - b) <= tolerance
const thirds = [0, 1 / 3, 2 / 3, 1]
const custom = (mesh) => ({ style: 'custom', bend: 50, horizontal: 0, vertical: 0, upright: false, mesh, split: null })

test('an unbent mesh is the box, and its inverse finds the place back', () => {
  for (const mesh of [boxMesh(box), boxMesh(box, thirds, [0, 0.4, 1])]) {
    const p = meshPoint(mesh, 0.25, 0.7)
    assert.ok(near(p.x, 75) && near(p.y, 105), JSON.stringify(p))
    const at = meshParam(mesh, { x: 75, y: 105 })
    assert.ok(near(at.s, 0.25) && near(at.t, 0.7), JSON.stringify(at))
    assert.equal(isUnbent(custom(mesh), rect, box), true)
  }
})

test('the points shown are the corners of the patches and the handles on their sides', () => {
  const one = meshHandles(boxMesh(box))
  assert.deepEqual([one.length, one.filter((handle) => handle.corner).length], [12, 4])
  const handle = one.find((item) => near(item.at.x, 100) && item.at.y === 0)
  assert.deepEqual(handle.of, { x: 0, y: 0 })
  const nine = meshHandles(boxMesh(box, thirds, thirds))
  assert.equal(nine.filter((item) => item.corner).length, 16)
  const half = (x, y) => ({ x: x / 2, y: y / 2 })
  assert.equal(meshHandleAt(boxMesh(box), half, { x: 149, y: 2 }, 7), 3)
  // The points inside a patch are not there to grab.
  assert.equal(meshHandleAt(boxMesh(box), half, { x: 50, y: 25 }, 7), null)
})

test('a corner takes its handles along; a handle goes alone', () => {
  const mesh = boxMesh(box)
  const moved = (to) => to.points.flatMap((p, index) => (p[0] !== mesh.points[index][0] || p[1] !== mesh.points[index][1] ? [index] : []))
  const corner = dragMesh(mesh, 0, -10, -20)
  assert.deepEqual(moved(corner), [0, 1, 4])
  assert.deepEqual(corner.points[0], [-10, -20])
  assert.deepEqual(moved(dragMesh(mesh, 1, 0, 30)), [1])
  assert.equal(isUnbent(custom(corner), rect, box), false)
})

test("the Grid menu's name, and the split an Alt-click makes", () => {
  const even = (n) => Array.from({ length: n + 1 }, (_, index) => index / n)
  assert.deepEqual([1, 2, 3, 4, 5].map((n) => gridName(boxMesh(box, even(n), even(n)))), ['default', 'custom', '3', '4', '5'])
  assert.equal(gridName(boxMesh(box, thirds, [0, 1])), 'custom')
  const mesh = boxMesh(box)
  // In the open both ways; on an upright line only a level one, and the other way round.
  assert.equal(quickSplit(mesh, rect, { x: 150, y: 75 }), 'crosswise')
  assert.equal(quickSplit(mesh, rect, { x: 100, y: 75 }), 'horizontally')
  assert.equal(quickSplit(mesh, rect, { x: 150, y: 50 }), 'vertically')
})

test('the engine gets a preset by its numbers, and by its grid once the box was moved first', () => {
  const warp = { ...custom(boxMesh(box)), style: 'arc', bend: 50, horizontal: -20, upright: true }
  assert.deepEqual(warpParams(warp, rect, box), { frame: { x: 0, y: 0, width: 300, height: 150 }, style: 'arc', bend: 0.5, horizontalDistortion: -0.2, verticalDistortion: 0, orientation: 'vertical' })
  const there = rectQuad(100, 100, 250, 175)
  const carried = carriedMesh(warp.mesh, rect, there)
  assert.deepEqual(meshPoint(carried, 1, 1), { x: 250, y: 175 })
  const sent = warpParams({ ...warp, mesh: carried }, rect, there)
  assert.deepEqual([sent.style, sent.mesh, sent.bend], ['custom', carried, undefined])
  assert.deepEqual(engineWarp(custom(carried), rect).frame, { x: 0, y: 0, width: 300, height: 150 })
  assert.equal(isUnbent({ ...warp, bend: 0, horizontal: 0 }, rect, box), true)
  assert.equal(isUnbent({ ...warp, bend: 0, horizontal: 0 }, rect, there), false)
})

test('a mesh follows a curved surface at its patches’ thirds', () => {
  const bow = (s, t) => ({ x: 300 * s, y: 150 * t - 60 * s * (1 - s) })
  const mesh = fitMesh(bow)
  for (const s of [0, 1 / 3, 0.5, 2 / 3, 1]) assert.ok(near(meshPoint(mesh, s, 0.5).y, bow(s, 0.5).y, 1e-9))
})

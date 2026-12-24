// The viewport's correction: points left of and above the image, and of the canvas, map like any
// others. Run with `pnpm --dir web test:parity`.
import test from 'node:test'
import assert from 'node:assert/strict'
import { plainViewport } from './viewport.ts'

/** The shared viewport's way without frozen panes: a negative coordinate leaves the view's origin out. */
const shared = () => ({
  view: { x: -100, y: -60, zoom: 0.5 },
  canvas: { getBoundingClientRect: () => ({ left: 40, top: 20 }) },
  place: (view) => view,
  toScreen(x, y) {
    return { x: (x < 0 ? x : x - this.view.x) * this.view.zoom, y: (y < 0 ? y : y - this.view.y) * this.view.zoom }
  },
  toImage(clientX, clientY) {
    const [sx, sy] = [(clientX - 40) / this.view.zoom, (clientY - 20) / this.view.zoom]
    return { x: sx < 0 ? sx : this.view.x + sx, y: sy < 0 ? sy : this.view.y + sy }
  },
})

test('points past the image and past the canvas map like those inside, and as before inside', () => {
  const before = shared()
  const viewport = plainViewport(shared())
  assert.deepEqual(viewport.toScreen(30, 40), before.toScreen(30, 40))
  assert.deepEqual(viewport.toImage(140, 90), before.toImage(140, 90))
  // A box from (-20, -10), 200 wide at half size, is 100 pixels wide on the canvas.
  assert.deepEqual(viewport.toScreen(-20, -10), { x: 40, y: 25 })
  assert.equal(viewport.toScreen(180, 0).x - viewport.toScreen(-20, 0).x, 100)
  // Ten pixels left of the canvas is twenty image pixels further left than its edge.
  assert.deepEqual(viewport.toImage(30, 20), { x: -120, y: -60 })
  viewport.view.x = 50
  assert.deepEqual(viewport.toScreen(-20, -10), { x: -35, y: 25 }, 'the view may move on')
  assert.equal(plainViewport(viewport), viewport)
})

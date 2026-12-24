// A held gesture's preview outlives the canvas clearing the overlay. Run with `pnpm --dir web test:parity`.
import test from 'node:test'
import assert from 'node:assert/strict'
import { holdPreview } from './heldPreview.ts'

const board = () => {
  const frames = []
  const shown = { now: null }
  const overlay = { draw: (draw) => (shown.now = draw), add: () => undefined, clear: () => (shown.now = null) }
  return { overlay, shown, nextFrame: (run) => frames.push(run), runFrame: () => frames.splice(0).forEach((run) => run()), frames }
}
const first = () => undefined
const second = () => undefined

test('a preview the canvas cleared mid-drag comes back in the next frame, the latest one', () => {
  const { overlay, shown, nextFrame, runFrame, frames } = board()
  const held = holdPreview(overlay, nextFrame)
  held.overlay.draw(first)
  held.overlay.draw(second)
  overlay.clear()
  held.again()
  held.again()
  assert.equal(frames.length, 1, 'once a frame')
  runFrame()
  assert.equal(shown.now, second)
})

test('what the gesture cleared itself stays clear, and nothing returns after the release', () => {
  const { overlay, shown, nextFrame, runFrame } = board()
  const held = holdPreview(overlay, nextFrame)
  held.overlay.draw(first)
  held.overlay.clear()
  held.again()
  runFrame()
  assert.equal(shown.now, null)
  held.overlay.draw(second)
  held.again()
  held.letGo()
  overlay.clear()
  runFrame()
  assert.equal(shown.now, null, 'a frame asked for before the release')
  held.overlay.draw(first)
  assert.equal(shown.now, first, 'a drawing after the release still shows')
  overlay.clear()
  held.again()
  runFrame()
  assert.equal(shown.now, null, 'and is the canvas\'s to clear')
})

// The measuring tools' marks: what a press grabs, what a drag leaves, what the readouts say.
import test from 'node:test'
import assert from 'node:assert/strict'
import { countAt, countsOf, dragRuler, rulerOf, rulerPart, rulerReading, sliceAt } from './marks.ts'

const line = { start: [10, 10], end: [110, 10] }

test('a press grabs an end, the line between, or nothing', () => {
  assert.equal(rulerPart(line, [12, 9], 5), 'start')
  assert.equal(rulerPart(line, [108, 12], 5), 'end')
  assert.equal(rulerPart(line, [60, 13], 5), 'line')
  assert.equal(rulerPart(line, [60, 30], 5), null)
  assert.equal(rulerPart(line, [130, 10], 5), null, 'past the end')
  assert.equal(rulerPart({ ...line, protractor: [10, 90] }, [11, 88], 5), 'protractor')
  assert.equal(rulerPart({ start: [5, 5], end: [5, 5] }, [50, 50], 5), null)
})

test('an end drags alone, the line moves whole', () => {
  assert.deepEqual(dragRuler(line, 'end', [50, 60], 0, 0), { start: [10, 10], end: [50, 60] })
  assert.deepEqual(dragRuler({ ...line, protractor: [10, 90] }, 'line', [0, 0], 5, -5), { start: [15, 5], end: [115, 5], protractor: [15, 85] })
})

test('the readout: length and angle, or the angle between two arms', () => {
  assert.deepEqual(rulerReading(line), { length: 100, angle: 0 })
  assert.equal(Math.round(rulerReading({ start: [0, 0], end: [50, 50] }).angle), 45)
  assert.equal(Math.round(rulerReading({ ...line, protractor: [10, 90] }).angle), 90)
  assert.equal(Math.round(rulerReading({ start: [0, 0], end: [-10, 1], protractor: [-10, -1] }).angle), 11, 'the short way round')
})

test('answers become marks; anything else becomes none', () => {
  assert.equal(rulerOf({}), null)
  assert.equal(rulerOf({ ruler: { start: [1, 'x'], end: [2, 2] } }), null)
  assert.deepEqual(rulerOf({ ruler: { start: [1, 2], end: [3, 4] } }), { start: [1, 2], end: [3, 4] })
  assert.deepEqual(countsOf({ groups: [{ name: 'Birds', color: { rgb: '#00FF00' }, markerSize: 3, labelSize: 14, points: [[1, 2], 'x'] }] }), [
    { name: 'Birds', color: '#00ff00', markerSize: 3, labelSize: 14, hidden: false, points: [[1, 2]] },
  ])
  assert.deepEqual(countsOf(null), [])
})

test('the nearest shown mark; a drawn slice before the automatic one over it', () => {
  const group = (points, hidden = false) => ({ name: '', color: '#ff0000', markerSize: 2, labelSize: 12, hidden, points })
  assert.deepEqual(countAt([group([[0, 0], [10, 0]]), group([[8, 0]])], [9.5, 0], 5), { group: 0, index: 1 })
  assert.equal(countAt([group([[0, 0]], true)], [0, 0], 5), null)
  const frame = { x: 0, y: 0, width: 100, height: 100 }
  const slices = [{ number: 1, origin: 'auto', frame }, { number: 2, origin: 'user', frame: { x: 20, y: 20, width: 30, height: 30 } }]
  assert.equal(sliceAt(slices, [25, 25]).number, 2)
  assert.equal(sliceAt(slices, [5, 5]).number, 1)
  assert.equal(sliceAt(slices, [500, 5]), null)
})

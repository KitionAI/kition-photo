import { test } from 'node:test'
import assert from 'node:assert/strict'
import { colorRangeInitial, colorRangeParams, dropperOf, mattePixel, withSample } from './colorRange.ts'

const state = (patch) => ({ ...colorRangeInitial(), ...patch })

test('sampled colours ask with the points in the order they were picked', () => {
  assert.deepEqual(colorRangeParams(state({})), { select: 'sampledColors', invert: false, fuzziness: 40 })
  const picked = withSample(withSample(withSample(state({ fuzziness: 60 }), [1, 2], 'sample'), [3, 4], 'subtract'), [5, 6], 'add')
  assert.deepEqual(colorRangeParams(picked), { select: 'sampledColors', invert: false, fuzziness: 60, points: [[1, 2], [5, 6]], subtractPoints: [[3, 4]], order: ['add', 'subtract', 'add'] })
  assert.deepEqual(withSample(picked, [7, 8], 'sample').samples, [{ at: [7, 8], subtract: false }], 'the plain eyedropper starts again')
})

test('localized clusters wait for a sample to be around', () => {
  assert.equal('localized' in colorRangeParams(state({ localized: true, range: 30 })), false)
  const { localized, range } = colorRangeParams(withSample(state({ localized: true, range: 30 }), [1, 2], 'sample'))
  assert.deepEqual([localized, range], [true, 30])
})

test('a tonal range is one level or two in order, its fuzziness a ratio', () => {
  assert.deepEqual(colorRangeParams(state({ select: 'shadows', shadowsLevel: 80 })), { select: 'shadows', invert: false, fuzziness: 0.2, tonalRange: 80 })
  assert.deepEqual(colorRangeParams(state({ select: 'highlights', toneFuzziness: 0 })), { select: 'highlights', invert: false, fuzziness: 0, tonalRange: 190 })
  assert.deepEqual(colorRangeParams(state({ select: 'midtones', midtones: [160, 90] })).tonalRange, [90, 160])
})

test('a hue family and the gamut take nothing but Invert', () => {
  for (const select of ['reds', 'outOfGamut']) assert.deepEqual(colorRangeParams(state({ select, invert: true, localized: true })), { select, invert: true })
})

test('Shift adds and Alt subtracts whichever eyedropper is chosen', () => {
  assert.deepEqual([dropperOf('sample', { shiftKey: false, altKey: false }), dropperOf('subtract', { shiftKey: true, altKey: false }), dropperOf('add', { shiftKey: false, altKey: true })], ['sample', 'add', 'subtract'])
})

test('a matte covers what is not selected', () => {
  assert.deepEqual([mattePixel('grayscale', 100), mattePixel('blackMatte', 255), mattePixel('whiteMatte', 0), mattePixel('quickMask', 0), mattePixel('none', 0)], [[100, 100, 100, 255], [0, 0, 0, 0], [255, 255, 255, 255], [255, 0, 0, 128], [0, 0, 0, 0]])
})

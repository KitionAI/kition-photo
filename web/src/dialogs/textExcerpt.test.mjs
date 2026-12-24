// The Find and Spelling dialogs' excerpt of a layer's text. Run with node --test.
import test from 'node:test'
import assert from 'node:assert/strict'
import { excerpt, inCharacters } from './textExcerpt.ts'

test('a place is shown with the words around it, on one line', () => {
  assert.deepEqual(excerpt('Teh quick\nbrwon fox', 10, 15), { before: 'Teh quick ', hit: 'brwon', after: ' fox' })
  const long = `${'a'.repeat(40)}brwon${'b'.repeat(40)}`
  assert.deepEqual(excerpt(long, 40, 45), { before: `…${'a'.repeat(24)}`, hit: 'brwon', after: `${'b'.repeat(24)}…` })
})

test("the engine's byte places in Chinese text and emoji are the same characters", () => {
  const text = '春天🌸 spring'
  const [start, end] = inCharacters(text, 11, 17)
  assert.deepEqual([start, end], [4, 10])
  assert.deepEqual(excerpt(text, start, end), { before: '春天🌸 ', hit: 'spring', after: '' })
})

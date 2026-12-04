// File's row for the image's other format (H6): a PSD saves as .kphoto, a .kphoto exports a PSD.
import test from 'node:test'
import assert from 'node:assert/strict'
import { copyFormat, copyPath } from './copyFormat.ts'

test('a PSD saves as Kition image, a .kphoto exports a PSD, other files neither', () => {
  assert.equal(copyFormat('art/Poster.psd'), 'kphoto')
  assert.equal(copyFormat('Big.PSB'), 'kphoto')
  assert.equal(copyFormat('art/Poster.kphoto'), 'psd')
  assert.equal(copyFormat('photo.png'), null)
})

test('the copy is written beside the image under its name', () => {
  assert.equal(copyPath('art/Poster.psd', 'kphoto'), 'art/Poster.kphoto')
  assert.equal(copyPath('a.b/Poster', 'psd'), 'a.b/Poster.psd')
})

// What the export dialog sends, the engine's errors in the person's words, the
// long-command indicator, and the files the editor places. Run with `pnpm --dir web test:parity`.
import test from 'node:test'
import assert from 'node:assert/strict'
import { previewParams, shownFields } from './exportParams.ts'
import { ERROR_KINDS, explainError } from './errors.ts'
import { Busy } from './busy.ts'
import { dragHasFiles, dropCenters, fingerprint, fromBase64, isPlaceable, nameFor, toBase64 } from './files.ts'
import { CATALOGS } from '../strings.ts'

test('Export sends the format alone at first, and asks the engine for nothing else', () => {
  assert.deepEqual(previewParams({ format: 'png' }, 'image', 7), { format: 'png' })
})

test('scale sizing uses the scale and omits pixel dimensions', () => {
  assert.deepEqual(previewParams({ format: 'png', scale: 0.5 }, 'image', null), { format: 'png', scale: 0.5 })
  assert.deepEqual(previewParams({ format: 'png', scale: 2, width: 300 }, 'image', null), { format: 'png', scale: 2 })
  const made = [{ name: 'scale', kind: 'scale', label: 'Scale' }, { name: 'width', kind: 'number', label: 'Width' }, { name: 'height', kind: 'number', label: 'Height' }, { name: 'quality', kind: 'slider', label: 'Quality' }, { name: 'background', kind: 'color', label: 'Background' }]
  assert.deepEqual(shownFields({ format: 'png' }, made).map((field) => field.name), ['scale', 'quality', 'background'])
})

test('JPEG takes a quality and a background colour; WebP a quality unless lossless; the selected layer is its ids', () => {
  assert.deepEqual(previewParams({ format: 'jpg', quality: 62, background: '#102030' }, 'image', null), { format: 'jpg', quality: 62, background: { rgb: '#102030' } })
  assert.deepEqual(previewParams({ format: 'jpg', background: 'transparent' }, 'image', null), { format: 'jpg' })
  assert.deepEqual(previewParams({ format: 'webp', lossless: true, quality: 50 }, 'image', null), { format: 'webp', lossless: true })
  assert.deepEqual(previewParams({ format: 'webp', quality: 50 }, 'image', null), { format: 'webp', quality: 50 })
  assert.deepEqual(previewParams({ format: 'png', quality: 50, lossless: true }, 'image', null), { format: 'png' })
  assert.deepEqual(previewParams({ format: 'png' }, 'layer', 7), { format: 'png', ids: ['7'] })
  const made = [{ name: 'quality', kind: 'slider', label: 'Quality' }, { name: 'background', kind: 'color', label: 'Background' }]
  assert.deepEqual(shownFields({ format: 'webp', lossless: true }, made).map((field) => field.name), ['background'])
  assert.equal(shownFields({ format: 'jpg' }, made)[1].transparent, false, "JPEG's background has no Transparent")
  assert.equal(shownFields({ format: 'jpg' }, made)[1].default, '#ffffff', "JPEG's background starts white")
  assert.equal(shownFields({ format: 'png' }, made)[1].default, 'transparent', 'PNG keeps its transparent pixels')
})

test("the export dialog asks only for what it sends", () => {
  const made = [{ kind: 'number', name: 'scale', label: 'Scale' }, { kind: 'text', name: 'coalesce', label: 'Coalesce' }, { kind: 'color', name: 'background', label: 'Background' }]
  assert.deepEqual(shownFields({ format: 'png' }, made).map((field) => field.name), ['scale', 'background'])
  assert.deepEqual(previewParams({ format: 'png', coalesce: 'x' }, 'image', null), { format: 'png' })
})

test("the engine's errors become the editor's sentences, without command ids, the engine's text kept as the detail", () => {
  const cases = [
    ['command `edit.paste` is not available right now: the clipboard is empty', 'error.clipboardEmpty'],
    ['no document open', 'error.noDocument'],
    ['Could not complete your request because the layer "Sky" is locked.', 'error.locked'],
    ['invalid parameters for `file.placeEmbedded`: `data` is not valid base64', 'error.unreadableImage'],
    ['decode: not a supported image format', 'error.unreadableImage'],
    ['6000 x 6000 px is 36 megapixels; resampling at this bit depth is limited to 25 megapixels', 'error.tooLarge'],
    ['no active layer', 'error.noLayer'],
    ['the selection is empty', 'error.noSelection'],
    // Layer via Copy / Cut on empty pixels, Image › Crop without a selection.
    ['step 0 (`layer.new.layerViaCopy`) failed: Could not complete the command: the selected area is empty', 'error.emptyArea'],
    ['nothing to crop: pass x/y/width/height or make a selection', 'error.noSelection'],
    ['the active layer has no pixels', 'error.notPixels'],
    ['not available on the web (no file system)', 'error.noFileSystem'],
    ['cancelled', 'error.cancelled'],
    ['invalid parameters for `filter.blur.gaussianBlur`: `radius` must be a number', 'error.badValue'],
  ]
  for (const [text, key] of cases) {
    const explained = explainError(new Error(text))
    assert.deepEqual(explained, { key, detail: text, known: true }, text)
  }
  const unknown = explainError(new Error('step 2 (`layer.zap`) failed: the zapper overheated'))
  assert.deepEqual(unknown, { key: 'error.generic', detail: 'step 2 (`layer.zap`) failed: the zapper overheated', known: false })
  assert.deepEqual(explainError(''), { key: 'error.generic', detail: null, known: false })
  for (const locale of ['en-US', 'zh-CN']) {
    for (const kind of ERROR_KINDS) assert.ok(CATALOGS[locale][`error.${kind}`], `${locale} error.${kind}`)
    for (const kind of ERROR_KINDS) assert.doesNotMatch(CATALOGS[locale][`error.${kind}`], /`|[a-z]+\.[a-z]+[A-Z]/, `${locale} error.${kind} names no command`)
  }
})

test('a long command shows the indicator after half a second; a quick one never does; Cancel drops its result', () => {
  let time = 0
  const timers = new Map()
  let serial = 0
  const clock = {
    now: () => time,
    schedule: (task, ms) => {
      serial += 1
      timers.set(serial, { at: time + ms, task })
      return serial
    },
    unschedule: (handle) => timers.delete(handle),
  }
  const advance = (ms) => {
    time += ms
    for (const [handle, timer] of [...timers]) {
      if (timer.at <= time) {
        timers.delete(handle)
        timer.task()
      }
    }
  }
  const busy = new Busy(clock, 500)
  let changes = 0
  busy.subscribe(() => (changes += 1))
  const quick = busy.begin('Gaussian Blur')
  advance(200)
  assert.equal(busy.end(quick), false)
  assert.equal(busy.current, null)
  assert.equal(changes, 0, 'a quick command never flashes the indicator')
  const slow = busy.begin('Surface Blur')
  advance(499)
  assert.equal(busy.current, null)
  advance(1)
  assert.equal(busy.current?.label, 'Surface Blur')
  const second = busy.begin('Export', false)
  advance(600)
  assert.equal(busy.current, slow, 'the oldest job shows')
  assert.equal(busy.cancel(), slow)
  assert.equal(busy.current, second, 'the next one shows once the first is cancelled')
  assert.equal(busy.cancel(), null, 'an export being written cannot be cancelled')
  assert.equal(busy.end(slow), true, 'the cancelled job is dropped when it ends')
  assert.equal(busy.end(second), false)
  assert.equal(busy.current, null)
})

test('the editor places image files and knows a drag of files', () => {
  assert.equal(isPlaceable({ name: 'photo.JPG' }), true)
  assert.equal(isPlaceable({ name: 'scan', type: 'image/tiff' }), true)
  assert.equal(isPlaceable({ name: 'notes.txt', type: 'text/plain' }), false)
  assert.equal(dragHasFiles(['text/plain', 'Files']), true)
  assert.equal(dragHasFiles(['text/uri-list']), false)
  assert.equal(nameFor({ name: 'image.png', type: 'image/png' }, 'Pasted Image'), 'Pasted Image.png')
  assert.equal(nameFor({ name: '', type: 'image/jpeg' }, 'Pasted Image'), 'Pasted Image.jpg')
  assert.equal(nameFor({ name: 'Logo.svg', type: 'image/svg+xml' }, 'Pasted Image'), 'Logo.svg')
  assert.deepEqual(dropCenters({ x: 10.4, y: 20.6 }, 3), [[10, 21], [34, 45], [58, 69]])
  const bytes = new Uint8Array(100_000).map((_, index) => (index * 31) % 256)
  assert.deepEqual(fromBase64(toBase64(bytes)), bytes)
  assert.equal(fingerprint(bytes), fingerprint(bytes.slice()))
  assert.notEqual(fingerprint(bytes), fingerprint(bytes.subarray(1)))
})

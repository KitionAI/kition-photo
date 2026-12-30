// What the export dialog sends, the engine's errors in the person's words, the
// long-command indicator, and the files the editor places. Run with `pnpm --dir web test:parity`.
import test from 'node:test'
import assert from 'node:assert/strict'
import { previewParams, shownFields } from './exportParams.ts'
import { ERROR_KINDS, explainError } from './errors.ts'
import { Busy } from './busy.ts'
import { dragHasFiles, dropCenters, fingerprint, fromBase64, isPlaceable, nameFor, openLink, samePicture, saveAsFile, toBase64 } from './files.ts'
import { OwnCopy } from './ownCopy.ts'
import { saveAs, writeBeside } from './copies.ts'
import { NOT_KEPT_KINDS, NotKeptNotice, UNREAD_KINDS, notKeptNotice, unreadNotice } from './lossNotice.ts'
import { NOT_KEPT } from '../assets.ts'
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
  const refusals = [
    ['scan.psd is not saved over, because the open image does not hold all that is in the file: the mask of layer "Sky, locked" is damaged. Save it as a Kition Image (.kphoto), or as a PSD under another name.', 'error.notSavedOver'],
    ["some of the image's pixels have not loaded yet: try again when they have", 'error.pixelsLoading'],
    [NOT_KEPT, 'error.pixelsNotKept'],
    ['a Kition Image cannot keep the picture of "Logo": its source file is not here or cannot be read, and the layer would open empty. Put the file back, or rasterize the layer, then save again.', 'error.objectPicture'],
    ['24000 x 24000 px is 576 megapixels, and an image of this color mode and bit depth is limited to 536 megapixels here: a larger one could not be saved. Choose a smaller size', 'error.tooLarge'],
  ]
  for (const [text, key] of refusals) assert.equal(explainError(new Error(text)).key, key, text)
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

test('a file picked in File › Open is asked for from the workspace root, wherever the document is', () => {
  assert.deepEqual(openLink('art/Other.psd'), { path: '/art/Other.psd' })
  assert.deepEqual(openLink('/art/Other.psd'), { path: '/art/Other.psd' })
})

test('Save As writes what its name says: a PSB and a Kition Image stay one, every other image is a PSD', () => {
  assert.deepEqual(saveAsFile('art/Poster.psd'), { name: 'Poster.psd', format: 'psd' })
  assert.deepEqual(saveAsFile('art/Wall.PSB'), { name: 'Wall.psb', format: 'psb' })
  assert.deepEqual(saveAsFile('art/Poster.kphoto'), { name: 'Poster.kphoto', format: 'kphoto' })
  assert.deepEqual(saveAsFile('v1.2/Poster'), { name: 'Poster.psd', format: 'psd' })
})

/** An engine and a host for copies: what a PSD of the image leaves out, and what was asked, in order. */
const desk = (notInPsd = []) => {
  const asked = []
  const note = (what, answer) => (asked.push(what), Promise.resolve(answer))
  return {
    asked,
    bytesAs: (name) => note(`write ${name}`, new TextEncoder().encode(name)),
    lossesIn: (name) => Promise.resolve(/\.ps[db]$/i.test(name) ? notInPsd : []),
    keep: () => note('keep its pixels'),
    tell: (losses) => void asked.push(`tell ${losses.map((loss) => loss.kind)}`),
    copyName: (stem) => `${stem} copy`,
    beside: (path) => note(`beside ${path}`, path),
    saveAs: ({ name, format }) => note(`Save As ${name} ${format}`, `out/${name}`),
  }
}

test('a copy tells what its own format leaves out, before it is written: the open image is a Kition Image, which holds it all', async () => {
  const movie = [{ kind: 'movie', name: 'Clip', text: '' }, { kind: 'timeline', text: '' }]
  const psd = desk(movie)
  assert.equal(await writeBeside(psd, 'art/Poster.psd'), 'art/Poster.psd')
  assert.deepEqual(psd.asked, ['write Poster.psd', 'tell movie,timeline', 'beside art/Poster.psd'])
  const native = desk(movie)
  assert.deepEqual(await saveAs(native, 'art/Poster.kphoto', false), { path: 'out/Poster.kphoto', beside: false })
  assert.deepEqual(native.asked, ['write Poster.kphoto', 'keep its pixels', 'Save As Poster.kphoto kphoto'], 'it stays a Kition Image, and nothing is left out')
  const png = desk(movie)
  await saveAs(png, 'art/Poster.png', false)
  assert.deepEqual(png.asked, ['write Poster.psd', 'tell movie,timeline', 'Save As Poster.psd psd'])
  const { title, message } = notKeptNotice(strings('en-US'), movie)
  assert.equal(title, 'This PSD does not keep everything')
  assert.match(message, /movie in layer “Clip”.*no place for the timeline/)
  assert.equal(notKeptNotice(strings('en-US'), []), null)
})

test('Save As of a file that was not read whole never offers that file: its copy goes beside it under another name', async () => {
  const scan = desk()
  assert.deepEqual(await saveAs(scan, 'in/scan.PSD', true), { path: 'in/scan copy.psd', beside: true })
  assert.deepEqual(scan.asked, ['write scan copy.psd', 'beside in/scan copy.psd'], 'the host is not asked for a place it could be itself')
  const top = desk()
  assert.equal((await saveAs(top, 'Wall.psb', true)).path, 'Wall copy.psb')
  const none = { ...desk(), saveAs: () => Promise.resolve(null) }
  assert.equal(await saveAs(none, 'in/whole.psd', false), null, 'the person chose no place')
})

/** The editor's strings, as `createKitStrings` fills them in. */
const strings = (locale) => (key, values = {}) => (CATALOGS[locale][key] ?? key).replace(/\{(\w+)\}/g, (_, name) => String(values[name] ?? ''))

test('a file that was not read whole is told with what was not, in the person\'s language', () => {
  const lost = [{ kind: 'colorMode', name: 'Bitmap', text: 'it is 1-bit Bitmap' }, { kind: 'layerMask', name: 'Sky', text: 'the mask of layer "Sky" is damaged' }]
  assert.equal(unreadNotice(strings('en-US'), undefined), null)
  assert.equal(unreadNotice(strings('en-US'), []), null)
  const { title, message } = unreadNotice(strings('en-US'), lost)
  assert.equal(title, 'Not all of this file could be read')
  assert.match(message, /Bitmap image.*mask of layer “Sky” is damaged\..*Kition Image, or as another PSD/)
  assert.match(unreadNotice(strings('zh-CN'), lost).message, /Bitmap 模式.*“Sky”的蒙版已损坏/)
  assert.match(unreadNotice(strings('en-US'), Array.from({ length: 7 }, (_, i) => ({ kind: 'layerMask', name: `L${i}`, text: '' }))).message, /“L4” is damaged\. And 2 more\./)
  for (const locale of ['en-US', 'zh-CN']) {
    for (const kind of UNREAD_KINDS) assert.ok(CATALOGS[locale][`unread.${kind}`], `${locale} unread.${kind}`)
    for (const kind of NOT_KEPT_KINDS) assert.ok(CATALOGS[locale][`notKept.${kind}`], `${locale} notKept.${kind}`)
  }
})

test('what a PSD does not keep is told when it comes, once', () => {
  const t = strings('en-US')
  const notice = new NotKeptNotice()
  const movie = { kind: 'movie', name: 'Clip', text: 'the movie' }
  assert.equal(notice.next(t, undefined), null)
  assert.match(notice.next(t, [movie]).message, /movie in layer “Clip”/)
  assert.equal(notice.next(t, [movie]), null, 'not at every change')
  assert.match(notice.next(t, [movie, { kind: 'timeline', text: 'the timeline' }]).message, /“Clip”.*timeline/)
  assert.equal(notice.next(t, [movie]), null)
})

test('the notice of a PSD names every kind it does not keep, however many layers one of them is on', () => {
  const timeline = { kind: 'timeline', text: 'the timeline' }
  const layers = (kind, count) => Array.from({ length: count }, (_, i) => ({ kind, name: `L${i}`, text: '' }))
  for (const locale of ['en-US', 'zh-CN']) {
    const t = strings(locale)
    for (const kind of NOT_KEPT_KINDS.filter((kind) => kind !== 'timeline')) {
      const { message } = notKeptNotice(t, [...layers(kind, 7), timeline])
      const said = t(`notKept.${kind}`, { name: ['L0', 'L1', 'L2', 'L3', 'L4'].join(t('loss.between')) })
      assert.notEqual(said, `notKept.${kind}`)
      assert.ok(message.includes(said), `${locale} ${kind}: ${message}`)
      assert.ok(message.includes(t('notKept.timeline')), `${locale} ${kind}: ${message}`)
      assert.ok(message.includes(t('loss.moreAlike', { count: 2 })), `${locale} ${kind}: ${message}`)
    }
  }
  const t = strings('en-US')
  assert.match(notKeptNotice(t, [...layers('movie', 7), timeline]).message, /layer “L0”, “L1”, “L2”, “L3”, “L4” it keeps.* for 2 more\. It has no place for the timeline\. The rest/)
  assert.match(notKeptNotice(t, layers('movie', 2)).message, /layer “L0”, “L1” it keeps only the frame that shows\. The rest/)
  // One that comes later is named, though the ones before it had filled the sentence.
  const notice = new NotKeptNotice()
  notice.next(t, layers('movie', 6))
  assert.equal(notice.next(t, layers('movie', 6)), null, 'the sixth was counted')
  assert.match(notice.next(t, layers('movie', 7)).message, /layer “L6”, “L0”/)
})

test('the picture on the clipboard is the editor\'s own copy only when it is that picture', async () => {
  // An "image" here is a header byte (how it was written) and its pixels.
  const png = (written, ...pixels) => new Uint8Array([written, ...pixels])
  // A header byte over 100 is a colour profile, which takes that much off the converted red.
  const decode = async (bytes, colors) => {
    const data = new Uint8ClampedArray(bytes.slice(1))
    if (colors === 'converted' && bytes[0] > 100) for (let at = 0; at < data.length; at += 4) data[at] -= bytes[0] - 100
    return { width: data.length / 4, height: 1, data }
  }
  const own = new OwnCopy(decode)
  const mine = png(1, 200, 0, 0, 255, 0, 0, 0, 255)
  assert.equal(await own.is(mine), false, 'nothing was copied')
  const wrote = own.begin()
  assert.equal(await own.is(mine), false, 'the write failed, or is still under way')
  wrote(mine)
  assert.equal(await own.is(mine.slice()), true)
  assert.equal(await own.is(png(2, 200, 0, 0, 255, 0, 0, 0, 255)), true, 'written anew by the browser')
  assert.equal(await own.is(png(1, 200, 0, 0, 255, 0, 0, 9, 255)), false, 'another picture of the same size')
  assert.equal(await own.is(png(1, 200, 0, 0, 255)), false)
  const profiled = own.begin()
  profiled(png(110, 200, 0, 0, 255))
  assert.equal(await own.is(png(2, 200, 0, 0, 255)), true, 'its profile dropped on the way')
  assert.equal(await own.is(png(2, 190, 0, 0, 255)), true, 'its colours converted on the way')
  assert.equal(await own.is(png(2, 195, 0, 0, 255)), false)
  own.begin()
  assert.equal(await own.is(mine), false, 'copied again, not yet on the clipboard')
  wrote(mine)
  assert.equal(await own.is(mine), false, 'a write of the copy before says nothing')
  assert.equal(samePicture({ width: 1, height: 1, data: new Uint8ClampedArray([1, 2, 3, 4]) }, { width: 1, height: 1, data: new Uint8ClampedArray([1, 2, 3, 4]) }), true)
})

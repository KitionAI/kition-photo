// The sources Apply Image, Calculations and Match Color ask for, against the built web engine: a
// layer or the whole picture, one of its channels, inverted, through a mask.
import { existsSync, readFileSync } from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import { initialValues, paramFields, paramsOf } from './params.ts'
import { asksNow, sourceFields, withSources } from './sources.ts'

const engineDir = new URL('../../public/engine/', import.meta.url)
const sdk = existsSync(new URL('kition_photo_kit_bg.wasm', engineDir))
  ? await (async () => {
      const module = await import(new URL('kition_photo_kit.js', engineDir).href)
      module.initSync({ module: readFileSync(new URL('kition_photo_kit_bg.wasm', engineDir)) })
      return module
    })()
  : null
const skip = sdk ? false : 'the web engine is not built'
const words = { t: (key) => key, phrase: (english) => english }
const APPLY = 'image.applyImage'
const CALCULATE = 'image.calculations'
const MATCH = 'image.adjustments.matchColor'

/** A 16 × 16 picture: an orange layer (192, 128, 32) under an empty one, which is active, and what the dialogs know of it. */
function picture() {
  const doc = sdk.PhotoDocument.create('Untitled', 16, 16)
  const run = (command, params = {}) => JSON.parse(doc.execute(command, JSON.stringify(params)))
  const orange = run('layer.new.layer', { name: 'Orange' }).layer
  run('edit.fill', { contents: 'color', color: { rgb: '#C08020' } })
  const top = run('layer.new.layer', { name: 'Top' }).layer
  const colors = ['Red', 'Green', 'Blue'].map((name) => ({ name, hidden: false }))
  const info = {
    hasSelection: false,
    channels: { composite: 'RGB', colors, alpha: [] },
    layers: [
      { id: top, name: 'Top', kind: 'Raster', hasMask: false },
      { id: orange, name: 'Orange', kind: 'Raster', hasMask: false },
      { id: 90, name: 'Curves', kind: 'Adjustment', hasMask: true },
    ],
  }
  const pixel = (sampleLayer = 'current') => run('file.sampleColor', { x: 5, y: 5, size: 'point', sampleLayer }).map((value) => Math.round(value * 255))
  return { doc, run, info, orange, top, pixel }
}

const engine = sdk ? new Map(JSON.parse(sdk.PhotoDocument.create('Untitled', 16, 16).commands()).map((command) => [command.id, command])) : new Map()

/** What the dialog of `command` sends with `chosen` over its starting values. */
function sent(command, info, chosen = {}) {
  const fields = [...sourceFields(command, info, chosen, words).map((item) => item.field), ...paramFields(engine.get(command))]
  const values = initialValues(fields, chosen)
  return withSources(command, paramsOf(fields.filter((field) => asksNow(command, field.key, values)), values))
}

test('the dialogs ask for a layer and a channel of it, and for no document: one is open', { skip }, () => {
  const { info } = picture()
  for (const command of [APPLY, CALCULATE, MATCH]) {
    const fields = [...sourceFields(command, info, {}, words).map((item) => item.field), ...paramFields(engine.get(command))]
    const keys = fields.map((field) => field.key)
    assert.equal(new Set(keys).size, keys.length, `${command} asks for something twice: ${keys}`)
    assert.deepEqual(keys.filter((key) => /document/i.test(key)), [])
  }
  const [layer, channel] = sourceFields(APPLY, info, {}, words)
  assert.deepEqual(layer.field.options, ['merged', ...info.layers.slice(0, 2).map((item) => String(item.id))])
  assert.deepEqual(channel.field.options, ['composite', 'red', 'green', 'blue'])
})

test("a layer adds its transparency and its mask to the channels, a selection and the saved ones are there for all", { skip }, () => {
  const { info, orange } = picture()
  const masked = { ...info, hasSelection: true, channels: { ...info.channels, alpha: [{ index: 0, name: 'Alpha 1', hidden: true }] }, layers: info.layers.map((layer) => ({ ...layer, hasMask: layer.id === orange })) }
  const of = (values) => sourceFields(APPLY, masked, values, words).find((item) => item.field.key === 'sourceChannel').field.options
  assert.deepEqual(of({}), ['composite', 'red', 'green', 'blue', 'selection', 'alpha:0'])
  assert.deepEqual(of({ sourceLayer: String(orange) }), ['composite', 'red', 'green', 'blue', 'transparency', 'mask', 'selection', 'alpha:0'])
  assert.deepEqual(sent(APPLY, masked, { sourceChannel: 'alpha:0' }).source, { channel: 0 })
})

test('a mask is asked for by its channel; Scale and Offset only for Add and Subtract', { skip }, () => {
  const { info } = picture()
  const plain = sent(APPLY, info)
  assert.deepEqual([plain.mask, plain.scale, plain.offset, plain.source], [undefined, undefined, undefined, { channel: 'composite' }])
  const added = sent(APPLY, info, { blending: 'add', maskChannel: 'green' })
  assert.deepEqual([added.mask, added.scale, added.offset], [{ channel: 'green' }, 1, 0])
})

test('every blending the dialogs offer is one the engine takes', { skip }, () => {
  const { run, info } = picture()
  for (const command of [APPLY, CALCULATE]) {
    const { options } = paramFields(engine.get(command)).find((field) => field.key === 'blending')
    assert.ok(options.length === 21 && options.includes('add') && options.includes('softLight'), options.join())
    for (const blending of options) assert.doesNotThrow(() => run(command, sent(command, info, { blending })), `${command} ${blending}`)
  }
})

test('Apply Image puts the chosen channel into the active layer', { skip }, () => {
  const { run, info, orange, pixel } = picture()
  run(APPLY, sent(APPLY, info, { sourceLayer: String(orange), sourceChannel: 'green', blending: 'normal' }))
  assert.deepEqual(pixel(), [128, 128, 128, 255])
  run(APPLY, sent(APPLY, info, { sourceLayer: String(orange), sourceChannel: 'red', sourceInvert: true, blending: 'normal' }))
  assert.deepEqual(pixel(), [63, 63, 63, 255])
})

test('Calculations blends its two sources into a new channel', { skip }, () => {
  const { run, info, orange, pixel } = picture()
  const made = run(CALCULATE, sent(CALCULATE, info, { source1Layer: String(orange), source1Channel: 'red', source2Layer: String(orange), source2Channel: 'green', blending: 'lighten' }))
  assert.equal(made.channel, 0)
  run('channel.target', { channel: 'composite' })
  run(APPLY, { source: { channel: made.channel }, blending: 'normal' })
  assert.deepEqual(pixel(), [192, 192, 192, 255])
})

test("Match Color takes a layer's colours, the picture's, or none", { skip }, () => {
  const { run, info, orange, pixel } = picture()
  run('edit.fill', { contents: 'color', color: { rgb: '#4060A0' } })
  assert.deepEqual(['none', 'merged', String(orange)].map((sourceLayer) => { const { source, sourceLayer: layer } = sent(MATCH, info, { sourceLayer }); return [source, layer] }), [[undefined, undefined], [0, undefined], [0, orange]])
  run(MATCH, sent(MATCH, info, { sourceLayer: 'none' }))
  const before = pixel()
  run(MATCH, sent(MATCH, info, { sourceLayer: String(orange) }))
  const after = pixel()
  assert.ok(Math.abs(before[2] - 160) <= 2 && Math.abs(after[0] - 192) <= 6 && Math.abs(after[2] - 32) <= 10, `${before} then ${after}`)
})

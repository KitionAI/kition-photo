// The "…" menu rows against the built web engine: none runs bare with
// the engine's defaults, every generic dialog's control has a Chinese label, and every dialog's
// starting values run without the engine refusing them. Skipped until `pnpm --dir web engine`
// has built the engine. Run with `pnpm --dir web test:parity` (node --test).
import { existsSync, readFileSync } from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import { PHOTO_MENUS } from '../menus/catalog.ts'
import { isHiddenInMenus } from '../menus/hidden.ts'
import { LayerNames } from '../layerNames.ts'
import { CATALOGS, PHRASES } from '../strings.ts'
import { optionLabel, paramLabel } from './labels.ts'
import { blendLabel, humanize, initialValues, paramFields, paramsOf, withValue } from './params.ts'
import { dialogFor, isEllipsis } from './routes.ts'

const engineDir = new URL('../../public/engine/', import.meta.url)
const sdk = existsSync(new URL('kition_photo_kit_bg.wasm', engineDir))
  ? await (async () => {
      const module = await import(new URL('kition_photo_kit.js', engineDir).href)
      module.initSync({ module: readFileSync(new URL('kition_photo_kit_bg.wasm', engineDir)) })
      return module
    })()
  : null
const skip = sdk ? false : 'the web engine is not built'
const engine = sdk ? new Map(JSON.parse(sdk.PhotoDocument.create('Untitled', 16, 16).commands()).map((command) => [command.id, command])) : new Map()

/** The "…" rows the menus draw that the engine has, with the dialog each opens (null: runs at once). */
const rows = () =>
  [...new Map(PHOTO_MENUS.filter((row) => isEllipsis(row.label) && !isHiddenInMenus(row) && engine.has(row.command)).map((row) => [row.command, row])).values()].map((row) => {
    const command = engine.get(row.command)
    return { command, kind: dialogFor({ id: command.id, title: command.title, asks: paramFields(command).length > 0 }) }
  })

test('no "…" row runs with the engine\'s defaults: each opens a dialog, or has nothing at all to ask', { skip }, () => {
  const bare = rows().filter((row) => row.kind === null).map((row) => row.command.id)
  // Layer from Background and New Adjustment Layer › Invert take no values: running them is all there is.
  assert.deepEqual(bare.sort(), ['layer.new.layerFromBackground', 'layer.newAdjustmentLayer.invert'])
  // The editor gives a layer it names its `name` itself (layerNames.ts); any other `name` is a value to ask.
  const layers = new LayerNames((english) => english)
  for (const id of bare) {
    const given = ['at', 'coalesce', 'layer', 'region', 'path', ...(layers.names(id) ? ['name'] : [])]
    const own = Object.keys(engine.get(id).schema ?? {}).filter((key) => !given.includes(key))
    assert.deepEqual(own, [], `${id} has values to ask`)
  }
})

/** Upstream's Chinese phrases (plain UI text, the first column empty). */
const upstreamChinese = new Set(
  readFileSync(new URL('../i18n/upstream/zh-hans.tsv', import.meta.url), 'utf8')
    .split('\n')
    .filter((line) => !line.startsWith('#'))
    .map((line) => line.split('\t'))
    .filter(([context, , chinese]) => context === '' && chinese)
    .map(([, english]) => english),
)

test("every generic dialog's control and choice has a Chinese label (the editor's own or upstream's)", { skip }, () => {
  const zh = CATALOGS['zh-CN']
  const en = CATALOGS['en-US']
  const missing = []
  for (const { command, kind } of rows()) {
    if (kind !== 'params') continue
    for (const field of paramFields(command)) {
      if (!zh[`param.${field.key}`] && !upstreamChinese.has(humanize(field.key))) missing.push(`${command.id}: ${field.key}`)
      if (field.kind === 'choice') for (const option of field.options) if (!zh[`option.${option}`] && !upstreamChinese.has(blendLabel(option) ?? humanize(option))) missing.push(`${command.id}: ${field.key}=${option}`)
    }
  }
  assert.deepEqual(missing, [], 'labels without a Chinese translation (add them to strings.ts)')
  // The editor's own labels exist in both languages.
  const own = (catalog) => Object.keys(catalog).filter((key) => key.startsWith('param.') || key.startsWith('option.') || key.startsWith('dialog.')).sort()
  assert.deepEqual(own(zh), own(en))
})

test('a word with two meanings is translated for the dialog it stands in', () => {
  const zh = CATALOGS['zh-CN']
  // Upstream's catalog gives "Type" the Type menu's word, "Zoom" the Zoom tool's.
  const words = { t: (key) => zh[key] ?? key, phrase: (english) => PHRASES['zh-CN'][english] ?? `upstream: ${english}` }
  assert.equal(paramLabel(words, 'kind', 'filter.distort.wave'), '类型')
  assert.equal(paramLabel(words, 'count', 'filter.stylize.tiles'), '拼贴数')
  assert.equal(paramLabel(words, 'elevation', 'filter.render.lightingEffects'), '仰角')
  assert.notEqual(paramLabel(words, 'height', 'filter.render.lightingEffects'), paramLabel(words, 'elevation', 'filter.render.lightingEffects'))
  assert.deepEqual(['spot', 'point', 'infinite'].map((kind) => optionLabel(words, kind, 'filter.render.lightingEffects', 'lightType')), ['聚光灯', '点光', '无限光'])
  assert.equal(optionLabel(words, 'zoom', 'filter.render.lensFlare', 'lens'), '50-300 毫米变焦')
  assert.equal(optionLabel(words, 'zoom', 'filter.blur.radialBlur', 'method'), 'upstream: Zoom')
})

/** A document with a painted, selected layer: what most dialogs act on. */
function paintedDocument() {
  const doc = sdk.PhotoDocument.create('Untitled', 64, 64)
  for (const [command, params] of [
    ['layer.new.layer', {}],
    ['edit.selectAll', {}],
    ['edit.fill', { contents: 'foreground' }],
    ['select.saveSelection', { name: 'Alpha 1' }],
  ])
    doc.execute(command, JSON.stringify(params))
  return doc
}

test("every generic dialog's starting values run in the engine (the rows that failed bare included)", { skip }, () => {
  const refused = []
  let ran = 0
  for (const { command, kind } of rows()) {
    if (kind !== 'params') continue
    const doc = paintedDocument()
    try {
      if (JSON.parse(doc.disabledCommands()).includes(command.id)) continue
      const fields = paramFields(command)
      const params = paramsOf(fields, initialValues(fields))
      // Load Selection's channel comes from the document (its saved selections first).
      if (command.id === 'select.loadSelection') params.channel = 'Alpha 1'
      doc.execute(command.id, JSON.stringify(params))
      ran += 1
    } catch (error) {
      refused.push(`${command.id}: ${String(error).slice(0, 120)}`)
    } finally {
      doc.free()
    }
  }
  assert.deepEqual(refused, [], 'dialogs whose starting values the engine refuses')
  assert.ok(ran > 100, `ran ${ran}`)
})

/** A picture with colour, shade and an edge everywhere, on a layer of its own, and the editor's colours set to neither black nor white. */
function colourfulDocument(command) {
  const doc = sdk.PhotoDocument.create('Untitled', 96, 64)
  const run = (id, params) => doc.execute(id, JSON.stringify(params))
  run('layer.new.layer', {})
  for (const [x, y, width, height, rgb] of [[0, 0, 96, 64, '#7a94b8'], [6, 6, 40, 30, '#d8602c'], [36, 24, 44, 34, '#3c8a4e'], [60, 4, 30, 26, '#e8d890'], [16, 40, 14, 18, '#402848']]) {
    run('select.rect', { x, y, width, height })
    run('edit.fill', { contents: 'color', color: { rgb } })
  }
  run('edit.deselectAll', {})
  run('tool.setColors', { foreground: { rgb: '#c03060' }, background: { rgb: '#30a0c0' } })
  if (/^select\.modify|smartFill|saveSelection|crop/i.test(command)) run('select.rect', { x: 20, y: 14, width: 50, height: 36 })
  return doc
}

test('a generic dialog left as it opened does what its command does by itself', { skip }, () => {
  const colors = { foreground: '#c03060', background: '#30a0c0' }
  const differ = []
  let compared = 0
  for (const { command, kind } of rows()) {
    if (kind !== 'params') continue
    const fields = paramFields(command, colors)
    const [bare, dialog] = [{}, paramsOf(fields, initialValues(fields))].map((params) => {
      const doc = colourfulDocument(command.id)
      try {
        doc.execute(command.id, JSON.stringify(params))
        return Buffer.from(doc.render(0, 0, 1, 96, 64))
      } catch {
        return null
      } finally {
        doc.free()
      }
    })
    // A command that needs a value refuses to run bare: its dialog has nothing to agree with.
    if (!bare) continue
    compared += 1
    // Two levels of a channel: a colour the engine keeps as fractions is written in 8 bits here.
    const off = dialog ? dialog.reduce((most, value, index) => Math.max(most, Math.abs(value - bare[index])), 0) : 255
    if (off > 2) differ.push(`${command.id}: off by ${off}`)
  }
  assert.deepEqual(differ, [], 'dialogs whose untouched OK is not the command\'s own default')
  assert.ok(compared > 100, `compared ${compared}`)
})

test("a photo filter's colour is the chosen filter's until the person picks another", { skip }, () => {
  for (const id of ['image.adjustments.photoFilter', 'layer.newAdjustmentLayer.photoFilter']) {
    const command = engine.get(id)
    const fields = paramFields(command)
    const density = fields.find((field) => field.key === 'density')
    assert.deepEqual([density.min, density.max, density.initial], [0, 100, 25], `${id}: density in percent`)
    const drawn = (params) => {
      const doc = colourfulDocument(id)
      doc.execute(id, JSON.stringify(params))
      const pixels = Buffer.from(doc.render(0, 0, 1, 96, 64)).toString('base64')
      doc.free()
      return pixels
    }
    const start = initialValues(fields)
    for (const filter of fields.find((field) => field.key === 'filter').options) {
      const values = withValue(fields, start, 'filter', filter)
      assert.equal(drawn(paramsOf(fields, values)), drawn({ filter }), `${id}: ${filter}`)
    }
    const own = withValue(fields, withValue(fields, start, 'filter', 'green'), 'color', '#ff00ff')
    assert.equal(own.color, '#ff00ff')
    assert.equal(own.filter, 'green')
  }
})

/** The rows upstream labels without "…" that ask before they run, and Refine Selection…. */
const ASKING = ['edit.transform.warp', 'layer.objectLayers.warp', 'layer.renameLayer', 'select.edgeRefine']

test('Warp, Rename Layer and Refine Selection ask, and what they start with runs', { skip }, () => {
  const zh = CATALOGS['zh-CN']
  for (const id of ASKING) {
    const command = engine.get(id)
    const row = PHOTO_MENUS.find((item) => item.command === id)
    assert.ok(row && !isHiddenInMenus(row), `${id} is a menu row`)
    const fields = paramFields(command)
    assert.equal(dialogFor({ id, title: command.title, asks: fields.length > 0 }), 'params', id)
    for (const field of fields) {
      assert.ok(zh[`param.${field.key}`] || upstreamChinese.has(humanize(field.key)), `${id}: ${field.key} in Chinese`)
      if (field.kind === 'choice') for (const option of field.options) assert.ok(zh[`option.${option}`] || upstreamChinese.has(blendLabel(option) ?? humanize(option)), `${id}: ${field.key}=${option} in Chinese`)
    }
    const doc = sdk.PhotoDocument.create('Untitled', 64, 64)
    for (const [setup, params] of [
      ['layer.new.layer', {}],
      ['select.rect', { x: 16, y: 16, width: 32, height: 32 }],
      ['edit.fill', { contents: 'foreground' }],
      ...(id === 'layer.objectLayers.warp' ? [['layer.objectLayers.convertToObjectLayer', {}]] : []),
    ])
      doc.execute(setup, JSON.stringify(params))
    const drawn = () => Buffer.from(doc.render(0, 0, 1, 64, 64)).toString('base64')
    const before = drawn()
    // Rename Layer opens with the layer's own name; the person types another.
    const params = { ...paramsOf(fields, initialValues(fields)), ...(id === 'layer.renameLayer' ? { name: 'Sky' } : {}) }
    doc.execute(id, JSON.stringify(params))
    if (id.endsWith('.warp')) assert.notEqual(drawn(), before, `${id} bends the layer`)
    doc.free()
  }
})

test('no row the menus draw is refused for want of a value it never asks for', { skip }, () => {
  /** Rows the editor answers itself instead of running them bare: Find Layers opens the Layers panel's search. */
  const ANSWERED = new Set(['select.findLayers'])
  const kinds = [
    [['layer.new.layer', {}], ['edit.selectAll', {}], ['edit.fill', { contents: 'foreground' }]],
    [['layer.new.layer', {}], ['edit.selectAll', {}], ['edit.fill', { contents: 'foreground' }], ['layer.objectLayers.convertToObjectLayer', {}]],
    [['text.add', { x: 5, y: 30, text: 'Hi', fontSize: 20 }]],
    [['shape.add', { kind: 'rectangle', frame: { x: 5, y: 5, width: 20, height: 20 } }]],
  ]
  const shown = [...new Set(PHOTO_MENUS.filter((row) => !isHiddenInMenus(row) && engine.has(row.command)).map((row) => row.command))]
  const bare = shown.map((id) => engine.get(id)).filter((command) => !ANSWERED.has(command.id) && dialogFor({ id: command.id, title: command.title, asks: paramFields(command).length > 0 }) === null)
  assert.ok(bare.length > 100, `${bare.length} rows run at once`)
  const refused = new Set()
  for (const setup of kinds)
    for (const command of bare) {
      const doc = sdk.PhotoDocument.create('Untitled', 64, 64)
      for (const [id, params] of setup) doc.execute(id, JSON.stringify(params))
      if (!JSON.parse(doc.disabledCommands()).includes(command.id)) {
        try {
          doc.execute(command.id, '{}')
        } catch (error) {
          if (String(error).includes('invalid_params')) refused.add(`${command.id}: ${String(error).slice(0, 120)}`)
        }
      }
      doc.free()
    }
  assert.deepEqual([...refused], [], 'rows that fail unless something asks for a value')
})

test('Smart Scale asks for the size in percent, and changes nothing until it is set', { skip }, () => {
  const command = engine.get('edit.smartScale')
  const fields = paramFields(command)
  assert.equal(dialogFor({ id: command.id, title: command.title, asks: fields.length > 0 }), 'params')
  assert.deepEqual(fields.map((field) => field.key).sort(), ['amount', 'protectSkinTones', 'scaleX', 'scaleY'])
  const size = (values) => {
    const doc = colourfulDocument(command.id)
    try {
      return JSON.parse(doc.execute(command.id, JSON.stringify(paramsOf(fields, { ...initialValues(fields), ...values })))).to
    } finally {
      doc.free()
    }
  }
  assert.deepEqual(size({}), [96, 64])
  assert.deepEqual(size({ scaleX: 50 }), [48, 64])
})

// The names of the layers a person makes, in the language of the editor, and the names every image
// has as the panels show them.
import { existsSync, readFileSync } from 'node:fs'
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { ADJUSTMENT_NAMES, LayerNames, shownName } from './layerNames.ts'
import { plainLast } from './i18n/phrases.ts'
import { paramFields } from './dialogs/params.ts'
import { PHRASES } from './strings.ts'

const at = (path) => new URL(path, import.meta.url)
const upstream = new Map(
  plainLast(readFileSync(at('./i18n/upstream/zh-hans.tsv'), 'utf8'))
    .split('\n')
    .map((line) => line.split('\t'))
    .filter((columns) => columns.length >= 3 && columns[2])
    .map(([, english, text]) => [english, text]),
)
const chinese = (english) => PHRASES['zh-CN'][english] ?? upstream.get(english) ?? english
const english = (text) => text

const layer = (id, name, more = {}) => ({ id, name, background: false, selected: false, ...more })
const image = (layers, more = {}) => ({ layers, activeLayer: layers[0]?.id ?? null, hasSelection: false, ...more })

const PLAIN = [
  ['layer.new.layer', {}, '图层 1'],
  ['edit.paste', {}, '图层 1'],
  ['layer.stampVisible', {}, '图层 1'],
  ['layer.new.group', {}, '组 1'],
  ['layer.groupLayers', {}, '组 1'],
  ['layer.newFillLayer.solidColor', {}, '颜色填充 1'],
  ['gradient.fill.add', {}, '渐变填充 1'],
  ['pattern.presets.apply', {}, '图案填充 1'],
  ['layer.newAdjustmentLayer.levels', {}, '色阶 1'],
  ['layer.newAdjustmentLayer.photoFilter', {}, '照片滤镜 1'],
  ['shape.add', { kind: 'rectangle' }, '矩形 1'],
  ['shape.add', { kind: 'roundedRectangle' }, '圆角矩形 1'],
  ['shape.add', { kind: 'ellipse' }, '椭圆 1'],
  ['shape.add', { kind: 'polygon' }, '多边形 1'],
  ['shape.add', { kind: 'line' }, '线条 1'],
  ['shape.add', { kind: 'path' }, '形状 1'],
]

test('a layer a person makes is named in the language of the editor', () => {
  for (const [command, params, name] of PLAIN) {
    const names = new LayerNames(chinese)
    assert.equal(names.names(command), true, command)
    assert.equal(names.take(command, params, image([layer(1, 'Background')])), name, `${command} ${JSON.stringify(params)}`)
  }
  assert.equal(new LayerNames(chinese).names('layer.select'), false)
  for (const [kind, word] of Object.entries(ADJUSTMENT_NAMES)) assert.notEqual(chinese(word), word, kind)
})

test('the engine names the layer in English, and one that was given a name', () => {
  for (const [command, params] of [...PLAIN, ['layer.duplicate', {}]]) assert.equal(new LayerNames(english).take(command, params, image([layer(1, 'Ink')])), null, command)
  assert.equal(new LayerNames(chinese).take('layer.new.layer', { name: 'Sky' }, image([])), null)
})

test('a new name is the first number free, also of commands still running', () => {
  const names = new LayerNames(chinese)
  const now = image([layer(3, '图层 3'), layer(1, '图层 1')])
  assert.equal(names.take('layer.new.layer', {}, now), '图层 2')
  assert.equal(names.take('layer.new.layer', {}, now), '图层 4')
  names.release('图层 2')
  assert.equal(names.take('layer.new.layer', {}, now), '图层 2')
})

test('a copy is named after its layer', () => {
  const take = (now, params = {}, command = 'layer.duplicate') => new LayerNames(chinese).take(command, params, now)
  assert.equal(take(image([layer(1, 'Sky')])), 'Sky 拷贝')
  assert.equal(take(image([layer(2, 'Sky 拷贝'), layer(1, 'Sky')])), 'Sky 拷贝 2')
  assert.equal(take(image([layer(2, 'Sky copy 4'), layer(1, 'Sky')])), 'Sky 拷贝')
  assert.equal(take(image([layer(2, 'Sky'), layer(1, 'Background', { background: true })]), { layer: 1 }), '背景 拷贝')
  assert.equal(take(image([layer(1, 'Copywriting')])), 'Copywriting 拷贝')
  assert.equal(take(image([layer(1, '$& (1)')])), '$& (1) 拷贝')
  // Several at once are each named after their own by the engine.
  const several = image([layer(2, 'Sky', { selected: true }), layer(1, 'Sea', { selected: true })])
  assert.equal(take(several), null)
  assert.equal(take(several, { layer: 1 }), 'Sea 拷贝')
  // Layer via Copy copies the layer, or with a selection makes a new one of its part.
  assert.equal(take(image([layer(1, 'Sky')]), {}, 'layer.new.layerViaCopy'), 'Sky 拷贝')
  assert.equal(take(image([layer(1, 'Sky')], { hasSelection: true }), {}, 'layer.new.layerViaCopy'), '图层 1')
})

test('the names every image has are shown in the language of the editor', () => {
  assert.equal(shownName(layer(1, 'Background', { background: true }), chinese), '背景')
  assert.equal(shownName(layer(1, 'Layer 0'), chinese), '图层 0')
  // An ordinary layer's name is the person's own.
  assert.equal(shownName(layer(1, 'Background'), chinese), 'Background')
  assert.equal(shownName(layer(1, 'Layer 1'), chinese), 'Layer 1')
  assert.equal(shownName(layer(1, 'Layer 0'), english), 'Layer 0')
})

test('a new fill or adjustment layer asks for no name', () => {
  const schema = { name: { type: 'string' }, opacity: { type: 'number', minimum: 0, maximum: 1 } }
  const asked = (id) => paramFields({ id, params: null, schema }).map((field) => field.key)
  assert.deepEqual(asked('layer.newFillLayer.solidColor'), ['opacity'])
  assert.deepEqual(asked('layer.newAdjustmentLayer.levels'), ['opacity'])
  assert.deepEqual(asked('layer.new.layer'), ['name', 'opacity'])
})

const engineDir = at('../public/engine/')
const engine = existsSync(new URL('kition_photo_kit_bg.wasm', engineDir))
  ? await (async () => {
      const module = await import(new URL('kition_photo_kit.js', engineDir).href)
      module.initSync({ module: readFileSync(new URL('kition_photo_kit_bg.wasm', engineDir)) })
      return module
    })()
  : null

test('every command the editor names a layer for takes the name', { skip: engine ? false : 'the web engine is not built' }, () => {
  const names = new LayerNames(chinese)
  const commands = JSON.parse(engine.PhotoDocument.create('Untitled', 16, 16).commands()).filter((command) => names.names(command.id))
  assert.ok(commands.length >= 35, `${commands.length} commands`)
  assert.deepEqual(commands.filter((command) => !('name' in (command.schema ?? {}))).map((command) => command.id), [])
})

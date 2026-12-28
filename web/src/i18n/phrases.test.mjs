// The editor's phrases: a word's plain translation beats the one it has in a single context, and
// every name the engine's own libraries hold is drawn in Chinese.
import { existsSync, readFileSync, readdirSync } from 'node:fs'
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { parsePhrases } from '@kition/base/editor'
import { PHRASES } from '../strings.ts'

const at = (path) => new URL(path, import.meta.url)
const unescape = (text) => text.replace(/\\(.)/g, (_, next) => ({ n: '\n', t: '\t' })[next] ?? next)
/** A catalog's lines as [context, English, translation]. */
const rows = (catalog) =>
  catalog
    .split('\n')
    .filter((line) => line.trim() && !line.startsWith('#'))
    .map((line) => line.split('\t'))
    .filter((columns) => columns.length >= 3 && columns[1] && columns[2])
/** The words as the editor looks them up by the English alone (a key with U+0004 in it is a word in one context). */
const words = (catalog) => new Map([...parsePhrases(catalog)].filter(([key]) => !key.includes('\u0004')))
const catalogs = readdirSync(at('./upstream/')).filter((name) => name.endsWith('.tsv'))

test('a word with a meaning of its own is not shown as the one it has in a single context', () => {
  const chinese = readFileSync(at('./upstream/zh-hans.tsv'), 'utf8')
  assert.equal(words(chinese).get('Black'), '黑色')
  assert.equal(words(chinese).get('Tint'), '色调')
  assert.deepEqual([...words('fontWeight\tBlack\tB\n\tBlack\tA\nfontWeight\tHeavy\tC')], [['Black', 'A'], ['Heavy', 'C']])
  assert.deepEqual([...words('\tBlack\tA\nfontWeight\tBlack\tB')], [['Black', 'A']])
  assert.ok(catalogs.length >= 16, `${catalogs.length} catalogs`)
  for (const name of catalogs) {
    const catalog = readFileSync(at(`./upstream/${name}`), 'utf8')
    const shown = words(catalog)
    const plain = new Map(rows(catalog).filter(([context]) => context === '').map(([, english, text]) => [unescape(english), unescape(text)]))
    assert.deepEqual([...plain].filter(([english, text]) => shown.get(english) !== text), [], name)
    assert.equal(shown.size, new Set(rows(catalog).map(([, english]) => unescape(english))).size, name)
  }
})

const engineDir = at('../../public/engine/')
const engine = existsSync(new URL('kition_photo_kit_bg.wasm', engineDir))
  ? await (async () => {
      const module = await import(new URL('kition_photo_kit.js', engineDir).href)
      module.initSync({ module: readFileSync(new URL('kition_photo_kit_bg.wasm', engineDir)) })
      return module
    })()
  : null

test('every change the History panel can list has its Chinese', { skip: engine ? false : 'the web engine is not built' }, () => {
  const chinese = words(readFileSync(at('./upstream/zh-hans.tsv'), 'utf8'))
  // The same in both languages.
  const same = new Set(['180°', 'HSB/HSL', 'Windows', 'Windows LCD'])
  const titles = JSON.parse(engine.PhotoDocument.create('Untitled', 16, 16).commands())
    .filter((command) => command.mutates || command.shortcut)
    .map((command) => command.title)
  assert.ok(titles.length > 600, `${titles.length} titles`)
  assert.deepEqual([...new Set(titles)].filter((title) => !(title in PHRASES['zh-CN']) && !chinese.has(title) && !same.has(title)), [])
})

test("every name in the engine's own brushes, shapes and swatches has its Chinese", () => {
  const chinese = words(readFileSync(at('./upstream/zh-hans.tsv'), 'utf8'))
  const phrased = (english) => english in PHRASES['zh-CN'] || chinese.has(english)
  const source = (path) => readFileSync(at(`../../../crates/engine/${path}`), 'utf8').split('#[cfg(test)]')[0]
  const names = (text, pattern) => [...text.matchAll(pattern)].map((match) => match[1])
  const brushes = source('paint/src/presets.rs')
  const shapes = source('engine/src/presets/shapes.rs').split('pub fn builtin() -> Vec<Group<ShapePreset>>')[1].split('\npub fn ')[0]
  const swatches = source('engine/src/presets/swatches.rs').split('pub fn builtin() -> Vec<Group<Swatch>>')[1]
  const hues = names(swatches.match(/let hues = \[([^\]]+)\]/)[1], /"([^"]+)"/g)
  const lists = {
    brushes: [...names(brushes, /\bg\(\s*"([^"]+)"/g), ...names(brushes, /preset\("([^"]+)"/g)],
    shapes: names(shapes, /\(?"([A-Z][A-Za-z]*(?:[ -][A-Z][A-Za-z]*)*)",/g),
    swatches: [...names(swatches, /\("([^"]+)", \d+\)/g), ...names(swatches, /Group::new\("([^"]+)"/g), ...hues, ...hues.flatMap((hue) => [`Pastel ${hue}`, `Dark ${hue}`])],
  }
  assert.ok(lists.brushes.length >= 40 && lists.shapes.length >= 39 && lists.swatches.length >= 40, JSON.stringify(Object.values(lists).map((list) => list.length)))
  for (const [library, list] of Object.entries(lists)) assert.deepEqual(list.filter((name) => !phrased(name)), [], library)
})

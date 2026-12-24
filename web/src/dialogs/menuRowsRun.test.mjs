// The menus' rows, run (`menuRows.test.mjs` checks what their dialogs ask): none is clicked in vain,
// and none puts another document in place of the open one.
import { existsSync, readFileSync } from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import { PHOTO_MENUS } from '../menus/catalog.ts'
import { isHiddenInMenus } from '../menus/hidden.ts'
import { initialValues, paramFields, paramsOf } from './params.ts'
import { dialogFor, isEllipsis, makesDocument } from './routes.ts'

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

/** A picture with colour and an edge everywhere, on a layer of its own, and the editor's colours set to neither black nor white. */
function picture(steps = []) {
  const doc = sdk.PhotoDocument.create('Untitled', 96, 64)
  const run = (id, params) => doc.execute(id, JSON.stringify(params))
  run('layer.new.layer', {})
  for (const [x, y, width, height, rgb] of [[0, 0, 96, 64, '#7a94b8'], [6, 6, 40, 30, '#d8602c'], [36, 24, 44, 34, '#3c8a4e'], [60, 4, 30, 26, '#e8d890'], [16, 40, 14, 18, '#402848']]) {
    run('select.rect', { x, y, width, height })
    run('edit.fill', { contents: 'color', color: { rgb } })
  }
  run('edit.deselectAll', {})
  run('tool.setColors', { foreground: { rgb: '#c03060' }, background: { rgb: '#30a0c0' } })
  for (const [id, params] of steps) run(id, params)
  return doc
}

/** The commands that cannot run on `picture(steps)`. */
function disabledAfter(steps) {
  const doc = picture(steps)
  const ids = JSON.parse(doc.disabledCommands())
  doc.free()
  return ids
}

/** Rows that rightly leave the picture as it is, or that the editor itself answers. */
const CHANGES_NOTHING = {
  'edit.copy': 'fills the clipboard',
  'edit.copyMerged': 'fills the clipboard',
  'edit.purge.videoCache': 'empties a cache',
  'edit.transform.again': 'needs a transform to repeat',
  'image.mode.rgb': 'the picture is RGB already',
  'image.mode.bits8': 'the picture has 8 bits already',
  'image.revealAll': 'nothing is outside the canvas',
  'image.analysis.rulerTool': 'chooses the Ruler',
  'image.analysis.countTool': 'chooses the Count tool',
  'layer.layerStyle.copyLayerStyle': 'keeps the style to paste',
  'layer.vectorMask.currentPath': 'needs a work path',
  'layer.vectorMask.fromPath': 'needs a work path',
  'layer.vectorMask.delete': 'needs a vector mask',
  'layer.vectorMask.enabled': 'needs a vector mask',
  'layer.vectorMask.linked': 'needs a vector mask',
  'layer.rasterize.vectorMask': 'needs a vector mask',
  'layer.rasterize.fillContent': 'needs a fill layer',
  'arrange.bringToFront': 'the layer is on top already',
  'arrange.bringForward': 'the layer is on top already',
  'text.replaceAllMissingFonts': 'no font is missing',
  'text.saveDefaultTypeStyles': 'keeps the style for new type',
  'select.findLayers': "the editor's: the Layers panel's search",
  'select.transformSelection': "the editor's: the transform box on the outline",
  'view.clearCanvasGuides': 'there are no guides',
  'view.lockSlices': 'locks the slices',
}

test('a row the menus run at once does something, or says here why not', { skip }, () => {
  const setups = {
    pixels: [],
    selection: [['select.rect', { x: 10, y: 10, width: 50, height: 30 }]],
    type: [['text.add', { text: 'fi 1st 1/2', x: 8, y: 40, fontSize: 20 }]],
    shape: [['shape.add', { kind: 'rectangle', frame: { x: 20, y: 10, width: 30, height: 20 }, fill: { rgb: '#3c8a4e' } }]],
    object: [['layer.objectLayers.convertToObjectLayer', {}]],
    mask: [['select.rect', { x: 10, y: 10, width: 20, height: 30 }], ['layer.layerMask.revealSelection', {}]],
    style: [['layer.layerStyle.dropShadow', {}]],
    vivid: [['edit.fill', { contents: 'color', color: { rgb: '#00c040' } }]],
  }
  const direct = [...new Map(PHOTO_MENUS.filter((row) => !isEllipsis(row.label) && !isHiddenInMenus(row) && engine.has(row.command)).map((row) => [row.command, engine.get(row.command)])).values()].filter(
    (command) => dialogFor({ id: command.id, title: command.title, asks: paramFields(command).length > 0 }) === null,
  )
  const disabled = new Map(Object.values(setups).map((steps) => [steps, disabledAfter(steps)]))
  const nothing = []
  for (const command of direct) {
    let enabled = false
    let changed = false
    for (const steps of Object.values(setups)) {
      if (disabled.get(steps).includes(command.id)) continue
      const doc = picture(steps)
      try {
        enabled = true
        const seen = () => doc.inspect() + Buffer.from(doc.render(0, 0, 1, 96, 64)).toString('base64')
        const before = seen()
        try {
          doc.execute(command.id, '{}')
        } catch {
          continue
        }
        if (seen() !== before) changed = true
      } finally {
        doc.free()
      }
      if (changed) break
    }
    if (enabled && !changed) nothing.push(command.id)
  }
  assert.ok(direct.length > 150, `looked at ${direct.length}`)
  assert.deepEqual(nothing.filter((id) => !CHANGES_NOTHING[id]).sort(), [], 'rows a person clicks in vain: give them a dialog, or leave them out (menus/hidden.ts)')
})

test('no row puts another document in place of the open one, whose next save would be lost', { skip }, () => {
  // A second document in the engine starts a history of its own, and is the one saved from then on.
  const shown = [...new Set(PHOTO_MENUS.filter((row) => !isHiddenInMenus(row) && engine.has(row.command)).map((row) => row.command))]
  const setups = [[], [['layer.objectLayers.convertToObjectLayer', {}]]]
  const disabled = new Map(setups.map((steps) => [steps, disabledAfter(steps)]))
  const swapped = []
  const elsewhere = []
  let ran = 0
  for (const id of shown) {
    const command = engine.get(id)
    const fields = paramFields(command)
    const starting = paramsOf(fields, initialValues(fields))
    // Every choice of every list: Calculations makes a document only for one of its results.
    const tries = [starting, ...fields.flatMap((field) => (field.kind === 'choice' && field.key === 'result' ? field.options.map((option) => ({ ...starting, [field.key]: option })) : []))]
    for (const params of tries) {
      for (const steps of setups) {
        if (disabled.get(steps).includes(id)) continue
        const doc = picture(steps)
        try {
          const before = JSON.parse(doc.inspect())
          const answer = JSON.parse(doc.execute(id, JSON.stringify(params)) || 'null')
          ran += 1
          // `document` is the open documents' index of the one the command worked on: 0 is the picture itself.
          if (!(answer?.document > 0) && JSON.parse(doc.inspect()).name === before.name) continue
          if (makesDocument(id, params)) elsewhere.push(id)
          else swapped.push(id)
        } catch {
          continue
        } finally {
          doc.free()
        }
      }
    }
  }
  assert.deepEqual([...new Set(swapped)], [])
  assert.deepEqual([...new Set(elsewhere)].sort(), ['image.calculations', 'image.duplicate'])
  assert.ok(ran > 200, `ran ${ran}`)
})

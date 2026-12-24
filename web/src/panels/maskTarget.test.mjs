// The mask target: when it applies, what it adds to a command, and the engine's list of the
// commands that follow it (read from the engine, so the editor's list cannot drift from it).
import { existsSync, readFileSync } from 'node:fs'
import test from 'node:test'
import assert from 'node:assert/strict'
import { disabledWithMaskTarget, maskAdded, maskedLayers, maskTargetApplies, maskTargeted, paintsLayer, usesUpSelection, withMaskTarget } from './maskTarget.ts'

const info = (layer, channels) => ({ activeLayer: 1, layers: [{ id: 1, hasMask: true, ...layer }], channels: { target: { kind: 'composite' }, quickMask: null, ...channels } })

test('applies only to a layer with a mask, on the composite, outside Quick Mask', () => {
  assert.equal(maskTargetApplies(true, info()), true)
  assert.equal(maskTargetApplies(false, info()), false)
  assert.equal(maskTargetApplies(true, info({ hasMask: false })), false)
  assert.equal(maskTargetApplies(true, info({}, { target: { kind: 'alpha', index: 0 } })), false, 'an alpha channel keeps its target')
  assert.equal(maskTargetApplies(true, info({}, { quickMask: { hidden: false } })), false, 'Quick Mask keeps its target')
  assert.equal(maskTargetApplies(true, null), false)
})

test("an adjustment or fill layer targets its mask by itself; the person's pick for a layer wins, and only for that layer", () => {
  assert.equal(maskTargeted(null, info({ kind: 'Pixel' })), false)
  assert.equal(maskTargeted(null, info({ kind: 'Adjustment' })), true)
  assert.equal(maskTargeted(null, info({ kind: 'Fill' })), true)
  assert.equal(maskTargeted({ layer: 1, mask: false }, info({ kind: 'Adjustment' })), false)
  assert.equal(maskTargeted({ layer: 1, mask: true }, info({ kind: 'Pixel' })), true)
  assert.equal(maskTargeted({ layer: 2, mask: true }, info({ kind: 'Pixel' })), false)
  assert.equal(maskTargeted({ layer: 1, mask: true }, null), false)
})

test('a mask counts as just added when the active layer had none before', () => {
  const before = maskedLayers(info({ hasMask: false }))
  assert.equal(maskAdded(before, info()), 1)
  assert.equal(maskAdded(before, info({ hasMask: false })), null)
  assert.equal(maskAdded(maskedLayers(info()), info()), null, 'it had one')
  assert.equal(maskAdded(new Map(), info()), null, 'a new layer: its kind says what it targets')
})

test('the selection is used up by what makes a mask of it, and by nothing else', () => {
  for (const id of ['layer.layerMask.revealSelection', 'layer.layerMask.hideSelection', 'layer.newAdjustmentLayer.curves', 'layer.newFillLayer.solidColor', 'gradient.fill.add', 'gradient.presets.apply', 'pattern.presets.apply']) assert.equal(usesUpSelection(id, {}), true, id)
  for (const id of ['layer.layerMask.revealAll', 'layer.layerMask.delete', 'image.adjustments.curves', 'edit.fill', 'layer.setAdjustment', 'paint.gradient', 'gradient.fill.set']) assert.equal(usesUpSelection(id, {}), false, id)
  assert.equal(usesUpSelection('layer.layerMask.revealSelection', { region: 'all' }), false, 'a region of its own')
})

test("paint lands on the layer's pixels unless its mask, an alpha channel or the Quick Mask takes it", () => {
  assert.equal(paintsLayer(info(), false), true)
  assert.equal(paintsLayer(info(), true), false)
  assert.equal(paintsLayer(info({}, { target: { kind: 'alpha', index: 0 } }), false), false)
  assert.equal(paintsLayer(info({}, { quickMask: { hidden: false } }), false), false)
})

test('aims only the commands that follow the target, and never over a named target', () => {
  const follows = new Set(['paint.stroke', 'image.adjustments.invert'])
  assert.deepEqual(withMaskTarget('image.adjustments.invert', {}, follows, true), { target: 'mask' })
  assert.deepEqual(withMaskTarget('layer.new.layer', {}, follows, true), {})
  assert.deepEqual(withMaskTarget('paint.stroke', { target: 'pixels' }, follows, true), { target: 'pixels' })
  assert.deepEqual(withMaskTarget('paint.stroke', { size: 3 }, follows, false), { size: 3 })
})

test('swaps the engine\'s own states of the aimed commands for their states aimed at the mask', () => {
  assert.deepEqual(disabledWithMaskTarget(['image.adjustments.invert', 'layer.delete'], { follows: ['image.adjustments.invert', 'edit.fill'], disabled: ['edit.fill'] }).sort(), ['edit.fill', 'layer.delete'])
})

const engineDir = new URL('../../public/engine/', import.meta.url)
const built = existsSync(new URL('kition_photo_kit_bg.wasm', engineDir))

test("the engine names the commands that follow the target, pastes and filters included", { skip: built ? false : 'the web engine is not built' }, async () => {
  const sdk = await import(new URL('kition_photo_kit.js', engineDir).href)
  sdk.initSync({ module: readFileSync(new URL('kition_photo_kit_bg.wasm', engineDir)) })
  const doc = sdk.PhotoDocument.create('Untitled', 16, 16)
  const { follows } = JSON.parse(doc.maskTargetCommands())
  for (const id of ['paint.stroke', 'paint.bucket', 'edit.fill', 'edit.paste', 'edit.pasteSpecial.pasteInPlace', 'paint.gradient', 'filter.blur.gaussianBlur', 'image.adjustments.invert']) assert.ok(follows.includes(id), id)
  assert.ok(!follows.includes('layer.new.layer'))
})

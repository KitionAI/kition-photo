// Layer rows by hand: node tests/layer-rows.mjs [chromium|webkit]
// The Layer menu's row hides the chosen layer and then shows it again; the chain between a layer's
// picture and its mask links and unlinks them; an effect's row opens Layer Style at that effect; and Bevel & Emboss
// shows its contour's and texture's settings only while it has one, at the values the engine uses.
// A solid fill's picture opens the Color Picker, and the layer follows it.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, step, until, details, shot, settle, tool, drag, seen } = hand
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const id = (name) => kit.getByTestId(name)
const state = async () => {
  const now = await details()
  const active = now.layers.find((layer) => layer.id === now.activeLayer)
  return { active: now.activeLayer, steps: now.history.length, last: now.history.at(-1), area: active?.area ? [active.area.x, active.area.y, active.area.width, active.area.height] : null }
}
const asAgent = (command, params) => page.evaluate(([name, values]) => window.devHost.connection().ai.run([{ command: name, params: values }], false), [command, params])
const asEditor = (command, params) => page.evaluate(([name, values]) => window.devHost.connection().ai.run([{ command: name, params: values }], false, { origin: 'system' }), [command, params]).then((answer) => answer.completed?.[0]?.result)
const dialog = 'photo-layer-style'
const chosen = async (row) => (await id(`${dialog}-row-${row}`).getAttribute('aria-selected')) === 'true'
const shown = (field) => id(`${dialog}-field-${field}`).count()
const number = (field) => id(`${dialog}-field-${field}`).locator('input:not([type=range]), [role=spinbutton]').first().evaluate((node) => Number.parseFloat(node.value ?? node.getAttribute('aria-valuenow') ?? node.textContent))
const close = async (how) => {
  await id(`${dialog}-${how}`).click()
  await id(dialog).waitFor({ state: 'detached' })
  await settle()
}

try {
  // A plate that is not the whole picture, with a mask from a selection inside it.
  const added = (await asAgent('layer.add', { kind: 'raster', name: 'Plate' })).completed[0].result.id
  await asAgent('edit.fill', { id: added, region: { frame: { x: 200, y: 200, width: 400, height: 300 } }, fill: { color: { rgb: '#3070c0' } } })
  await id('photo-layers-rows').getByText('Plate', { exact: true }).click()
  await settle()
  const plate = (await details()).activeLayer
  await tool('RectMarquee')
  await drag([300, 250], [500, 450])
  await id('photo-layers-mask').click()
  await settle()

  // ---------------------------------------------------------------- the chain
  const chain = id(`photo-layer-chain-${plate}`)
  const linked = async () => (await chain.getAttribute('data-linked')) === 'true'
  const before = await state()
  step('a new mask is linked to its layer', await until(linked), say(await chain.getAttribute('data-linked')))
  await chain.click()
  const loose = await until(async () => !(await linked()))
  const unlinked = await state()
  step('a click on the chain unlinks them, in one step, and the layer stays active', loose && unlinked.steps === before.steps + 1 && unlinked.active === plate, say(before, unlinked))
  await shot('chain')
  await chain.click()
  step('another click links them again', await until(linked), say(await state()))
  await chain.dblclick()
  await page.waitForTimeout(400)
  step('two clicks on the chain are two clicks: no dialog opens', (await id(dialog).count()) === 0 && (await linked()))

  // ---------------------------------------------------------------- hidden and shown again
  const visible = async () => (await details()).layers.find((layer) => layer.id === plate).hidden !== true
  /** The Layer menu's row: which of the two it is. */
  const offered = async () => ((await id('photo-cmd-layer.hideLayers').count()) ? 'hide' : (await id('photo-cmd-layer.showLayers').count()) ? 'show' : 'neither')
  await id('photo-menu-Layer').click()
  step('the Layer menu hides a layer that shows', (await visible()) && (await offered()) === 'hide')
  await id('photo-cmd-layer.hideLayers').click()
  const hid = await until(async () => !(await visible()))
  await settle()
  await id('photo-menu-Layer').click()
  step('and the same row then shows it again', hid && (await offered()) === 'show', say(hid, await offered()))
  await id('photo-cmd-layer.showLayers').click()
  step('which it does', await until(visible))
  await settle()

  // ---------------------------------------------------------------- the effect rows
  await asEditor('layer.layerStyle.stroke', { layer: plate, width: 6 })
  await asEditor('layer.layerStyle.bevelEmboss', { layer: plate })
  await settle()
  const other = (await details()).layers.find((layer) => layer.id !== plate && layer.kind !== 'group')
  await id(`photo-layer-${other.id}`).click()
  await until(async () => (await state()).active === other.id)
  const row = (name) => kit.locator('.photo-effect').filter({ hasText: name })
  await row('Stroke').click()
  step("a click on an effect's row chooses its layer", await until(async () => (await state()).active === plate), say(await state()))
  await row('Stroke').dblclick()
  step('a double click opens Layer Style at that effect', (await until(async () => (await id(dialog).count()) === 1, 40)) && (await chosen('stroke')))
  await close('cancel')
  const eye = row('Stroke').locator('.photo-effect-eye button')
  const off = async () => (await row('Stroke').getAttribute('data-off')) === 'true'
  await eye.dblclick()
  await page.waitForTimeout(400)
  step("two quick clicks on an effect's eye open nothing", (await id(dialog).count()) === 0)
  const was = await off()
  await eye.click()
  const turned = await until(async () => (await off()) !== was)
  await eye.click()
  step('each click on it switches the effect', turned && (await until(async () => (await off()) === was)))

  // ---------------------------------------------------------------- Bevel & Emboss
  await row('Bevel').dblclick()
  await until(async () => (await id(dialog).count()) === 1, 40)
  step('Bevel & Emboss without a contour or a texture shows no settings of theirs', (await chosen('bevelEmboss')) && (await shown('contourRange')) === 0 && (await shown('textureScale')) === 0 && (await shown('textureDepth')) === 0)
  await id(`${dialog}-field-contour`).click()
  await until(async () => (await shown('contourRange')) === 1)
  const range = await number('contourRange')
  step("switching the contour on shows its range at the engine's 50 %", near([range], [50], 0.5), say(range))
  await shot('bevel')
  await close('ok')
  const style = await asEditor('layer.layerStyle.get', { layer: plate })
  const bevel = style?.items?.find((item) => item.kind === 'bevelEmboss')?.params
  step('and that is the range the layer has after OK', bevel?.contour === true && near([bevel?.contourRange], [0.5], 0.005), say(bevel))

  // ---------------------------------------------------------------- what a fill or an adjustment is made of
  const seenAt = () => seen(700, 650)
  const shows = (color) => until(async () => near(await seenAt(), color, 4), 60)
  const fill = (await asEditor('layer.newFillLayer.solidColor', { color: { rgb: '#C08020' } })).layer
  await settle()
  step('a solid fill layer covers the picture', await shows([192, 128, 32]), say(await seenAt()))
  const stepsBefore = (await state()).steps
  await id(`photo-layer-thumb-${fill}`).dblclick()
  await id('photo-color-dialog').waitFor()
  await id('photo-color-dialog-hex').fill('40a060')
  await page.keyboard.press('Tab')
  step("a double click on its picture opens the Color Picker, and the layer follows it", (await shows([64, 160, 96])) && (await id(dialog).count()) === 0, say(await seenAt()))
  await id('photo-color-dialog-hex').fill('3050c0')
  await page.keyboard.press('Tab')
  await shows([48, 80, 192])
  await id('photo-color-dialog-ok').click()
  await id('photo-color-dialog').waitFor({ state: 'detached' })
  await settle()
  step('the picker is one step', (await state()).steps === stepsBefore + 1 && (await shows([48, 80, 192])), say(stepsBefore, await state()))
  const chip = id('photo-props-solid-fill')
  step('Properties shows its colour', (await chip.inputValue()) === '#3050c0', say(await chip.inputValue()))
  await chip.click()
  await id('photo-color-dialog').waitFor()
  await id('photo-color-dialog-hex').fill('c08020')
  await page.keyboard.press('Tab')
  step('and changes it there too', await shows([192, 128, 32]), say(await seenAt()))
  await id('photo-color-dialog-cancel').click()
  step('Cancel puts back the colour it had', await shows([48, 80, 192]), say(await seenAt()))
  const inverted = (await asEditor('layer.newAdjustmentLayer.invert', {})).layer
  await settle()
  await kit.getByRole('tab', { name: 'Adjustments', exact: true }).click()
  await id(`photo-layer-thumb-${inverted}`).dblclick()
  step("a double click on an adjustment's picture brings its Properties forward", (await until(async () => (await kit.getByRole('tab', { name: 'Properties', exact: true }).getAttribute('aria-selected')) === 'true', 40)) && (await id(dialog).count()) === 0)
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

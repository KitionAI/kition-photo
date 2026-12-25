// Menu rows a person used to click in vain, by hand: node tests/menu-rows.mjs [chromium|webkit]
// Select › Transform Selection puts the transform box on the outline and changes no pixel; Edit ›
// Smart Scale asks for the size, previews it, and OK is one step; Image › Duplicate… gives the host
// the copy as a file of its own (the development host opens what it is given).
import { openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { kit, page, run, step, until, details, seen, drag, press, release, shot, settle, tool } = hand
const id = (name) => kit.getByTestId(name)
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const state = async () => {
  const now = await details()
  return { area: now.hasSelection ? now.selectionArea : null, steps: now.history.length, last: now.history.at(-1), layer: now.layers.find((layer) => layer.id === now.activeLayer)?.area }
}
// An outline made larger has a soft edge a pixel or two wide, which its extent takes in.
const near = (area, box, slack = 5) => area && [area.x ?? area[0], area.y ?? area[1], area.width ?? area[2], area.height ?? area[3]].every((value, at) => Math.abs(value - box[at]) <= slack)
const menu = async (top, command) => {
  await id(`photo-menu-${top}`).click()
  await id(`photo-cmd-${command}`).click()
}

try {
  // ---------------------------------------------------------------- Transform Selection
  await hand.run('layer.add', { kind: 'raster', name: 'Plate' })
  await id('photo-layers-rows').getByText('Plate').click()
  await tool('RectMarquee')
  await drag([200, 200], [600, 500])
  await page.keyboard.press('Alt+Backspace')
  await page.keyboard.press('ControlOrMeta+d')
  await settle()
  await drag([300, 260], [500, 400])
  const drawn = { ...(await state()), pixel: await seen(400, 330) }
  step('a selection is drawn', near(drawn.area, [300, 260, 200, 140]), say(drawn))
  await menu('Select', 'select.transformSelection')
  step('Transform Selection opens the transform bar', await until(async () => (await id('photo-transform-commit').count()) === 1), '')
  await shot('transform-selection')
  // Shift frees the corner, which would keep the outline's proportions by itself.
  await press([500, 400], [600, 480], { keys: ['Shift'] })
  await settle()
  const during = await state()
  await release(['Shift'])
  await page.keyboard.press('Enter')
  await settle()
  const grown = { ...(await state()), pixel: await seen(400, 450) }
  step('a dragged corner makes the outline larger', near(grown.area, [300, 260, 300, 220]), say(during, grown))
  step('in one step, and no pixel changes', grown.steps === drawn.steps + 1 && say(grown.layer) === say(drawn.layer) && say(grown.pixel) === say(drawn.pixel), say(drawn, grown))
  await menu('Select', 'select.transformSelection')
  await drag([450, 370], [550, 400])
  await page.keyboard.press('Escape')
  await settle()
  const kept = await state()
  step('Escape leaves the outline as it was, and no step', near(kept.area, [300, 260, 300, 220]) && kept.steps === grown.steps, say(kept))
  await menu('Select', 'select.transformSelection')
  await id('photo-transform-commit').waitFor()
  const title = await id('photo-options-tool').textContent()
  await id('photo-options-bar').getByRole('button', { name: 'Switch between Free Transform and Warp' }).click()
  await press([300, 260], [260, 220])
  await release()
  await page.keyboard.press('Enter')
  await settle()
  const bent = await state()
  step('its Warp bends the outline, and no pixel of the layer', title === 'Transform Selection' && bent.steps === grown.steps + 1 && bent.area.x < 285 && bent.area.y < 245 && say(bent.layer) === say(drawn.layer), say(title, bent))
  await page.keyboard.press('ControlOrMeta+z')
  await settle()
  await page.keyboard.press('ControlOrMeta+z')
  await settle()
  step('Undo gives the first outline back', near((await state()).area, [300, 260, 200, 140]), say(await state()))
  await page.keyboard.press('ControlOrMeta+d')
  await settle()

  // ---------------------------------------------------------------- Smart Scale
  await id('photo-layers-rows').getByText('Plate').click()
  const whole = await state()
  await menu('Edit', 'edit.smartScale')
  await id('photo-dialog').waitFor()
  await shot('smart-scale')
  const width = id('photo-dialog-param-scaleX').locator('input:not([type=range]), [role=spinbutton], button').first()
  await width.click()
  await page.keyboard.press('ControlOrMeta+a')
  await page.keyboard.type('50')
  await page.keyboard.press('Tab')
  step('Smart Scale previews the new width on the canvas', await until(async () => near((await state()).layer, [200, 200, 200, 300]), 60), say(await state()))
  await id('photo-dialog-ok').click()
  await id('photo-dialog').waitFor({ state: 'detached' })
  await settle()
  const scaled = await state()
  step('and OK keeps it in one step', near(scaled.layer, [200, 200, 200, 300]) && scaled.steps === whole.steps + 1, say(whole, scaled))

  // ---------------------------------------------------------------- Apply Image
  const red = (await page.evaluate(() => window.devHost.connection().ai.run([{ command: 'layer.add', params: { kind: 'raster', name: 'Red' } }], false))).completed[0].result.id
  await page.evaluate((layer) => window.devHost.connection().ai.run([{ command: 'edit.fill', params: { id: layer, region: { frame: { x: 0, y: 0, width: 1200, height: 800 } }, fill: { color: { rgb: '#C02040' } } } }], false), red)
  await id('photo-layers-rows').getByText('Plate', { exact: true }).click()
  await settle()
  const pick = (key, label) => id(`photo-dialog-param-${key}`).selectOption({ label })
  const over = await state()
  await menu('Image', 'image.applyImage')
  await id('photo-dialog').waitFor()
  const channels = async () => (await id('photo-dialog-param-sourceChannel').locator('option').allTextContents()).join()
  const merged = await channels()
  await pick('sourceLayer', 'Red')
  step("Apply Image offers the document's layers, and a layer's transparency with its channels", !merged.includes('Transparency') && (await channels()).includes('Transparency') && (await id('photo-dialog-param-maskLayer').count()) === 0, say(merged, await channels()))
  await pick('sourceChannel', 'Green')
  await pick('blending', 'Normal')
  await id('photo-dialog-ok').click()
  await id('photo-dialog').waitFor({ state: 'detached' })
  await settle()
  const applied = await state()
  const plateNow = (await run('file.sampleColor', { x: 250, y: 300, size: 'point', sampleLayer: 'current' })).completed[0].result.slice(0, 3).map((value) => Math.round(value * 255))
  step("OK puts that layer's channel into the active layer, in one step", plateNow.every((value) => Math.abs(value - 32) <= 2) && applied.steps === over.steps + 1, say(plateNow, over.steps, applied.steps, applied.last))

  // ---------------------------------------------------------------- Duplicate
  const names = async () => (await details()).layers.map((item) => item.name).join()
  const original = await names()
  const status = () => page.locator('#status').textContent()
  await menu('Image', 'image.duplicate')
  await id('photo-dialog').waitFor()
  const offered = await id('photo-dialog-param-name').inputValue()
  await id('photo-dialog-ok').click()
  const opened = await until(async () => /^Sample copy\.psd open in /.test((await status()) ?? ''), 120)
  await settle()
  step("Duplicate offers the picture's name as a copy, and the host gets it with every layer", opened && offered === 'Sample copy' && (await names()) === original, say(offered, await status(), await names(), original))
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

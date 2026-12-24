// Select › Color Range by hand: node tests/color-range.mjs [chromium|webkit]
// The eyedroppers pick on the canvas and on the dialog's picture, Shift adds and Alt subtracts; the
// selection follows every setting on the canvas, also through a matte, and OK leaves one step.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, workspace, step, until, details, seen, at, shot, settle, tool } = hand
// The dialog's backdrop dims the canvas a little, so a colour there is known by which part of it leads.
const isRed = ([r, g, b]) => r > 120 && r > g * 3 && r > b * 3
const isGreen = ([r, g, b]) => g > 90 && g > r * 2 && g > b * 1.5
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const history = async () => (await details()).history.length
const id = (name) => kit.getByTestId(name)
/** The selection's bounds as the engine has them, or null. */
const selection = async () => {
  const { hasSelection, selectionArea } = await details()
  return hasSelection ? selectionArea : null
}
const invoke = async () => {
  await id('photo-menu-Select').click()
  await id('photo-cmd-select.colorRange').click()
  await id('photo-dialog').waitFor()
}
const mouse = async (x, y, { keys = [] } = {}) => {
  const p = await at(x, y)
  for (const key of keys) await page.keyboard.down(key)
  await page.mouse.move(p.x, p.y)
  await page.mouse.down()
  await page.waitForTimeout(40)
  await page.mouse.up()
  for (const key of keys) await page.keyboard.up(key)
  await settle()
}
/** The colour at a fraction of the dialog's picture. */
const pictured = async (fx, fy) => {
  const box = await id('photo-dialog-picture').boundingBox()
  const shotOf = await page.screenshot({ clip: { x: Math.round(box.x + box.width * fx), y: Math.round(box.y + box.height * fy), width: 1, height: 1 } })
  return page.evaluate(async (bytes) => {
    const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${bytes}`)).blob())
    const context = new OffscreenCanvas(1, 1).getContext('2d')
    context.drawImage(image, 0, 0)
    return [...context.getImageData(0, 0, 1, 1).data.slice(0, 3)]
  }, shotOf.toString('base64'))
}

try {
  // Three bands to pick from: red, green and blue, each 400 wide, on a layer over everything.
  const asAgent = (command, params) => page.evaluate(([name, values]) => window.devHost.connection().ai.run([{ command: name, params: values }], false), [command, params])
  const bands = (await asAgent('layer.add', { kind: 'raster', name: 'Bands' })).completed[0].result.id
  for (const [index, rgb] of ['#d02020', '#20a040', '#2040d0'].entries()) {
    await asAgent('edit.fill', { id: bands, region: { frame: { x: index * 400, y: 0, width: 400, height: 800 } }, fill: { color: { rgb } } })
  }
  await settle()
  await tool('Brush')
  const start = await history()

  // ---------------------------------------------------------------- the eyedroppers on the canvas
  await invoke()
  await shot('color-range-open')
  await mouse(600, 760)
  const green = await until(async () => near(await pictured(0.5, 0.5), [255, 255, 255], 6) && near(await pictured(0.17, 0.5), [0, 0, 0], 6), 30)
  step('a press on the canvas picks its colour, and the picture shows what it selects', green, say(await pictured(0.17, 0.5), await pictured(0.5, 0.5), await pictured(0.83, 0.5)))
  step('the tool under the dialog paints nothing', (await history()) === start + 1 && isGreen(await seen(700, 740)), say(await history(), start, await seen(700, 740)))
  await page.keyboard.down('Shift')
  const mark = await at(200, 400)
  await page.mouse.move(mark.x - 5, mark.y)
  await page.mouse.move(mark.x, mark.y)
  const sign = await until(async () => (await id('photo-color-range-sign').innerText()) === '+', 10)
  await page.keyboard.up('Shift')
  step('a sign by the cursor says what a press does', sign && (await until(async () => (await id('photo-color-range-sign').count()) === 0, 10)))
  await mouse(200, 400, { keys: ['Shift'] })
  const both = await until(async () => near(await pictured(0.17, 0.5), [255, 255, 255], 6), 30)
  step('Shift adds a colour to the sample', both && near(await pictured(0.5, 0.5), [255, 255, 255], 6) && near(await pictured(0.83, 0.5), [0, 0, 0], 6), await id('photo-dialog-samples').innerText())
  await mouse(600, 760, { keys: ['Alt'] })
  const taken = await until(async () => (await pictured(0.5, 0.5))[0] < 245, 30)
  step('Alt takes a colour away, a little with each press', taken && near(await pictured(0.17, 0.5), [255, 255, 255], 2), `${await id('photo-dialog-samples').innerText()} ${say(await pictured(0.17, 0.5), await pictured(0.5, 0.5))}`)

  // ---------------------------------------------------------------- the canvas shows it
  await id('photo-dialog-matte').selectOption('blackMatte').catch(async () => {
    await id('photo-dialog-matte').click()
    await kit.getByRole('option', { name: 'Black Matte' }).click()
  })
  const black = await until(async () => near(await seen(1120, 300), [0, 0, 0], 6), 30)
  step('a matte covers what is not selected', black && isRed(await seen(200, 300)), say(await seen(200, 300), await seen(1120, 300)))
  await shot('color-range-matte')

  // ---------------------------------------------------------------- the picture picks too
  await id('photo-dialog-view-image').click()
  const image = await until(async () => near(await pictured(0.83, 0.5), [32, 64, 208], 14), 30)
  const box = await id('photo-dialog-picture').boundingBox()
  await page.mouse.click(box.x + box.width * 0.83, box.y + box.height * 0.5)
  await id('photo-dialog-view-selection').click()
  const blue = await until(async () => near(await pictured(0.83, 0.5), [255, 255, 255], 6) && near(await pictured(0.17, 0.5), [0, 0, 0], 6), 30)
  step('a press on the picture of the image starts the sample again there', image && blue, `${await id('photo-dialog-samples').innerText()}`)
  await id('photo-dialog-invert').click()
  step('Invert turns it round', await until(async () => near(await pictured(0.83, 0.5), [0, 0, 0], 6) && near(await pictured(0.17, 0.5), [255, 255, 255], 6), 30))
  await id('photo-dialog-invert').click()

  // ---------------------------------------------------------------- OK, Cancel
  await until(async () => near(await pictured(0.83, 0.5), [255, 255, 255], 6), 30)
  await id('photo-dialog-ok').click()
  await id('photo-dialog').waitFor({ state: 'detached' })
  await settle()
  const chosen = await selection()
  step('OK leaves the selection as one history step', (await history()) === start + 1 && chosen?.x === 800 && chosen.width === 400, say(await history(), chosen))
  step('and nothing of the dialog on the canvas', (await id('photo-selection-matte').count()) === 0 && isRed(await seen(200, 300)))

  await invoke()
  await id('photo-dialog-select').selectOption('reds').catch(async () => {
    await id('photo-dialog-select').click()
    await kit.getByRole('option', { name: 'Reds' }).click()
  })
  step('a hue family selects without a sample', (await until(async () => (await pictured(0.17, 0.5))[0] > 120 && near(await pictured(0.83, 0.5), [0, 0, 0], 6), 30)) && (await id('photo-dialog-dropper-add').isDisabled()), say(await pictured(0.17, 0.5), await pictured(0.83, 0.5)))
  await page.keyboard.press('Escape')
  await id('photo-dialog').waitFor({ state: 'detached' })
  await settle()
  step('Cancel puts back the selection there was', (await history()) === start + 1 && say(await selection()) === say(chosen), say(await history(), await selection()))
  await workspace.focus()
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

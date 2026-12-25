// The adjustments with settings of their own shape, by hand: node tests/adjustment-dialogs.mjs [chromium|webkit]
// Channel Mixer, Gradient Map and Selective Color open the settings the Properties panel has:
// each output channel's mix, the gradient with its stops, and every colour range at once; the
// canvas previews them and follows a slider's drag, Cancel leaves the picture, and OK is one step.
import { openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { kit, page, run, step, until, details, seen, shot, settle, view } = hand
const id = (name) => kit.getByTestId(name)
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const near = (a, b, slack = 4) => a.every((value, at) => Math.abs(value - b[at]) <= slack)
const steps = async () => (await details()).history.length
// A corner no dialog covers.
const pixel = () => seen(60, 740)
const shows = (color) => until(async () => near(await pixel(), color), 60)
const adjust = async (kind) => {
  await id('photo-menu-Image').click()
  await kit.locator('[data-kit-ui-id="menu:Image/Adjustments"]').first().hover()
  await id(`photo-cmd-image.adjustments.${kind}`).click()
  await id('photo-dialog').waitFor()
}
/** Types a number into a setting's field. */
const type = async (field, value) => {
  await id(`photo-adjustment-${field}`).locator('input:not([type=range]), [role=spinbutton], button').first().click()
  await page.keyboard.press('ControlOrMeta+a')
  await page.keyboard.type(String(value))
  await page.keyboard.press('Tab')
}
const close = async (how) => {
  await id(`photo-dialog-${how}`).click()
  await id('photo-dialog').waitFor({ state: 'detached' })
  await settle()
}

try {
  // An orange picture (192, 128, 32).
  const orange = [192, 128, 32]
  await run('layer.add', { kind: 'raster', name: 'Plate' })
  await id('photo-layers-rows').getByText('Plate', { exact: true }).click()
  await run('edit.fill', { contents: 'color', color: { rgb: '#C08020' } })
  step('the picture is orange', await shows(orange), say(await pixel()))
  const before = await steps()

  // ---------------------------------------------------------------- Channel Mixer
  await adjust('channelMixer')
  await type('red-0', 0)
  await type('red-1', 100)
  step('Channel Mixer previews the red channel made of the green one, as bright as OK leaves it', await shows([128, 128, 32]), say(await pixel()))
  await id('photo-adjustment-output').selectOption({ label: 'Blue' })
  await type('blue-0', 100)
  step('and each output channel keeps its own mix', await shows([128, 128, 224]), say(await pixel()))
  await shot('channel-mixer')
  // The preview is looked at close up: the wheel and the zoom keys are the canvas's while the dialog is open.
  const fitted = await view()
  await page.mouse.move(fitted.box.x + 80, fitted.box.y + fitted.box.height - 80)
  await page.keyboard.down('Alt')
  await page.mouse.wheel(0, -240)
  await page.keyboard.up('Alt')
  const closer = await until(async () => (await view()).zoom > fitted.zoom * 1.1, 30)
  const zoomed = await view()
  await page.mouse.wheel(0, 120)
  const panned = await until(async () => Math.abs((await view()).y - zoomed.y) > 5, 30)
  step('with the dialog open, Alt and the wheel zoom the canvas and the wheel scrolls it', closer && panned && (await id('photo-dialog').count()) === 1, say(fitted.zoom, zoomed.zoom, zoomed.y, (await view()).y))
  await page.keyboard.press('ControlOrMeta+1')
  const real = await until(async () => (await view()).zoom === 1, 30)
  await page.keyboard.press('ControlOrMeta+0')
  step('and Cmd+1 and Cmd+0 show it at 100 % and whole', real && (await until(async () => Math.abs((await view()).zoom - fitted.zoom) < 0.01, 30)), say((await view()).zoom, fitted.zoom))
  await close('cancel')
  step('Cancel leaves the picture and the history as they were', (await shows(orange)) && (await steps()) === before, say(await pixel(), await steps(), before))

  // ---------------------------------------------------------------- Gradient Map
  await page.keyboard.press('d')
  await adjust('gradientMap')
  // Black to white: the picture's lightness, in gray.
  step('Gradient Map starts from the foreground to the background colour', await shows([136, 136, 136]), say(await pixel()))
  await id('photo-adjustment-preset').selectOption({ label: 'Violet, Orange' })
  const tinted = [155, 71, 41]
  step('a preset maps the picture to its colours', await shows(tinted), say(await pixel()))
  await id('photo-adjustment-gradient').click()
  step('its gradient opens in the gradient editor', await until(async () => (await id('photo-gradient-editor').count()) === 1, 40))
  await shot('gradient-map')
  await id('photo-gradient-editor-cancel').click()
  step('and Cancel there keeps the preset', await shows(tinted), say(await pixel(), tinted))
  // A stop added on the bar takes the colour that is there, so the picture stays as it is.
  await id('photo-adjustment-gradient').click()
  await id('photo-gradient-editor').waitFor()
  const bar = await id('photo-gradient-editor-colors').boundingBox()
  await page.mouse.click(bar.x + bar.width * 0.53, bar.y + bar.height / 2)
  await until(async () => (await kit.locator('[data-testid^="photo-gradient-editor-color-"]').count()) === 3)
  await id('photo-gradient-editor-ok').click()
  await until(async () => (await id('photo-gradient-editor').count()) === 0)
  await id('photo-adjustment-gradient').click()
  await id('photo-gradient-editor').waitFor()
  const stops = await kit.locator('[data-testid^="photo-gradient-editor-color-"]').count()
  await id('photo-gradient-editor-cancel').click()
  step("a stop added there is one of the adjustment's", stops === 3 && (await shows(tinted)), say(stops, await pixel()))
  await close('ok')
  step('OK is one step', (await steps()) === before + 1 && (await shows(tinted)), say(await steps(), before))
  await page.keyboard.press('ControlOrMeta+z')
  await shows(orange)

  // ---------------------------------------------------------------- Selective Color
  await adjust('selectiveColor')
  await id('photo-adjustment-colors').selectOption({ label: 'Yellows' })
  await type('yellows-0', 100)
  const less = await until(async () => (await pixel())[0] < 185, 60)
  const cyan = await pixel()
  await id('photo-adjustment-colors').selectOption({ label: 'Reds' })
  await type('reds-1', 100)
  const both = await until(async () => { const [r, g] = await pixel(); return Math.abs(r - cyan[0]) <= 4 && g < cyan[1] - 5 }, 60)
  step('Selective Color changes two colour ranges in one go', less && both, say(orange, cyan, await pixel()))
  await shot('selective-color')
  await close('ok')
  step('in one step', (await steps()) === before + 1, say(await steps(), before))
  await page.keyboard.press('ControlOrMeta+z')
  await shows(orange)

  // ---------------------------------------------------------------- a slider's drag
  const drag = async (field) => {
    const track = await id(`${field}-track`).boundingBox()
    const at = (part) => page.mouse.move(track.x + track.width * part, track.y + track.height / 2, { steps: 4 })
    await at(0.5)
    await page.mouse.down()
    return at
  }
  const { revision } = await hand.inspect()
  await adjust('brightnessContrast')
  const to = await drag('photo-dialog-brightness')
  await to(0.7)
  const lighter = await until(async () => (await pixel())[1] > orange[1] + 10, 60)
  const light = await pixel()
  await to(0.9)
  const lightest = await until(async () => (await pixel())[1] > light[1] + 10, 60)
  await to(0.3)
  const darker = await until(async () => (await pixel())[1] < orange[1] - 10, 60)
  step('the canvas follows a slider while it is dragged', lighter && lightest && darker, say(orange, light, await pixel()))
  step('and nothing has run: no step, no change to the picture', (await steps()) === before && (await hand.inspect()).revision === revision, say(await steps(), before))
  await page.mouse.up()
  await settle()
  const dark = await pixel()
  await shot('slider-drag')
  await close('cancel')
  step('Cancel shows the picture as it was', (await shows(orange)) && (await steps()) === before && (await hand.inspect()).revision === revision, say(await pixel(), await steps(), before))
  await adjust('brightnessContrast')
  await (await drag('photo-dialog-brightness'))(0.3)
  await page.mouse.up()
  // OK straight after the release, before the canvas has come to rest.
  await close('ok')
  step('OK right after a drag leaves the value it ended at, in one step', (await shows(dark)) && (await steps()) === before + 1, say(await pixel(), dark, await steps(), before))
  await page.keyboard.press('ControlOrMeta+z')
  await shows(orange)

  // ---------------------------------------------------------------- a colour field's picker
  const choose = async (field, hex) => {
    await id(field).click()
    await id('photo-color-dialog').waitFor()
    await id('photo-color-dialog-hex').fill(hex)
    await page.keyboard.press('Tab')
  }
  const leave = async (how) => {
    await id(`photo-color-dialog-${how}`).click()
    await id('photo-color-dialog').waitFor({ state: 'detached' })
  }
  await id('photo-menu-Layer').click()
  await kit.locator('[data-kit-ui-id="menu:Layer/New Fill Layer"]').first().hover()
  await id('photo-cmd-layer.newFillLayer.solidColor').click()
  await id('photo-dialog').waitFor()
  await until(async () => !near(await pixel(), orange), 40)
  const first = await pixel()
  await choose('photo-dialog-param-color', '40a060')
  step('the canvas shows a colour while it is being picked', await shows([64, 160, 96]), say(await pixel()))
  await shot('colour-field')
  await leave('cancel')
  step('and Cancel in the picker puts back the one before', await shows(first), say(await pixel(), first))
  await choose('photo-dialog-param-color', '40a060')
  await leave('ok')
  await close('ok')
  step('the fill layer is one step', (await shows([64, 160, 96])) && (await steps()) === before + 1, say(await pixel(), await steps(), before))
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

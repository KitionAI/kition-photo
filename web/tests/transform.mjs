// Free Transform by hand: node tests/transform.mjs [chromium|webkit]
// The box's numbers (W and H linked, the reference point), perspective, Undo inside the box, the
// right-click menu, and Warp: a grid dragged by its points, split and evened out, and the preset
// styles. What the layer became is read from the colours on the screen and from the document.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, workspace, step, until, details, seen, press, release, drag, hover, click, at, tool, shot, settle } = hand
const primary = (await page.evaluate(() => navigator.platform)).startsWith('Mac') ? 'Meta' : 'Control'
const TEAL = [42, 157, 143]
const teal = (rgb) => near(rgb, TEAL, 12)
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const history = async () => (await details()).history.length
const barTool = () => kit.getByTestId('photo-options-tool').getAttribute('data-tool')
const field = async (name) => Number(await kit.getByTestId(`photo-transform-${name}`).locator('input').inputValue())
const type = async (name, value) => {
  const input = kit.getByTestId(`photo-transform-${name}`).locator('input')
  await input.fill(String(value))
  await input.press('Enter')
  await settle()
}
const choose = async (name, value) => {
  const control = kit.getByTestId(`photo-transform-${name}`)
  const select = (await control.evaluate((node) => node.tagName)) === 'SELECT' ? control : control.locator('select')
  await select.selectOption(value)
  await settle()
}
const chosen = async (name) => {
  const control = kit.getByTestId(`photo-transform-${name}`)
  return ((await control.evaluate((node) => node.tagName)) === 'SELECT' ? control : control.locator('select')).inputValue()
}
const open = async () => {
  await workspace.focus()
  await page.keyboard.press(`${primary}+t`)
  await until(async () => (await barTool()) === 'FreeTransform', 20)
}
const finish = async (key) => {
  await workspace.focus()
  await page.keyboard.press(key)
  await until(async () => (await barTool()) === 'Move', 20)
  await settle()
}
const menu = async (point, row) => {
  await click(...point, { button: 'right' })
  await kit.getByTestId('photo-canvas-menu').waitFor()
  if (row) await kit.getByTestId(`photo-canvas-menu-${row}`).click()
  await settle()
}

try {
  // A teal rectangle on a layer of its own, made by an agent, in the light upper left of the picture.
  const box = { x: 160, y: 160, width: 300, height: 200 }
  const asAgent = (command, params) => page.evaluate(([name, values]) => window.devHost.connection().ai.run([{ command: name, params: values }], false), [command, params])
  const made = (await asAgent('layer.add', { kind: 'raster', name: 'Card' })).completed[0].result.id
  await asAgent('edit.fill', { id: made, region: { frame: box }, fill: { color: { rgb: '#2a9d8f' } } })
  const id = Number(made.slice('layer:'.length))
  const card = async () => (await details()).layers.find((layer) => layer.id === id)
  await until(async () => (await card())?.area?.width === box.width, 40)
  await kit.getByTestId(`photo-layer-${id}`).click()
  await until(async () => (await details()).activeLayer === id)
  await tool('Move')
  await settle()
  const [left, top, right, bottom] = [box.x, box.y, box.x + box.width, box.y + box.height]
  const middle = [(left + right) / 2, (top + bottom) / 2]
  const start = await history()

  // ---------------------------------------------------------------- the numbers
  await open()
  await type('w', 50)
  step('W typed with the link on takes H with it', (await field('h')) === 50 && (await field('w')) === 50, say(await field('w'), await field('h')))
  await kit.getByTestId('photo-transform-link').click()
  await type('w', 80)
  step('unlinked, W changes alone', (await field('w')) === 80 && (await field('h')) === 50, say(await field('w'), await field('h')))
  await workspace.focus()
  await page.keyboard.press(`${primary}+z`)
  await settle()
  const undone = [await field('w'), await field('h')]
  await page.keyboard.press(`${primary}+Shift+z`)
  await settle()
  step('Undo and Redo step through the changes of the open box', say(undone) === say([50, 50]) && (await field('w')) === 80 && (await barTool()) === 'FreeTransform', say(undone, await field('w')))
  await kit.getByTestId('photo-transform-link').click()
  await finish('Escape')
  step('Escape leaves the layer and the history as they were', (await history()) === start && (await card()).area.width === box.width, say((await history()) - start, (await card()).area))

  await open()
  await click(left + 40, top + 40, { keys: ['Alt'] })
  const reference = [await field('x'), await field('y')]
  await type('w', 50)
  await finish('Enter')
  const about = (await card()).area
  step('Alt-click puts the reference point there, and a typed W scales about it', Math.abs(reference[0] - left - 40) < 2 && Math.abs(reference[1] - top - 40) < 2 && Math.abs(about.x - left - 20) <= 2 && Math.abs(about.width - 150) <= 2 && (await history()) === start + 1, say(reference, about))
  await page.keyboard.press(`${primary}+z`)
  await settle()

  // ---------------------------------------------------------------- the right-click menu, flips, perspective
  await open()
  await menu(middle, 'transformTurn-flipHorizontal')
  step('Flip Horizontal in the menu mirrors the open box', (await field('w')) === -100 && (await field('h')) === 100 && (await field('angle')) === 0, say(await field('w'), await field('h'), await field('angle')))
  await menu(middle, 'transformTurn-flipHorizontal')
  await menu(middle)
  await shot('menu')
  await kit.getByTestId('photo-canvas-menu-transformMode-perspective').click()
  await press([right, top], [right - 70, top + 4])
  await page.waitForTimeout(300)
  const during = [await seen(left + 20, top + 15), await seen(right - 20, top + 15), await seen(left + 20, bottom - 15), await seen(right - 20, bottom - 15)]
  await shot('perspective')
  await release()
  step('Perspective: one corner dragged in takes the other in as far, and the far side stays', !teal(during[0]) && !teal(during[1]) && teal(during[2]) && teal(during[3]), say(during))
  await drag([right - 70, top], [left - 200, top])
  await shot('perspective-stop')
  const narrow = await seen(middle[0], bottom - 20)
  step('and it stops before the box folds over', teal(narrow) && !teal(await seen(left - 60, top + 10)) && !teal(await seen(right + 60, top + 10)), say(narrow))
  await finish('Enter')
  // The far side is enlarged, and its soft edge with it: a pixel or two past the box, no more.
  step('Enter keeps it, one history step', (await history()) === start + 1 && (await card()).area.width <= box.width + 4, say((await history()) - start, (await card()).area))
  await page.keyboard.press(`${primary}+z`)
  await settle()

  // ---------------------------------------------------------------- Warp: the grid
  await kit.getByTestId('photo-menu-Edit').click()
  await kit.locator('[data-kit-ui-id="menu:Edit/Transform"]').first().hover()
  await kit.getByTestId('photo-cmd-edit.transform.warp').click()
  await until(async () => (await barTool()) === 'FreeTransform', 20)
  step('Edit › Transform › Warp opens the grid, one patch', (await chosen('warpStyle')) === 'custom' && (await chosen('warpGrid')) === 'default', say(await chosen('warpStyle'), await chosen('warpGrid')))
  await press([left, top], [left - 70, top - 60])
  await page.waitForTimeout(300)
  const bent = await seen(left - 45, top - 38)
  await shot('warp-corner')
  await release()
  step('a corner of the grid pulls the picture with it', teal(bent) && teal(await seen(...middle)), say(bent))
  // The handle beside the other corner, a third of the way along the top.
  await drag([right - box.width / 3, top], [right - box.width / 3, top - 90])
  step('a handle bends its side only', teal(await seen(right - 100, top - 14)) && !teal(await seen(right - 100, bottom + 14)), say(await seen(right - 100, top - 14)))
  await kit.getByTestId('photo-transform-split-crosswise').click()
  await hover(...middle)
  await shot('warp-split')
  await click(...middle)
  step('a split tool adds lines to the grid where it clicks', (await chosen('warpGrid')) === 'custom', await chosen('warpGrid'))
  await kit.getByTestId('photo-transform-split-crosswise').click()
  await choose('warpGrid', '3')
  step('Grid evens it out to 3 by 3 and keeps the bend', (await chosen('warpGrid')) === '3' && teal(await seen(left - 45, top - 38)), await chosen('warpGrid'))
  await shot('warp-grid-3')
  await finish('Enter')
  step('Enter keeps the warp, one history step', (await history()) === start + 1 && (await card()).area.x < left - 50, say((await history()) - start, (await card()).area))
  await page.keyboard.press(`${primary}+z`)
  await settle()

  // ---------------------------------------------------------------- Warp: the presets
  await open()
  await kit.getByTestId('photo-transform-warp').click()
  await choose('warpStyle', 'arch')
  await until(async () => teal(await seen(middle[0], top - 30)))
  const arched = [await seen(middle[0], top - 30), await seen(middle[0], bottom - 20), await seen(left + 10, top + 10)]
  await shot('warp-arch')
  step('a preset style bends the picture at once: Arch lifts its middle', teal(arched[0]) && !teal(arched[1]) && (await field('bend')) === 50, say(arched, await field('bend')))
  await type('bend', -50)
  await until(async () => teal(await seen(middle[0], bottom + 30)))
  step('a bend the other way sinks it', teal(await seen(middle[0], bottom + 30)) && !teal(await seen(middle[0], top + 20)), say(await seen(middle[0], bottom + 30)))
  await workspace.focus()
  await page.keyboard.press(`${primary}+z`)
  await until(async () => (await field('bend')) === 50, 20)
  step('Undo gives the bend before back', (await field('bend')) === 50 && (await until(async () => teal(await seen(middle[0], top - 30)))), say(await field('bend')))
  await choose('warpStyle', 'custom')
  step('Custom hands the bent grid over to drag', (await chosen('warpGrid')) === 'default' && teal(await seen(middle[0], top - 30)))
  await choose('warpStyle', 'none')
  await until(async () => !teal(await seen(middle[0], top - 30)))
  step('None straightens it', !teal(await seen(middle[0], top - 30)) && teal(await seen(middle[0], bottom - 20)))
  await finish('Enter')
  step('a grid left straight makes no history step', (await history()) === start, String((await history()) - start))

  // ---------------------------------------------------------------- a turned box keeps its turn in Warp
  await open()
  await type('angle', 90)
  await kit.getByTestId('photo-transform-warp').click()
  await choose('warpStyle', 'flag')
  await until(async () => (await card()).area.height > 280)
  const turned = (await card()).area
  await finish('Escape')
  step('a preset bends the box where it was turned to', turned.height > 280 && turned.width < 290, say(turned))

  // ---------------------------------------------------------------- a corner's proportions, Shift, and the preference
  const corner = async (keys = []) => {
    await open()
    await drag([right, bottom], [right + 90, bottom + 6], { keys })
    const got = [await field('w'), await field('h')]
    await finish('Escape')
    return got
  }
  const inProportion = ([w, h]) => Math.abs(w - h) < 0.5 && w > 120
  const free = ([w, h]) => Math.abs(w - 130) < 2 && Math.abs(h - 103) < 2
  const plain = await corner()
  const shifted = await corner(['Shift'])
  step('a corner keeps the proportions, and Shift frees it', inProportion(plain) && free(shifted), say(plain, shifted))
  await kit.getByTestId('photo-menu-Edit').click()
  await kit.locator('[data-kit-ui-id="menu:Edit/Preferences"]').first().hover()
  await kit.getByTestId('photo-cmd-edit.preferences.general').click()
  const preference = kit.getByTestId('photo-dialog-pref-proportionalTransform')
  const onAtFirst = await preference.isChecked()
  await preference.uncheck()
  await kit.getByTestId('photo-dialog-ok').click()
  const plainOff = await corner()
  const shiftedOff = await corner(['Shift'])
  step('with the preference off, a corner is free and Shift keeps the proportions', onAtFirst && free(plainOff) && inProportion(shiftedOff), say(onAtFirst, plainOff, shiftedOff))

  // ---------------------------------------------------------------- a shape has no corners of its own
  const ellipse = (await details()).layers.find((layer) => layer.name === 'Ellipse 1')
  await kit.getByTestId(`photo-layer-${ellipse.id}`).click()
  await until(async () => (await details()).activeLayer === ellipse.id)
  await open()
  const warpOff = await kit.getByTestId('photo-transform-warp').isDisabled()
  await menu([ellipse.area.x + ellipse.area.width / 2, ellipse.area.y + ellipse.area.height / 2])
  const rows = await Promise.all(['skew', 'distort', 'perspective', 'warp'].map((mode) => kit.getByTestId(`photo-canvas-menu-transformMode-${mode}`).isDisabled()))
  await page.keyboard.press('Escape')
  await finish('Escape')
  step('a shape layer offers no Distort, Perspective or Warp until it is rasterized', warpOff && say(rows) === say([false, true, true, true]), say(warpOff, rows))

  // ---------------------------------------------------------------- a drag never shows the layer as it was
  // A teal picture placed over the whole image, made small by the first drag. It is a large one, so
  // each step of the box takes the engine a while: what is drawn between two steps would show.
  const { width, height } = await details()
  const picture = await page.evaluate(async () => {
    const canvas = new OffscreenCanvas(2400, 1600)
    const context = canvas.getContext('2d')
    context.fillStyle = '#2a9d8f'
    context.fillRect(0, 0, 2400, 1600)
    const bytes = new Uint8Array(await (await canvas.convertToBlob({ type: 'image/png' })).arrayBuffer())
    let text = ''
    for (let i = 0; i < bytes.length; i += 4096) text += String.fromCharCode(...bytes.subarray(i, i + 4096))
    return btoa(text)
  })
  await hand.run('file.placeEmbedded', { data: picture, name: 'Sheet.png' })
  await kit.getByTestId('photo-layers-rows').getByText('Sheet', { exact: true }).click()
  await settle()
  const covered = teal(await seen(width - 100, 100))
  await open()
  await drag([width, height], [width * 0.3, height * 0.3], { keys: ['Shift'] })
  const moved = await until(async () => !teal(await seen(width - 100, 100)), 30)
  const [x, y] = [width - 100, 100]
  const grabbed = await at(width * 0.1, height * 0.1)
  const target = await at(width * 0.1, height * 0.5)
  await page.mouse.move(grabbed.x, grabbed.y)
  await page.mouse.down()
  // The pointer keeps moving, faster than the canvas draws, while the old place is looked at.
  let [dragging, looks, flashes] = [true, 0, 0]
  const watching = (async () => {
    while (dragging) {
      looks += 1
      if (teal(await seen(x, y))) flashes += 1
    }
  })()
  for (let i = 1; i <= 120; i += 1) {
    await page.mouse.move(grabbed.x, grabbed.y + ((target.y - grabbed.y) * i) / 120)
    await page.waitForTimeout(10)
  }
  dragging = false
  await watching
  const follows = await until(async () => teal(await seen(width * 0.1, height * 0.5)), 30)
  await release()
  await finish('Escape')
  step('while a second drag moves the box, the layer is never drawn as it was before the first', covered && moved && looks > 5 && !flashes && follows, say(covered, moved, looks, flashes, follows))
} catch (error) {
  step('the script ran to its end', false, String(error).split('\n')[0])
  await shot('error')
}
const failures = await hand.close()
process.exit(failures ? 1 : 0)

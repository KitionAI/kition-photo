// The Move tool as a person sees it: node tests/move-live.mjs [chromium|webkit]
// The layer a press would take is outlined; a drag shows the picture as the release leaves it (the
// place a layer leaves is uncovered at once); a frame from an empty place selects the layers it
// touches; selected pixels move and move again without a second hole. The colours are the screen's.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, workspace, step, until, details, seen, press, release, drag, hover, click, tool, shot, settle } = hand
const layerNamed = async (name) => (await details()).layers.find((layer) => layer.name === name)
const centreOf = ({ area }) => [area.x + area.width / 2, area.y + area.height / 2]
const selectedNames = async () => {
  const names = []
  for (const row of await kit.locator('[data-testid="photo-layers-rows"] [data-selected="true"]').all()) names.push((await row.innerText()).split('\n')[0])
  return names
}
const history = async () => (await details()).history.length
const yellow = ([r, g, b]) => r > 230 && g > 180 && b < 140

try {
  const { width, height } = await details()
  const ellipse = await layerNamed('Ellipse 1')
  const background = await layerNamed('Background')
  const [cx, cy] = centreOf(ellipse)
  await kit.getByTestId(`photo-layer-${background.id}`).click()
  await until(async () => (await details()).activeLayer === background.id)
  await tool('Move')

  // ---------------------------------------------------------------- the outline under the pointer
  await hover(40, height - 20)
  const edge = [ellipse.area.x + ellipse.area.width / 2, ellipse.area.y]
  const plain = await hand.patch(...edge, 2)
  await hover(cx, cy)
  step('the layer a press would take is outlined under the pointer', await until(async () => JSON.stringify(await hand.patch(...edge, 2)) !== JSON.stringify(plain), 20))
  await shot('hover')
  await hover(40, height - 20)
  step('the outline goes with the pointer', await until(async () => JSON.stringify(await hand.patch(...edge, 2)) === JSON.stringify(plain), 20))

  // ---------------------------------------------------------------- a layer's drag
  const steps = await history()
  const target = [cx - 420, cy + 120]
  const beside = [ellipse.area.x - 20, cy]
  await press([cx, cy], target)
  await page.waitForTimeout(300)
  const old = await seen(cx, cy)
  step('mid-drag the layer is at the pointer and its old place shows what was behind it', yellow(await seen(...target)) && near(old, await seen(...beside), 6), `old place ${JSON.stringify(old)}, beside it ${JSON.stringify(await seen(...beside))}`)
  await shot('mid-drag')
  await release()
  step('the release changes nothing on the screen, in one history step', yellow(await seen(...target)) && near(await seen(cx, cy), old, 2) && (await history()) === steps + 1, String((await history()) - steps))

  await press(target, [cx, cy])
  await page.waitForTimeout(200)
  await page.keyboard.press('Escape')
  await page.waitForTimeout(300)
  step('Escape mid-drag puts the layer back', yellow(await seen(...target)) && near(await seen(cx, cy), old, 2))
  await release()
  step('and the release after it moves nothing', (await history()) === steps + 1 && Math.abs((await layerNamed('Ellipse 1')).area.x - (ellipse.area.x - 420)) <= 2)

  await drag(target, [cx, cy], { keys: ['Alt'] })
  const copies = (await details()).layers.filter((layer) => layer.name.startsWith('Ellipse 1'))
  step('Alt-drag leaves the layer and moves a copy, in one history step', copies.length === 2 && yellow(await seen(...target)) && yellow(await seen(cx, cy)) && (await history()) === steps + 2, `${copies.length} layers, ${(await history()) - steps} steps`)

  // ---------------------------------------------------------------- a frame selects layers
  await kit.getByTestId(`photo-layer-${background.id}`).click()
  await workspace.focus()
  await press([20, 20], [width - 20, height - 60])
  await shot('frame')
  await release()
  const framed = await selectedNames()
  step('a frame dragged from the Background selects the layers it touches', await until(async () => (await selectedNames()).length === 3, 20), JSON.stringify(framed))
  await click(cx, cy)
  step('a click on one of them selects it alone', await until(async () => (await selectedNames()).length === 1, 20), JSON.stringify(await selectedNames()))

  // ---------------------------------------------------------------- selected pixels
  await kit.getByTestId('photo-layer-new').click()
  await settle()
  await tool('Brush')
  await page.keyboard.press('Shift+]')
  // A wide black band to take a piece from.
  for (const y of [150, 165, 180, 195, 210, 225, 240]) await drag([120, y], [420, y], { steps: 6 })
  await kit.getByTestId('photo-menu-Select').click()
  if (await kit.getByTestId('photo-cmd-edit.deselectAll').isEnabled()) await kit.getByTestId('photo-cmd-edit.deselectAll').click()
  else await page.keyboard.press('Escape')
  await workspace.focus()
  const black = (colour) => near(colour, [0, 0, 0], 16)
  step('(set-up) a band is painted', black(await seen(200, 195)) && black(await seen(330, 195)))
  await tool('RectMarquee')
  await drag([180, 170], [240, 220])
  await tool('Move')
  await press([210, 195], [560, 195])
  await page.waitForTimeout(300)
  step('mid-drag the selected pixels are at the pointer and leave a hole', black(await seen(560, 195)) && !black(await seen(210, 195)) && black(await seen(330, 195)))
  await shot('pixels')
  await release()
  // Down onto the painted band, then off it again: the band under the piece is whole.
  await drag([560, 195], [330, 195])
  await drag([330, 195], [560, 500])
  step('the piece moved over other pixels and off again leaves them whole: one hole only', black(await seen(560, 500)) && black(await seen(330, 195)) && !black(await seen(210, 195)) && !black(await seen(560, 195)), JSON.stringify([await seen(560, 500), await seen(330, 195), await seen(210, 195), await seen(560, 195)]))
  await shot('pixels-again')
} catch (error) {
  step('the script ran to its end', false, String(error.stack ?? error).split('\n').slice(0, 3).join(' '))
}
process.exit((await hand.close()) ? 1 : 0)

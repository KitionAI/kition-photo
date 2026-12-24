// The measuring tools, the Crop tool's Straighten and the painting symmetry in a real browser:
// node tests/measuring.mjs [chromium|webkit]
// Real drags and clicks on dev.html; every check reads the engine's own answer or the colour a
// person sees, and prints PASS or FAIL per step.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, step, until, run, details, seen, patch, press, release, drag, hover, click, tool, cursor, shot, settle } = hand
const field = (name) => kit.getByTestId(name)
/** The options bar's numbers of the Ruler's line or the chosen slice, by letter (measuring is the editor's: an agent cannot read it). */
const readouts = async (what, names) => {
  const read = async () => Object.fromEntries(await Promise.all(names.map(async (name) => [name, (await field(`photo-${what}-${name}`).count()) ? Number.parseFloat((await field(`photo-${what}-${name}`).innerText()).replace(/^[A-Z]+\d?\s*/, '')) : null])))
  let last = await read()
  for (let i = 0; i < 20; i += 1) {
    await page.waitForTimeout(100)
    const now = await read()
    if (JSON.stringify(now) === JSON.stringify(last) && i > 2) return now
    last = now
  }
  return last
}
const close = (a, b, off = 2) => Math.abs(a - b) <= off

try {
  const { width, height } = await details()

  // ---------------------------------------------------------------- Ruler
  await tool('Ruler')
  const plain = await seen(300, 200)
  await press([200, 200], [400, 200])
  step('a Ruler drag shows its line while it is dragged', !near(await seen(300, 200), plain), JSON.stringify(await seen(300, 200)))
  await release()
  const ruler = () => readouts('ruler', ['X', 'Y', 'W', 'H', 'A', 'L1', 'L2'])
  const first = await ruler()
  step('the release measures the line in the options bar', close(first.X, 200) && close(first.Y, 200) && close(first.W, 200) && close(first.H, 0) && close(first.L1, 200), JSON.stringify(first))
  await hover(700, 600)
  step('the line stays on the canvas after the release', !near(await seen(300, 200), plain))
  await shot('ruler')
  await drag([400, 200], [400, 350])
  const turned = await ruler()
  step('an end drags to a new place, the other end stays', close(turned.X, 200) && close(turned.Y, 200) && close(turned.W, 200) && close(turned.H, 150), JSON.stringify(turned))
  await drag([300, 275], [340, 275])
  const slid = await ruler()
  step('the line drags whole', close(slid.X, 240) && close(slid.W, 200) && close(slid.H, 150), JSON.stringify(slid))
  await drag([440, 350], [440, 500], { keys: ['Alt'] })
  const angled = await ruler()
  step('Alt from an end pulls a second arm: the bar shows both lengths', angled.L2 !== null && close(angled.L2, 150) && close(angled.L1, 250), JSON.stringify(angled))
  await drag([700, 600], [800, 620], { keys: ['Shift'] })
  const level = await ruler()
  step('Shift holds the line level', close(level.H, 0, 0.01), JSON.stringify(level))
  await field('photo-option-clear').click()
  step('Clear takes the line away', (await until(async () => Number.isNaN((await ruler()).L1), 30)) && (await until(async () => near(await seen(300, 200), plain), 30)))

  // ---------------------------------------------------------------- Count
  await tool('Count')
  const total = async () => Number((await field('photo-count-total').innerText()).replace(/\D+/g, ''))
  // A mark is a small red dot: some pixel of the few around its point is that red.
  const red = async (x, y) => (await patch(x, y)).some(([r, g, b]) => r > 200 && g < 90 && b < 90)
  await click(200, 300)
  await click(260, 300)
  await click(320, 300)
  step('each click counts one', await until(async () => (await total()) === 3, 30), String(await total()))
  await hover(700, 600)
  step('the marks show on the canvas in the group colour', (await red(200, 300)) && (await red(260, 300)) && (await red(320, 300)), JSON.stringify(await seen(200, 300)))
  await shot('count')
  await drag([260, 300], [260, 380])
  await hover(700, 600)
  step('a mark drags to a new place', (await total()) === 3 && (await red(260, 380)) && !(await red(260, 300)))
  await click(320, 300, { keys: ['Alt'] })
  await hover(700, 600)
  step('Alt-click takes a mark away', (await until(async () => (await total()) === 2, 30)) && !(await red(320, 300)))
  await field('photo-option-countGroupNew').click()
  await page.waitForTimeout(300)
  await click(500, 300)
  await field('photo-option-countGroupShown').click()
  await hover(700, 600)
  step('a new group takes the next clicks, and hiding it leaves the first group shown', (await until(async () => !(await red(500, 300)), 30)) && (await red(200, 300)), JSON.stringify(await seen(500, 300)))

  // ---------------------------------------------------------------- Slices
  await tool('Slice')
  await drag([100, 100], [400, 300])
  await tool('SliceSelect')
  await click(250, 200)
  const slice = () => readouts('slice', ['X', 'Y', 'W', 'H'])
  const made = await slice()
  step('a Slice drag makes a slice of that area; Slice Select reads it in the bar', close(made.X, 100) && close(made.Y, 100) && close(made.W, 300) && close(made.H, 200), JSON.stringify(made))
  await drag([250, 200], [300, 260])
  const shifted = await slice()
  step('Slice Select moves it', close(shifted.X, 150) && close(shifted.Y, 160) && shifted.W === made.W && shifted.H === made.H, JSON.stringify(shifted))
  const right = shifted.X + shifted.W
  const middle = shifted.Y + shifted.H / 2
  await hover(right, middle)
  const sizing = await cursor()
  await drag([right, middle], [right + 80, middle])
  const sized = await slice()
  step('a handle of the chosen slice sizes it', /resize/.test(sizing) && close(sized.W, shifted.W + 80) && sized.X === shifted.X, `${sizing} ${JSON.stringify(sized)}`)
  await shot('slices')
  // An automatic slice (the image's rest) becomes a person's own; the chosen one divides.
  await click(20, 20)
  step('an automatic slice can be promoted, not deleted', (await until(async () => field('photo-option-slicePromote').isEnabled(), 30)) && (await field('photo-option-sliceDelete').isDisabled()))
  const greyLine = await patch(600, sized.Y, 2)
  await field('photo-option-hideAutoSlices').click()
  await hover(700, 700)
  step('Hide Auto Slices takes their frames away', await until(async () => JSON.stringify(await patch(600, sized.Y, 2)) !== JSON.stringify(greyLine), 20))
  await field('photo-option-hideAutoSlices').click()
  await click(250, 260)
  await field('photo-option-sliceDivide').click()
  const dialog = field('photo-dialog')
  step('Divide… asks how many', await until(async () => (await dialog.count()) === 1, 30), (await dialog.innerText()).replace(/\n+/g, ' | ').slice(0, 200))
  await shot('divide')
  await field('photo-dialog-ok').first().click()
  await settle()
  await click(200, 200)
  const quarter = await slice()
  step('into quarters', close(quarter.W, sized.W / 2) && close(quarter.H, sized.H / 2) && close(quarter.X, sized.X), JSON.stringify(quarter))
  await field('photo-option-sliceOptions').click()
  await until(async () => (await dialog.count()) === 1, 30)
  await field('photo-dialog-param-altText').locator('input').or(kit.locator('input[data-testid="photo-dialog-param-altText"]')).first().fill('Sky')
  await field('photo-dialog-ok').first().click()
  await settle()
  await field('photo-option-sliceOptions').click()
  await until(async () => (await dialog.count()) === 1, 30)
  await shot('slice-options')
  const alt = await field('photo-dialog-param-altText').locator('input').or(kit.locator('input[data-testid="photo-dialog-param-altText"]')).first().inputValue()
  step("Slice Options opens with the slice's own texts", alt === 'Sky', alt)
  await field('photo-dialog-cancel').first().click()
  await hand.workspace.focus()
  await click(200, 200)
  const layersBefore = (await details()).layers.length
  await page.keyboard.press('Delete')
  step('Delete takes the chosen slice, not a layer', (await until(async () => (await field('photo-slice-X').count()) === 0, 30)) && (await details()).layers.length === layersBefore)

  // ---------------------------------------------------------------- Painting symmetry
  await tool('Brush')
  await field('photo-option-symmetry').click()
  await field('photo-symmetry-vertical').click()
  step('Symmetry shows it is on', await until(async () => (await field('photo-option-symmetry').getAttribute('data-symmetry')) === 'vertical', 30))
  await page.keyboard.press('Escape')
  await hand.workspace.focus()
  await shot('symmetry')
  // A stroke on one side of the upright axis paints on the other too, on a new layer.
  await field('photo-layer-new').click()
  await settle()
  await hand.workspace.focus()
  const left = [width / 2 - 200, height - 60]
  const mirrored = [width / 2 + 200, height - 60]
  const black = (colour) => near(colour, [0, 0, 0])
  const before = [await seen(...left), await seen(...mirrored)]
  await drag([left[0] - 20, left[1]], [left[0] + 20, left[1]])
  await hover(20, 20)
  step('a stroke paints its mirror across the axis', !before.some(black) && (await until(async () => black(await seen(...left)) && black(await seen(...mirrored)), 30)), `${JSON.stringify(before)} -> ${JSON.stringify([await seen(...left), await seen(...mirrored)])}`)
  await shot('mirrored')
  await field('photo-option-symmetry').click()
  await field('photo-symmetry-off').click()
  step('Symmetry turns off', await until(async () => (await field('photo-option-symmetry').getAttribute('data-symmetry')) === '', 30))

  // ---------------------------------------------------------------- Crop: Straighten
  await tool('Crop')
  await field('photo-option-straighten').click()
  // A line that should be level, 5 degrees off.
  const run5 = 400
  await drag([200, 300], [200 + run5, 300 + run5 * Math.tan((5 * Math.PI) / 180)])
  await shot('straighten')
  step('Straighten proposes the frame turned by the line', (await field('photo-crop-apply').isEnabled()))
  await field('photo-crop-apply').click()
  await settle()
  const cropped = await details()
  step('the crop turns the picture level: smaller than it was, nothing outside the image', cropped.width < width && cropped.height < height && cropped.width > width * 0.7, `${width}x${height} -> ${cropped.width}x${cropped.height}`)
} catch (error) {
  step('the script ran to its end', false, String(error.stack ?? error).split('\n').slice(0, 3).join(' '))
}
process.exit((await hand.close()) ? 1 : 0)

// Masks by hand: node tests/mask-by-hand.mjs [chromium|webkit]
// A mask just made is what the next stroke and the next gradient paint, the selection it was made
// from is used up in the same step, and choosing another layer goes back to its pixels.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, step, until, details, seen, shot, settle, tool, drag } = hand
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const id = (name) => kit.getByTestId(name)
const menuRow = async (menu, submenu, command) => {
  await id(`photo-menu-${menu}`).click()
  await kit.locator(`[data-kit-ui-id="menu:${menu}/${submenu}"]`).first().hover()
  await id(`photo-cmd-${command}`).click()
  await settle()
}
/** Clicks a layer's name in the Layers panel. */
const choose = async (name) => {
  await id('photo-layers-rows').getByText(name, { exact: true }).click()
  await settle()
}
/** Which thumbnail of the active layer's row is framed: `mask`, `thumb`, or none. */
const target = () => kit.locator('.photo-layer-thumb[data-target="true"]').first().getAttribute('data-part').catch(() => null)
const state = async () => {
  const now = await details()
  const active = now.layers.find((layer) => layer.id === now.activeLayer)
  return { layers: now.layers.length, selected: now.hasSelection === true, steps: now.history.length, last: now.history.at(-1), kind: active?.kind, name: active?.name, active: now.activeLayer }
}
const asAgent = (command, params) => page.evaluate(([name, values]) => window.devHost.connection().ai.run([{ command: name, params: values }], false), [command, params])

try {
  // A light layer over the whole picture: what is drawn at a point says how much of it, or of its inverse, shows.
  const plate = (await asAgent('layer.add', { kind: 'raster', name: 'Plate' })).completed[0].result.id
  await asAgent('edit.fill', { id: plate, region: { frame: { x: 0, y: 0, width: 1200, height: 800 } }, fill: { color: { rgb: '#e0e0e0' } } })
  await choose('Plate')
  await settle()
  step('a pixel layer starts with its pixels as the target', await until(async () => (await target()) !== 'mask'), say(await target()))

  // ------------------------------------------------------------------ an adjustment layer
  const before = await state()
  await menuRow('Layer', 'New Adjustment Layer', 'layer.newAdjustmentLayer.invert')
  step('a new adjustment layer targets its mask', await until(async () => (await target()) === 'mask'), say(await target(), await state()))
  await page.keyboard.press('d')
  await tool('Gradient')
  await drag([300, 400], [900, 400])
  const made = await state()
  step('the Gradient paints the targeted mask and adds no layer', made.layers === before.layers + 1 && made.last === 'Gradient' && made.steps === before.steps + 2, say(made, before))
  const shades = [await seen(200, 400), await seen(600, 400), await seen(1000, 400)]
  step('and the adjustment fades with it', Math.abs(shades[0][0] - shades[2][0]) > 150 && shades[1][0] > 80 && shades[1][0] < 170, say(...shades))
  await shot('mask-gradient')

  // ------------------------------------------------------------------ a mask from the selection
  await id('photo-layer-delete').click()
  await choose('Plate')
  await settle()
  step("another layer's pixels are the target again", await until(async () => (await target()) !== 'mask'), say(await target()))
  await tool('RectMarquee')
  await drag([300, 200], [700, 600])
  const selected = await state()
  await id('photo-layers-mask').click()
  await settle()
  const masked = await state()
  step('a mask from the selection targets the mask', await until(async () => (await target()) === 'mask'), say(await target()))
  step('and uses the selection up, in one step', selected.selected && !masked.selected && masked.steps === selected.steps + 1 && masked.last === 'Add Layer Mask', say(selected, masked))
  const hidden = await seen(850, 400)
  step('the mask shows what was selected', near(await seen(500, 400), [224, 224, 224], 6) && !near(hidden, [224, 224, 224], 20), say(await seen(500, 400), hidden))
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press('\\')
  step("\\ shows the mask over the picture as a red veil, and takes it off", (await until(async () => { const [r, g] = await seen(850, 400); return r - g > 60 })) && (await page.keyboard.press('\\'), await until(async () => near(await seen(850, 400), hidden, 4))), say(await seen(850, 400), hidden))
  const maskThumb = kit.locator('.photo-layer-thumb[data-part="mask"][data-target="true"]')
  await maskThumb.click({ modifiers: ['Alt'] })
  const alone = (await until(async () => near(await seen(850, 400), [0, 0, 0], 4))) && near(await seen(500, 400), [255, 255, 255], 4)
  await shot('mask-alone')
  await maskThumb.click({ modifiers: ['Alt'] })
  step("Alt-click on the mask's thumbnail shows the mask alone, and again the picture", alone && (await until(async () => near(await seen(850, 400), hidden, 4))), say(alone, await seen(850, 400)))
  // White on the mask, across the edge of what was selected: the layer shows there too.
  await page.keyboard.press('d')
  await page.keyboard.press('x')
  await tool('Brush')
  await drag([650, 400], [900, 400])
  const painted = await state()
  step('the Brush goes on past the edge of the old selection, on the mask', painted.last === 'Brush Tool' && near(await until(async () => near(await seen(850, 400), [224, 224, 224], 12)) ? await seen(850, 400) : await seen(850, 400), [224, 224, 224], 12), say(painted.last, await seen(850, 400)))
  await page.keyboard.press('ControlOrMeta+z')
  await settle()
  await page.keyboard.press('ControlOrMeta+z')
  await settle()
  const undone = await state()
  step('Undo takes the mask away and brings the selection back', undone.selected && undone.steps === selected.steps && !near(await seen(850, 400), hidden, 4), say(undone))

  // ------------------------------------------------------------------ a dialog's OK, and the Quick Mask
  await menuRow('Layer', 'New Adjustment Layer', 'layer.newAdjustmentLayer.photoFilter')
  await id('photo-dialog-ok').click()
  await id('photo-dialog').waitFor({ state: 'detached' })
  await settle()
  const filtered = await state()
  step("a dialog's OK uses the selection up too, in one step", !filtered.selected && filtered.steps === undone.steps + 1 && filtered.kind === 'adjustment' && (await target()) === 'mask', say(filtered, await target()))
  await choose('Plate')
  await settle()
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press('q')
  step('Q opens the Quick Mask', await until(async () => (await id('photo-quick-mask').getAttribute('aria-pressed')) === 'true'))
  const quick = await state()
  await tool('Gradient')
  await drag([300, 400], [900, 400])
  const quickly = await state()
  step('in Quick Mask the Gradient paints the Quick Mask, not a layer', quickly.layers === quick.layers && quickly.last === 'Gradient', say(quick, quickly))
  const veil = async (x) => { const [r, g, b] = await seen(x, 400); return r - (g + b) / 2 }
  step('which shows as a red veil that fades with the gradient', (await until(async () => (await veil(880)) > 60)) && (await veil(880)) > (await veil(600)) + 20 && (await veil(600)) > (await veil(320)) + 20, say(await veil(320), await veil(600), await veil(880)))
  await shot('quick-mask')
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press('q')
  await settle()
  step('and Q again makes it a selection', (await until(async () => (await state()).selected)) && (await id('photo-quick-mask').getAttribute('aria-pressed')) === 'false', say(await state()))
  await page.keyboard.press('ControlOrMeta+d')
  await settle()

  // ------------------------------------------------------------------ a gradient fill layer stays editable
  const plain = await state()
  await drag([200, 200], [800, 200])
  const filled = await state()
  step('on pixels the Gradient still adds a fill layer', filled.layers === plain.layers + 1, say(plain, filled))
  await drag([200, 600], [1000, 600])
  const redrawn = await state()
  step('and dragged again draws that gradient again, though its mask is the target', redrawn.layers === filled.layers && redrawn.active === filled.active && redrawn.last !== 'Gradient', say(redrawn))
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

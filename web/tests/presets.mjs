// The Gradients and Patterns panels by hand: node tests/presets.mjs [chromium|webkit]
// A click makes a preset the current one and recolours a selected fill layer, a double click or a
// drop on the canvas adds a fill layer; presets and groups are made, named, moved and deleted, and
// the gradient library is there again when the editor opens anew.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, step, until, details, run, seen, press, release, drag, at, tool, shot, settle } = hand
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const history = async () => (await details()).history.length
const layers = async () => (await details()).layers
const top = async () => (await layers())[0]
const answer = async (command, params) => (await run(command, params)).completed[0]?.result
const id = (name) => kit.getByTestId(name)
const tab = async (name) => {
  await id(`photo-dock-area-tab-${name}`).click()
  await id(`photo-${name}`).waitFor()
}
const preset = (panel, name) => id(`photo-${panel}-preset-${name}`)
/** The picture a swatch or a preset's button shows (its own background, or its part's). */
const background = (locator) => locator.evaluate((node) => [node, ...node.querySelectorAll('*')].map((part) => getComputedStyle(part).backgroundImage).find((image) => image !== 'none') ?? 'none')
const names = async (command, key) => (await answer(command)).groups.map((group) => [group.name, group[key].map((one) => one.name)])
const gradients = () => names('gradient.presets.list', 'presets')
const patterns = () => names('pattern.presets.list', 'patterns')
const middle = async (locator) => {
  const box = await locator.boundingBox()
  return { x: box.x + box.width / 2, y: box.y + box.height / 2 }
}

try {
  // ---------------------------------------------------------------- the Window menu's rows
  const inFront = (name) => id(`photo-dock-area-tab-${name}`).getAttribute('aria-selected')
  const rows = []
  for (const name of ['patterns', 'gradients']) {
    await id('photo-menu-Window').click()
    await id(`photo-control-window.panel.${name}`).click()
    const forward = await until(async () => (await inFront(name)) === 'true' && (await id(`photo-${name}`).isVisible()), 20)
    await id('photo-menu-Window').click()
    const checked = await id(`photo-control-window.panel.${name}`).getAttribute('aria-checked')
    await page.keyboard.press('Escape')
    rows.push([name, forward, checked])
  }
  step('Window › Patterns and Window › Gradients bring their panels forward, and show a check mark', say(rows) === say([['patterns', true, 'true'], ['gradients', true, 'true']]), say(rows))

  // ---------------------------------------------------------------- Gradients
  await tool('Gradient')
  await tab('gradients')
  const groups = await kit.locator('[data-preset-group]').count()
  step('the library shows in its groups, the first one open', groups > 5 && (await preset('gradients', 'Black, White').count()) === 1 && (await preset('gradients', 'Red 01').count()) === 0, `${groups} groups`)
  await id('photo-gradients-group-Reds').click()
  await preset('gradients', 'Red 01').waitFor()
  step('a group opens with a click', (await id('photo-gradients-group-Reds').getAttribute('aria-expanded')) === 'true')

  let count = await history()
  const swatch = await background(id('photo-gradient-swatch'))
  await preset('gradients', 'Red 01').click()
  const picked = await until(async () => (await answer('gradient.presets.list')).current.name === 'Red 01', 20)
  const follows = await until(async () => (await background(id('photo-gradient-swatch'))) !== swatch, 20)
  step('a click makes a gradient the current one, and the options bar shows it', picked && follows && (await history()) === count && (await background(id('photo-gradients-current'))) === (await background(preset('gradients', 'Red 01'))), say(picked, follows, count, await history()))

  const before = (await layers()).length
  await preset('gradients', 'Red 01').dblclick()
  const added = await until(async () => (await layers()).length === before + 1, 20)
  step('a double click adds a gradient fill layer, one history step', added && (await top()).kind === 'fill' && (await history()) === count + 1, say((await top()).name, count, await history()))
  const red = await seen(900, 400)
  await shot('gradients')

  count = await history()
  await id('photo-gradients-group-Greens').click()
  await preset('gradients', 'Green 01').click()
  const recoloured = await until(async () => {
    const [r, g] = await seen(900, 400)
    return g > r
  }, 30)
  step('with a gradient fill layer selected a click recolours it, one history step', recoloured && (await layers()).length === before + 1 && (await history()) === count + 1, say(red, await seen(900, 400)))

  // A drag onto the canvas: a ghost follows, the drop adds a layer.
  await preset('gradients', 'Red 01').scrollIntoViewIfNeeded()
  const from = await middle(preset('gradients', 'Red 01'))
  const to = await at(600, 300)
  await page.mouse.move(from.x, from.y)
  await page.mouse.down()
  await page.mouse.move(from.x - 20, from.y, { steps: 3 })
  await page.mouse.move(to.x, to.y, { steps: 5 })
  const ghost = await id('photo-gradients-ghost').getAttribute('data-drop').catch(() => null)
  await page.mouse.up()
  step('a gradient dropped on the canvas adds a layer of it', (await until(async () => (await layers()).length === before + 2, 20)) && ghost != null && (await id('photo-gradients-ghost').count()) === 0, say(ghost))
  await page.mouse.move(from.x, from.y)
  await page.mouse.down()
  await page.mouse.move(to.x, to.y, { steps: 5 })
  await page.keyboard.press('Escape')
  await page.mouse.up()
  await settle()
  step('Escape lets go of it', (await layers()).length === before + 2)

  // ---------------------------------------------------------------- the library is edited
  await id('photo-gradients-new').click()
  await id('photo-presets-rename').fill('Sunset')
  await page.keyboard.press('Enter')
  step('New keeps the current gradient as a preset, named at once', await until(async () => (await gradients()).some(([group, items]) => group === 'Greens' && items.includes('Sunset')), 20), say((await gradients()).find(([group]) => group === 'Greens')))
  await id('photo-gradients-new-group').click()
  await id('photo-presets-rename').fill('Mine')
  await page.keyboard.press('Enter')
  await until(async () => (await gradients()).some(([group]) => group === 'Mine'), 20)
  await preset('gradients', 'Sunset').click({ button: 'right' })
  await id('photo-gradients-menu-move').hover()
  await id('photo-gradients-menu-move-Mine').click()
  step('its menu moves it to a new group', await until(async () => say((await gradients()).at(-1)) === say(['Mine', ['Sunset']]), 20), say((await gradients()).at(-1)))
  await id('photo-gradients-group-Mine').click()
  await preset('gradients', 'Sunset').focus()
  await page.keyboard.press('F2')
  await id('photo-presets-rename').fill('Red 01')
  await page.keyboard.press('Enter')
  await settle()
  const refused = (await gradients()).at(-1)[1][0] === 'Sunset'
  await preset('gradients', 'Sunset').focus()
  await page.keyboard.press('F2')
  await id('photo-presets-rename').fill('Dusk')
  await page.keyboard.press('Enter')
  step('F2 renames, and a name in use is refused', refused && (await until(async () => (await gradients()).at(-1)[1][0] === 'Dusk', 20)), say(refused, (await gradients()).at(-1)))
  await preset('gradients', 'Red 02').focus()
  await page.keyboard.press('ArrowRight')
  await page.keyboard.press('Delete')
  step('the arrow keys move and Delete deletes', await until(async () => !(await gradients()).flat(2).includes('Red 03'), 20), say((await gradients()).find(([group]) => group === 'Reds')))

  await id('photo-gradients-size').focus()
  await page.keyboard.press('Home')
  const list = await until(async () => (await preset('gradients', 'Dusk').innerText()).trim() === 'Dusk', 20)
  step('the smallest size is a list with names', list, await preset('gradients', 'Dusk').innerText())
  await shot('gradients-list')

  // ---------------------------------------------------------------- Patterns
  await tab('patterns')
  const drawn = await until(async () => (await background(preset('patterns', 'Bricks').or(preset('patterns', 'Checkerboard')).first())).startsWith('url('), 30)
  step('the patterns show as they look laid out', drawn)
  await preset('patterns', 'Checkerboard').dblclick()
  const pattern = await until(async () => (await top()).kind === 'fill' && (await layers()).length === before + 3, 20)
  await until(async () => near(await seen(5, 5), [255, 255, 255], 12) || near(await seen(5, 5), [0, 0, 0], 12), 10)
  const checks = await Promise.all([[600, 300], [608, 300], [616, 300], [624, 300]].map(([x, y]) => seen(x, y)))
  step('a double click adds a pattern fill layer', pattern && new Set(checks.map(String)).size > 1, say(checks))
  count = await history()
  await id('photo-patterns-group-Textures').click()
  await preset('patterns', 'Bricks').click()
  step('with a pattern fill layer selected a click changes it, one history step', await until(async () => (await history()) === count + 1, 20), `${count} -> ${await history()}`)
  await shot('patterns')

  // A pattern of the selection.
  await tool('RectMarquee')
  await drag([500, 200], [560, 240])
  await id('photo-patterns-new').click()
  await id('photo-presets-rename').fill('Corner')
  await page.keyboard.press('Enter')
  const made = await until(async () => (await patterns()).flat(2).includes('Corner'), 20)
  const size = (await answer('pattern.presets.list')).groups.flatMap((group) => group.patterns).find((one) => one.name === 'Corner')
  step('New makes a pattern of the selection', made && Math.abs(size.width - 60) <= 2 && Math.abs(size.height - 40) <= 2, say(size))
  await preset('patterns', 'Corner').click({ button: 'right' })
  await id('photo-patterns-menu-delete').click()
  step('and its menu deletes it', await until(async () => !(await patterns()).flat(2).includes('Corner'), 20))

  // ---------------------------------------------------------------- kept
  const kept = await gradients()
  await hand.reopen()
  const again = await until(async () => say(await gradients()) === say(kept), 60)
  step('the gradient library is there again in the next session', again && kept.at(-1)[1][0] === 'Dusk', say(kept.at(-1), (await gradients()).at(-1)))
  await tab('gradients')
  await id('photo-gradients-group-Mine').click({ button: 'right' })
  await id('photo-gradients-menu-reset').click()
  step('Restore Default Gradients brings the first library back', await until(async () => (await gradients()).flat(2).includes('Red 03') && !(await gradients()).flat(2).includes('Dusk'), 30))
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

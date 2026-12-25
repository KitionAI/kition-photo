// The Gradient by hand: node tests/gradient.mjs [chromium|webkit]
// A drag makes a gradient fill layer, and its gradient stays on the canvas: the ends, the line, the
// colour stops and the midpoints are dragged there, a click adds a stop, a double click colours one.
// Every step reads the layer's gradient from the engine and the colours from the screen.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, workspace, step, until, details, run, seen, press, release, drag, hover, click, at, tool, cursor, shot, settle } = hand
const primary = (await page.evaluate(() => navigator.platform)).startsWith('Mac') ? 'Meta' : 'Control'
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const history = async () => (await details()).history.length
const layers = async () => (await details()).layers
const gradient = async () => (await run('gradient.fill.get')).completed[0]?.result
const close = (a, b, reach = 2) => a.length === b.length && a.every((value, index) => Math.abs(value - b[index]) <= reach)
const places = (fill) => fill.stops.map(([location]) => Math.round(location * 100) / 100)
const doubleClick = async (x, y) => {
  const p = await at(x, y)
  await page.mouse.dblclick(p.x, p.y)
  await settle()
}

try {
  await tool('Gradient')
  const before = (await layers()).length
  const start = await history()

  await drag([200, 400], [1000, 400])
  const made = await gradient()
  step('a drag makes one gradient fill layer', (await layers()).length === before + 1 && (await history()) === start + 1 && close(made.from, [200, 400]) && close(made.to, [1000, 400]), say(made.from, made.to))
  // The middle of the line shows its midpoint, the way there only the picture.
  await until(async () => near(await seen(600, 400), [255, 255, 255], 20), 20)
  step('its gradient stays on the canvas: the midpoint is drawn on the line', near(await seen(600, 400), [255, 255, 255], 20), say(await seen(600, 400)))
  await shot('gradient-line')

  // ---------------------------------------------------------------- the ends and the line
  await hover(1000, 400)
  const overEnd = await cursor()
  await hover(800, 400)
  const overLine = await cursor()
  await hover(800, 600)
  step('the cursor says what a press takes', overEnd === 'grab' && overLine === 'copy' && (await cursor()) === 'crosshair', say(overEnd, overLine, await cursor()))

  let count = await history()
  await press([1000, 400], [900, 600])
  const during = await until(async () => close((await gradient()).to, [900, 600]), 30)
  await release()
  const ended = await gradient()
  step('an end follows the pointer, the picture with it', during && close(ended.to, [900, 600]) && close(ended.from, [200, 400]) && (await layers()).length === before + 1, say(ended.from, ended.to))
  step('and the drag is one history step', (await history()) === count + 1, `${count} -> ${await history()}`)
  await drag([900, 600], [980, 430], { keys: ['Shift'] })
  step('Shift holds the line to 45° steps', close((await gradient()).to.slice(1), [400], 1), say((await gradient()).to))
  const flat = await gradient()
  await drag([flat.from[0] + (flat.to[0] - flat.from[0]) * 0.3, 400], [flat.from[0] + (flat.to[0] - flat.from[0]) * 0.3 + 60, 500])
  const moved = await gradient()
  step('the line moves the whole gradient', close(moved.from, [flat.from[0] + 60, 500]) && close(moved.to, [flat.to[0] + 60, 500]), say(moved.from, moved.to))

  // ---------------------------------------------------------------- the stops
  const [from, to] = [moved.from[0], moved.to[0]]
  const x = (location) => from + (to - from) * location
  count = await history()
  await click(x(0.25), 500)
  step('a click on the line adds a colour stop there', close(places(await gradient()), [0, 0.25, 1], 0.01) && (await history()) === count + 1, say(places(await gradient())))
  await drag([x(0.25), 500], [x(0.6), 500])
  step('a stop slides along the line', close(places(await gradient()), [0, 0.6, 1], 0.01), say(places(await gradient())))
  await doubleClick(x(0.6), 500)
  const asked = await until(async () => (await kit.getByTestId('photo-color-dialog').count()) === 1, 20)
  if (asked) {
    await kit.getByTestId('photo-color-dialog-hex').fill('00c000')
    await kit.getByTestId('photo-color-dialog-ok').click()
    await settle()
  }
  const green = (await gradient()).stops[1][1]
  step('a double click on a stop asks for its colour', asked && green.rgb?.toLowerCase() === '#00c000', say(green))
  step('and the picture has it', near(await seen(x(0.6), 620), [0, 192, 0], 30), say(await seen(x(0.6), 620)))
  await shot('gradient-stops')
  await drag([x(0.3), 500], [x(0.45), 500])
  step('a midpoint moves between its stops', close([(await gradient()).midpoints[0]], [0.75], 0.02), say((await gradient()).midpoints))
  await drag([x(0.6), 500], [x(0.6), 640])
  step('a stop dragged off the line is deleted', close(places(await gradient()), [0, 1], 0.01), say(places(await gradient())))
  count = await history()
  await press([x(0), 500], [x(0.4), 300])
  await page.keyboard.press('Escape')
  await release()
  step('Escape puts the gradient back and leaves no step', close((await gradient()).from, [from, 500]) && (await history()) === count, say((await gradient()).from, count, await history()))

  // ---------------------------------------------------------------- the bar and a drag elsewhere
  await kit.getByTestId('photo-option-gradientStyle-radial').click()
  await settle()
  const radial = await gradient()
  step('the bar’s style changes the selected gradient', radial.style === 'radial' && (await layers()).length === before + 1, radial.style)
  await kit.getByTestId('photo-option-reverse').click()
  await settle()
  step('and so does Reverse', (await gradient()).reverse === true)
  await shot('gradient-radial')
  await drag([600, 700], [600, 850])
  const again = await gradient()
  step('a drag elsewhere draws the same gradient again', (await layers()).length === before + 1 && close(again.from, [600, 700]) && close(again.to, [600, 850]) && again.style === 'radial', say(again.from, again.to))
  await workspace.focus()
  await page.keyboard.press(`${primary}+z`)
  await settle()
  step('Undo takes the redraw back, on the canvas too', close((await gradient()).from, radial.from), say((await gradient()).from))

  // ---------------------------------------------------------------- another layer
  const pixels = (await layers()).find((layer) => layer.name === 'Layer 1')
  await kit.getByTestId(`photo-layer-${pixels.id}`).click()
  await settle()
  await hover(x(0), 500)
  step('with another layer selected there is no gradient to take', (await cursor()) === 'crosshair', await cursor())

  // ---------------------------------------------------------------- one drag right after another
  // No waiting in between: the engine is still making the first gradient when the next drag begins.
  const quick = async (...lines) => {
    for (const line of lines) {
      const [a, b] = [await at(...line[0]), await at(...line[1])]
      await page.mouse.move(a.x, a.y)
      await page.mouse.down()
      await page.mouse.move(b.x, b.y, { steps: 6 })
      await page.mouse.up()
    }
  }
  const quiet = async () => {
    for (let same = 0, last = '', tries = 0; same < 8 && tries < 200; tries += 1) {
      await page.waitForTimeout(100)
      const now = JSON.stringify([await history(), await gradient().catch(() => null)])
      same = now === last ? same + 1 : 0
      last = now
    }
  }
  count = await history()
  await quick([[200, 200], [800, 200]], [[200, 600], [1000, 600]], [[300, 700], [900, 700]])
  await quiet()
  const third = await gradient()
  step('three drags right after one another leave one gradient, the last one’s', (await layers()).length === before + 2 && (await history()) === count + 3 && close(third.from, [300, 700]) && close(third.to, [900, 700]), say(before, (await layers()).length, count, (await details()).history.slice(count), third.from, third.to))
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

// Gestures of the canvas's tools: node tests/canvas-gestures.mjs [chromium|webkit]
// The sign by a selection tool's cursor, shapes shown as they will be, the Eyedropper's drag and
// ring, the Clone Stamp's Aligned, and the brush resized on the canvas; read from the screen's
// colours and the document.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, workspace, step, until, details, run, view, seen, patch, press, release, drag, hover, click, at, tool, shot, settle } = hand
const say = (...values) => values.map((value) => JSON.stringify(value)).join(' ')
const history = async () => (await details()).history.length
const layers = async () => (await details()).layers
const badge = async () => {
  await page.waitForTimeout(120)
  const sign = kit.getByTestId('photo-selection-badge')
  return (await sign.count()) ? sign.getAttribute('data-mode') : null
}
const option = (name) => kit.getByTestId(`photo-option-${name}`).locator('input')
const setOption = async (name, value) => {
  await option(name).fill(String(value))
  await option(name).press('Enter')
  await workspace.focus()
}
const foreground = async () => (await run('session.inspect')).completed[0]?.result.foreground

try {
  // ---------------------------------------------------------------- the sign by the cursor
  await tool('RectMarquee')
  await hover(500, 300)
  const plain = await badge()
  await page.keyboard.down('Alt')
  const nothing = await badge()
  await page.keyboard.up('Alt')
  await page.keyboard.down('Shift')
  const adds = await badge()
  await page.keyboard.up('Shift')
  step('nothing selected: Shift adds, Alt has nothing to take from', plain === null && nothing === null && adds === 'add', say(plain, nothing, adds))
  await drag([400, 300], [460, 330], { keys: ['Alt'] })
  // Filled, the selection is a layer's area, which the document gives.
  const filled = (await run('layer.add', { kind: 'raster', name: 'Middle' })).completed[0].result.id
  await run('edit.fill', { id: filled, fill: { color: { rgb: '#000000' } } })
  await settle()
  const centred = (await layers()).find((layer) => layer.name === 'Middle').area
  step('Alt then draws the marquee from its middle', centred && Math.abs(centred.x - 340) <= 2 && Math.abs(centred.y - 270) <= 2 && Math.abs(centred.width - 120) <= 3 && Math.abs(centred.height - 60) <= 3, say(centred))
  await shot('selection-from-middle')
  await hover(700, 500)
  await page.keyboard.down('Alt')
  const takes = await badge()
  await page.keyboard.down('Shift')
  const keeps = await badge()
  await shot('badge')
  await page.keyboard.up('Shift')
  await page.keyboard.up('Alt')
  step('with a selection Alt subtracts and Shift with Alt intersects', takes === 'subtract' && keeps === 'intersect' && (await badge()) === null, say(takes, keeps))
  await page.keyboard.press(`${(await page.evaluate(() => navigator.platform)).startsWith('Mac') ? 'Meta' : 'Control'}+d`)
  await settle()

  // ---------------------------------------------------------------- shapes
  await tool('Triangle')
  const start = (await layers()).length
  const inside = [800, 180], corner = [712, 110]
  const before = await seen(...corner)
  await press([700, 100], [900, 300])
  const shown = [await seen(...inside), await seen(...corner)]
  await shot('triangle')
  await release()
  await hover(300, 700)
  const kept = [await seen(...inside), await seen(...corner)]
  step('a triangle shows as a triangle while it is dragged, as the release leaves it', near(shown[0], [0, 0, 0], 12) && near(shown[1], before, 12) && near(shown[0], kept[0], 12) && near(shown[1], kept[1], 12) && (await layers()).length === start + 1, say(before, shown, kept))
  await tool('Rectangle')
  await drag([300, 300], [340, 320], { keys: ['Alt'] })
  const middle = (await layers()).find((layer) => layer.name.startsWith('Rectangle')).area
  step('Alt draws a shape from its middle', Math.abs(middle.x - 260) <= 2 && Math.abs(middle.y - 280) <= 2 && Math.abs(middle.width - 80) <= 3 && Math.abs(middle.height - 40) <= 3, say(middle))
  await tool('Line')
  await setOption('weight', 20)
  await press([200, 500], [400, 530], { keys: ['Shift'] })
  const bar = [await seen(300, 494), await seen(380, 524)]
  await shot('line')
  await release(['Shift'])
  step('a line shows its weight and Shift’s level while it is dragged', near(bar[0], [0, 0, 0], 12) && !near(bar[1], [0, 0, 0], 40), say(bar))

  // ---------------------------------------------------------------- the Eyedropper
  await tool('Eyedropper')
  const yellow = await seen(920, 260), sky = await seen(620, 40)
  const { zoom } = await view()
  const ring = 15 / zoom
  await press([620, 40], [920, 260])
  await until(async () => near(await seen(920, 260 - ring), yellow, 14), 20)
  const above = await seen(920, 260 - ring), below = await seen(920, 260 + ring)
  await shot('eyedropper')
  step('the Eyedropper’s ring shows the new colour above and the one before below', near(above, yellow, 14) && near(below, [0, 0, 0], 14), say(above, below, yellow, sky))
  await release()
  const picked = (await foreground())?.rgb ?? (await foreground())
  await hover(300, 700)
  step('the colour follows the drag, and the ring goes with the release', near(await seen(920, 260 - ring), yellow, 14) && (await kit.getByTestId('photo-foreground').getAttribute('data-color') ?? '') !== '#000000', say(picked))

  // ---------------------------------------------------------------- the Clone Stamp's Aligned
  await run('layer.add', { kind: 'raster', name: 'Paint' })
  await settle()
  const paint = (await layers()).find((layer) => layer.name === 'Paint')
  await kit.getByTestId(`photo-layer-${paint.id}`).click()
  await tool('Brush')
  await setOption('size', 40)
  await setOption('hardness', 100)
  await kit.getByTestId('photo-colors-reset').click()
  await workspace.focus()
  // Two marks: the source is the first; the second lies 200 to its right.
  await drag([200, 640], [240, 640])
  await kit.getByTestId('photo-colors-swap').click()
  await workspace.focus()
  await drag([400, 640], [440, 640])
  await tool('CloneStamp')
  await setOption('size', 40)
  await setOption('hardness', 100)
  await click(220, 640, { keys: ['Alt'] })
  await press([620, 740], [630, 740])
  await shot('clone-source')
  const mark = await patch(230, 640, 2)
  await release()
  await drag([820, 740], [830, 740])
  const first = await seen(625, 740), second = await seen(825, 740)
  step('while it paints a crosshair shows where the Clone Stamp copies from', mark.some((rgb) => near(rgb, [255, 255, 255], 40)) && mark.some((rgb) => near(rgb, [0, 0, 0], 40)), say(mark.slice(10, 15)))
  step('Aligned: the second stroke goes on with the picture beside the source', near(first, [0, 0, 0], 20) && near(second, [255, 255, 255], 20), say(first, second))

  // ---------------------------------------------------------------- the colours trade places at once
  await tool('Brush')
  // The engine gets the swap, and what is asked after it, only after the stroke: the editor must not wait for its answer.
  await workspace.evaluate(() => {
    const post = Worker.prototype.postMessage
    const held = []
    let swaps = 0
    window.letSwapGo = () => {
      Worker.prototype.postMessage = post
      for (const send of held.splice(0)) send()
      return swaps
    }
    Worker.prototype.postMessage = function (message, ...rest) {
      const swap = message?.request?.command === 'tool.swapColors'
      if (swap) swaps += 1
      if (swap || held.length) held.push(() => post.call(this, message, ...rest))
      else post.call(this, message, ...rest)
    }
  })
  await kit.getByTestId('photo-colors-swap').click()
  await workspace.focus()
  await press([900, 640], [940, 640])
  await page.mouse.up()
  const swapsHeld = await workspace.evaluate(() => window.letSwapGo())
  await settle()
  // Inside the stroke, away from the cursor's ring round the pointer.
  const painted = await until(async () => near(await seen(904, 640), [0, 0, 0], 20), 20)
  step('a stroke right after the colours trade places paints with the new one', swapsHeld === 1 && painted, say(swapsHeld, await seen(904, 640)))

  // ---------------------------------------------------------------- the brush, resized on the canvas
  await tool('Brush')
  await setOption('size', 40)
  await setOption('hardness', 50)
  const steps = await history()
  await press([600, 400], [630, 400 + 60 / zoom], { keys: ['Control', 'Alt'] })
  await shot('brush-resize')
  const middleTint = await seen(600, 400)
  await release(['Control', 'Alt'])
  const size = Number(await option('size').inputValue()), hardness = Number(await option('hardness').inputValue())
  step('Ctrl and Alt with a drag change the brush: right is larger, down is harder', Math.abs(size - 100) <= 4 && Math.abs(hardness - 80) <= 2, say(size, hardness))
  step('it shows the tip where the press was, paints nothing and opens no menu', middleTint[0] > 120 && (await history()) === steps && (await kit.getByTestId('photo-canvas-menu').count()) === 0 && (await kit.getByTestId('photo-brush-picker').count()) === 0, say(middleTint, steps, await history()))
} catch (error) {
  step('the run finished', false, error instanceof Error ? (error.stack ?? error.message) : String(error))
} finally {
  process.exit((await hand.close()) ? 1 : 0)
}

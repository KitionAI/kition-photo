// The options bars' controls do what they say: node tests/option-bars.mjs [chromium|webkit]
// Every bar fits the window; the Move bar aligns; the stamps take a strength and a pattern; the
// airbrush builds up while the pointer rests; the shape bar's colours are the shape's; the Pen's
// path becomes a selection and a shape; Fill Screen leaves no margin.
import { near, openByHand } from './by-hand.mjs'

const which = process.argv[2] ?? 'chromium'
const hand = await openByHand(which)
const { page, kit, workspace, step, until, run, details, seen, press, release, drag, hover, click, tool, view, shot, settle } = hand
const field = (name) => kit.getByTestId(name)
const setNumber = async (name, value) => {
  const input = field(`photo-option-${name}`).locator('input')
  await input.fill(String(value))
  await input.press('Enter')
  await workspace.focus()
}
const newLayer = async () => {
  await field('photo-layer-new').click()
  await settle()
  await workspace.focus()
}

try {
  const { width, height } = await details()

  // ---------------------------------------------------------------- before the pointer was ever over the canvas
  await workspace.focus()
  const outside = await seen(40, height / 2)
  await page.keyboard.press('c')
  await until(async () => (await field('photo-option-width').count()) > 0, 30)
  await setNumber('width', 1)
  await setNumber('height', 1)
  step('the canvas shows a new crop frame although no pointer has been over it', await until(async () => !near(await seen(40, height / 2), outside, 24), 30), `${JSON.stringify(outside)} -> ${JSON.stringify(await seen(40, height / 2))}`)
  await field('photo-option-clear').click()
  await workspace.focus()
  await page.keyboard.press('Escape')
  await page.keyboard.press('v')

  // ---------------------------------------------------------------- they all fit
  const wide = []
  for (const id of ['Move', 'Crop', 'Brush', 'CloneStamp', 'PatternStamp', 'Gradient', 'PaintBucket', 'Pen', 'Type', 'Rectangle', 'Zoom']) {
    await tool(id)
    const [content, room] = await field('photo-options-bar').evaluate((bar) => [bar.scrollWidth, bar.clientWidth])
    if (content > room) wide.push(`${id} ${content} > ${room}`)
  }
  step('every bar fits a 1440 pixel window', wide.length === 0, wide.join(', '))

  await tool('Pen')
  await page.waitForTimeout(300)
  step("with no path in the document, the Pen's Selection, Mask and Shape wait", (await field('photo-option-makeSelection').isDisabled()) && (await field('photo-option-makeMask').isDisabled()) && (await field('photo-option-makeShape').isDisabled()))

  // ---------------------------------------------------------------- Move: align
  await tool('Move')
  const ellipse = (await details()).layers.find((layer) => layer.name === 'Ellipse 1')
  await kit.getByTestId(`photo-layer-${ellipse.id}`).click()
  await field('photo-menu-Select').click()
  await field('photo-cmd-edit.selectAll').click()
  await settle()
  await field('photo-option-layer.align.leftEdges').click()
  await settle()
  const aligned = (await details()).layers.find((layer) => layer.id === ellipse.id)
  step('Align left edges puts the layer at the selection\'s edge', Math.abs(aligned.area.x) <= 1 && aligned.area.y === ellipse.area.y, JSON.stringify(aligned.area))
  await field('photo-menu-Select').click()
  await field('photo-cmd-edit.deselectAll').click()
  await settle()

  // ---------------------------------------------------------------- the airbrush
  await newLayer()
  await tool('Brush')
  await setNumber('size', 60)
  await setNumber('flow', 5)
  const rest = async (x) => {
    await press([x, 700], [x, 700], { steps: 1 })
    await page.waitForTimeout(900)
    // Beside the middle, which the brush's cursor marks.
    const held = await seen(x + 14, 700)
    await release()
    return held
  }
  const plain = await rest(300)
  await field('photo-option-airbrush').click()
  await workspace.focus()
  const sprayed = await rest(500)
  const sum = (colour) => colour[0] + colour[1] + colour[2]
  step('with the airbrush on, the paint builds up while the pointer rests', sum(sprayed) < sum(plain) - 120, `${JSON.stringify(plain)} without, ${JSON.stringify(sprayed)} with`)
  await hover(20, 20)
  step('and the release keeps it', near(await seen(514, 700), sprayed, 30), JSON.stringify(await seen(514, 700)))
  await field('photo-option-airbrush').click()
  await setNumber('flow', 100)

  // ---------------------------------------------------------------- the Pattern Stamp's pattern and strength
  await newLayer()
  await tool('PatternStamp')
  const choices = field('photo-option-pattern')
  // A native list in WebKit, a button in Chromium.
  const chosen = () => choices.evaluate((node) => (node instanceof HTMLSelectElement ? node.selectedOptions[0]?.textContent : node.textContent) ?? '')
  step('the Pattern Stamp shows the pattern it paints', await until(async () => (await chosen()).trim().length > 0, 30), await chosen())
  await drag([600, 700], [640, 700])
  await setNumber('opacity', 30)
  await drag([800, 700], [840, 700])
  await hover(20, 20)
  const contrast = (colours) => Math.max(...colours.map(sum)) - Math.min(...colours.map(sum))
  const full = await hand.patch(620, 700, 12)
  const faint = await hand.patch(820, 700, 12)
  await shot('pattern-stamp')
  step('its Opacity thins the stamped pattern', contrast(full) > contrast(faint) * 1.8, `${contrast(full)} at 100 %, ${contrast(faint)} at 30 %`)
  await setNumber('opacity', 100)

  // ---------------------------------------------------------------- a shape's colours
  await tool('Rectangle')
  await setNumber('stroke', 12)
  await drag([700, 100], [800, 200])
  await hover(20, 20)
  const [inside, edge] = [await seen(750, 150), await seen(702, 150)]
  step('a shape fills with the Fill colour and strokes with the Stroke colour', near(inside, [0, 0, 0]) && near(edge, [255, 255, 255]), JSON.stringify([inside, edge]))
  await setNumber('stroke', 0)

  // ---------------------------------------------------------------- the Pen's path becomes something
  await tool('Pen')
  for (const point of [[100, 400], [300, 400], [200, 560], [100, 400]]) await click(...point)
  step('a closed path makes them ready', await until(async () => field('photo-option-makeSelection').isEnabled(), 30))
  const layers = (await details()).layers.length
  await field('photo-option-makeShape').click()
  step('Shape makes a shape layer of it', (await until(async () => (await details()).layers.length === layers + 1, 30)) && (await until(async () => near(await seen(200, 450), [0, 0, 0]), 30)))
  await field('photo-option-makeSelection').click()
  step('Selection selects it', await until(async () => (await details()).hasSelection, 30))
  await shot('pen')

  // ---------------------------------------------------------------- the view
  await tool('Hand')
  await field('photo-option-fitScreen').click()
  await page.waitForTimeout(400)
  const fitted = await view()
  await field('photo-option-fillScreen').click()
  await page.waitForTimeout(400)
  const filled = await view()
  const covers = width * filled.zoom >= filled.box.width - 1 && height * filled.zoom >= filled.box.height - 1
  step('Fill Screen covers the canvas with the image, Fit Screen shows all of it', covers && fitted.zoom < filled.zoom, `${fitted.zoom} -> ${filled.zoom}`)

  // ---------------------------------------------------------------- the Crop tool's ratio
  await field('photo-option-fitScreen').click()
  const whole = await details()
  /** Crops to the open frame, answers the size it made and takes it back. */
  const cropAndUndo = async () => {
    await field('photo-crop-apply').click()
    await until(async () => (await details()).width !== whole.width || (await details()).height !== whole.height, 40)
    const made = await details()
    await run('edit.undo', { scope: 'person' })
    await until(async () => (await details()).width === whole.width && (await details()).height === whole.height, 40)
    return { width: made.width, height: made.height }
  }
  const largest = (a, b) => {
    const scale = Math.min(whole.width / a, whole.height / b)
    return { width: Math.round(a * scale), height: Math.round(b * scale) }
  }
  const same = (a, b) => a.width === b.width && a.height === b.height
  await tool('Crop')
  step('the Crop tool starts with nothing to apply', await field('photo-crop-apply').isDisabled())
  await setNumber('width', 4)
  await setNumber('height', 5)
  step('a typed ratio shapes the open frame at once', await until(async () => field('photo-crop-apply').isEnabled(), 30))
  await field('photo-option-swapSize').click()
  await field('photo-option-swapSize').click()
  await shot('crop-ratio')
  const portrait = await cropAndUndo()
  step('it is the largest 4 : 5 of the picture, however often the ratio changed', same(portrait, largest(4, 5)), `${JSON.stringify(portrait)}, expected ${JSON.stringify(largest(4, 5))}`)
  await tool('Move')
  await tool('Crop')
  step('choosing the tool again starts with a frame of that ratio', (await field('photo-crop-apply').isEnabled()) && same(await cropAndUndo(), largest(4, 5)))
  await tool('Move')
  await tool('Crop')
  await field('photo-option-clear').click()
  await tool('Move')
  await tool('Crop')
  step('Clear frees it: the frame is the whole picture again', await field('photo-crop-apply').isDisabled())
} catch (error) {
  step('the script ran to its end', false, String(error.stack ?? error).split('\n').slice(0, 3).join(' '))
}
process.exit((await hand.close()) ? 1 : 0)

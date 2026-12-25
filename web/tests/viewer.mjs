// A viewer's screen (the image opened read-only, as an embedded viewer or an attachment preview
// opens it: dev.html?role=viewer): nothing on it invites editing. Nothing pops up on opening; the
// dock has only the panels that show the image (Layers, and Navigator, Histogram and Info from the
// Window menu), the Layers panel lists and selects layers with none of its editing controls; the
// canvas is the Hand tool's, whose right-click menu zooms, and the tools' letters choose nothing;
// the menus leave out the rows that edit; Delete, Backspace, Cmd+X and Cmd+V do nothing visible
// while Cmd+A and Cmd+C still select and copy. A person's mouse and keys only.
// node tests/viewer.mjs [chromium|webkit] [segment…]
import { openEditor } from './canvas-harness.mjs'
/** A readout's area {x, y, width, height} as [x, y, width, height], or null when it is left out. */
const xywh = (area) => (area ? [area.x, area.y, area.width, area.height] : null)

const which = process.argv[2] ?? 'chromium'
const asked = process.argv.slice(3)
const e = await openEditor(which, { query: 'role=viewer', clipboard: true })
const { page, kit, step, until, details, menuAt, menuLabels, click, drag, workspace, primary } = e

const toasts = () => kit.locator('.kui-toast')
const toastText = async () => (await toasts().allTextContents()).join(' | ')
/** What the host has of the image: each file's version, and how many changes it was told were unsaved. */
const written = () =>
  page.evaluate(() => ({
    files: [...window.devHost.files].map(([path, file]) => `${path}@${file.version}`).join(' '),
    dirty: window.devHost.changes.filter((change) => change.dirty).length,
  }))
/** The image's layers as the engine has them (order, name, visibility, opacity, blend, bounds). */
const layersNow = async () => JSON.stringify((await details()).layers.map((layer) => [layer.id, layer.name, layer.hidden, layer.opacity, layer.blend, xywh(layer.area)]))
const count = (testId) => kit.getByTestId(testId).count()
const none = async (testIds) => {
  const found = []
  for (const id of testIds) if ((await count(id)) > 0) found.push(id)
  return found
}
/** Nothing was written, nothing is unsaved, nothing popped up, and the layers are as they opened. */
const untouched = async (what) => {
  step(`${what}: nothing is written or unsaved`, JSON.stringify(await written()) === JSON.stringify(opened), JSON.stringify(await written()))
  step(`${what}: the layers are as they opened`, (await layersNow()) === layers)
  step(`${what}: nothing pops up`, (await toasts().count()) === 0, await toastText())
}

const opened = await written()
const layers = await layersNow()
// The sample's layers: Northern Lights (type, 4), Ellipse 1 (shape, 3), Layer 1 (2), Background (1).
const ellipse = (await details()).layers.find((layer) => layer.name === 'Ellipse 1')
const [ex, ey, ew, eh] = xywh(ellipse.area)
const centre = [ex + ew / 2, ey + eh / 2]
const VIEW_ROWS = ['Fit on Screen', '100%', '200%', 'Print Size', 'Zoom In', 'Zoom Out']

const segments = {
  async open() {
    step('the image is open read-only', (await kit.locator('.kui-app[data-view-only]').count()) === 1)
    // Well past what the editor does as an image opens (fonts, colours, the kept view).
    await page.waitForTimeout(1500)
    await untouched('opening')
    step('no tool rail and no tool options', (await kit.locator('[data-testid^="photo-tool-"]').count()) === 0 && (await count('photo-options-tool')) === 0)
    step('the Layers panel shows', await kit.getByTestId('photo-kit-layers').isVisible())
    const editing = await none(['color', 'swatches', 'gradients', 'patterns', 'properties', 'adjustments', 'character', 'paragraph', 'history', 'channels', 'paths'].map((tab) => `photo-dock-area-tab-${tab}`))
    step('the dock has no panel that edits the image or the tools', editing.length === 0, editing.join(' '))
    step('no brush outline on the canvas', (await count('photo-brush-cursor')) === 0)
  },

  async layers() {
    const controls = await none(['photo-layers-blend', 'photo-layers-opacity', 'photo-layers-fill', 'photo-layers-lock-all', 'photo-layers-lock-position', 'photo-layer-new', 'photo-layer-delete', 'photo-layers-style', 'photo-layers-mask', 'photo-layers-adjustment', 'photo-layers-group', 'photo-layers-link'])
    step('the Layers panel has no blend mode, opacity, fill, locks or footer buttons', controls.length === 0, controls.join(' '))
    step('the rows have no eye to press', (await kit.locator('[data-testid^="photo-layer-visibility-"], [data-testid^="photo-effect-visibility-"]').count()) === 0)
    step('a visible layer is marked as shown', await kit.getByTestId('photo-layer-shown-1').isVisible())
    step('the name search stays', await kit.getByTestId('photo-layers-search').isVisible())
    await kit.getByTestId('photo-layer-3').click()
    step('a click on a row selects its layer', await until(async () => (await details()).activeLayer === 3, 30))
    await kit.getByTestId('photo-layer-3').dblclick()
    await page.waitForTimeout(400)
    step('a double click renames nothing and opens nothing', (await count('photo-layer-rename')) === 0 && (await kit.locator('.kui-dialog').count()) === 0)
    await kit.getByTestId('photo-layer-3').click({ button: 'right' })
    await page.waitForTimeout(400)
    step('a right click on a row opens no layer menu', (await kit.locator('[data-testid^="photo-layers-menu-"]').count()) === 0)
    await page.keyboard.press('Escape')
    await kit.getByTestId('photo-layer-3').focus()
    await page.keyboard.press('F2')
    await page.keyboard.press('Alt+ArrowUp')
    await page.waitForTimeout(400)
    step('F2 renames nothing', (await count('photo-layer-rename')) === 0)
    await untouched('the Layers panel')
  },

  async canvas() {
    await workspace.focus()
    await menuAt(...centre)
    const rows = await menuLabels()
    step('the canvas\'s right-click menu only zooms', JSON.stringify(rows) === JSON.stringify(VIEW_ROWS), rows.join(' | '))
    step('no brush preset picker', (await count('photo-brush-picker')) === 0)
    await page.keyboard.press('Escape')
    await until(async () => (await count('photo-canvas-menu')) === 0, 20)
    // The tools' letters choose no tool: the canvas stays the Hand tool's.
    await workspace.focus()
    for (const letter of ['b', 'v', 't', 'm', 'e', 'p']) await page.keyboard.press(letter)
    await menuAt(...centre)
    const after = await menuLabels()
    step('after the tools\' letters the menu still only zooms', JSON.stringify(after) === JSON.stringify(VIEW_ROWS), after.join(' | '))
    await page.keyboard.press('Escape')
    await until(async () => (await count('photo-canvas-menu')) === 0, 20)
    step('no brush outline', (await count('photo-brush-cursor')) === 0)
    // A drag over a layer moves nothing; a double click on the type edits no text.
    await drag(centre, [centre[0] + 120, centre[1] + 60])
    await click(300, 650, { clickCount: 2 })
    await page.waitForTimeout(500)
    step('a double click on the type opens no text editing', (await kit.locator('textarea, [data-testid="photo-text-field"]').count()) === 0)
    // The rulers measure; a drag out of one makes no guide (guides are the image's).
    await workspace.focus()
    await page.keyboard.press(`${primary}+r`)
    step('Cmd+R shows the rulers', await until(() => kit.getByTestId('photo-ruler-top').isVisible(), 30))
    const guides = await workspace.getAttribute('data-guides')
    const ruler = await kit.getByTestId('photo-ruler-top').boundingBox()
    const into = await e.at(600, 400)
    await page.mouse.move(ruler.x + ruler.width / 2, ruler.y + ruler.height / 2)
    await page.mouse.down()
    await page.mouse.move(into.x, into.y, { steps: 10 })
    await page.mouse.up()
    await page.waitForTimeout(400)
    step('a drag out of a ruler makes no guide', (await workspace.getAttribute('data-guides')) === guides, String(await workspace.getAttribute('data-guides')))
    await workspace.focus()
    await page.keyboard.press(`${primary}+r`)
    await page.keyboard.press(`${primary}+KeyT`)
    await page.waitForTimeout(400)
    await page.keyboard.press('Enter')
    await untouched('the canvas')
  },

  async menus() {
    await kit.getByTestId('photo-menu-Window').click()
    await until(() => kit.getByTestId('photo-control-window.panel.layers').isVisible(), 30)
    const windowRows = await none([
      ...['color', 'swatches', 'gradients', 'patterns', 'properties', 'adjustments', 'character', 'paragraph', 'history', 'channels', 'paths'].map((tab) => `photo-control-window.panel.${tab}`),
      'photo-control-window.toolbar',
      'photo-control-window.options',
      'photo-window-brush-settings',
      'photo-window-brushes',
    ])
    step('the Window menu has no row for a panel or bar that edits', windowRows.length === 0, windowRows.join(' '))
    await kit.getByTestId('photo-control-window.panel.navigator').click()
    step('Window › Navigator shows the Navigator', await until(() => kit.getByTestId('photo-dock-area-tab-navigator').isVisible(), 30))
    await kit.getByTestId('photo-menu-View').click()
    await until(() => kit.getByTestId('photo-control-view.zoomIn').isVisible(), 30)
    const view = await none(['view.newGuide', 'view.clearGuides', 'view.newGuideLayout', 'view.newGuidesFromShape', 'view.lockSlices', 'view.clearSlices'].map((command) => `photo-cmd-${command}`))
    step('the View menu has no row that edits guides or slices', view.length === 0, view.join(' '))
    await page.keyboard.press('Escape')
    await untouched('the menus')
  },

  async keys() {
    await kit.getByTestId('photo-layer-1').click()
    await until(async () => (await details()).activeLayer === 1, 30)
    await workspace.focus()
    await page.keyboard.press('Delete')
    await page.keyboard.press('Backspace')
    for (const key of ['BracketLeft', 'BracketRight', 'x', 'd', 'q', '5']) await page.keyboard.press(key)
    await page.waitForTimeout(400)
    step('the tools\' keys do not enter Quick Mask', !(await details()).quickMask)
    await page.keyboard.press(`${primary}+KeyA`)
    step('Cmd+A selects the whole image', await until(async () => (await details()).hasSelection, 30))
    const history = (await details()).history.length
    await page.keyboard.press(`${primary}+KeyX`)
    await page.keyboard.press(`${primary}+KeyV`)
    await page.waitForTimeout(500)
    step('Cmd+X and Cmd+V do nothing', (await details()).history.length === history && (await details()).hasSelection)
    if (which === 'chromium') {
      const frame = page.frames().find((candidate) => candidate !== page.mainFrame())
      await frame.evaluate(() => navigator.clipboard.writeText('').catch(() => undefined))
      await workspace.focus()
      await page.keyboard.press(`${primary}+KeyC`)
      const copied = await until(() => frame.evaluate(async () => (await navigator.clipboard.read()).some((item) => item.types.includes('image/png'))), 50)
      step('Cmd+C copies the selection as a picture', copied)
    } else {
      await page.keyboard.press(`${primary}+KeyC`)
      await page.waitForTimeout(400)
    }
    await untouched('the keys')
  },
}

try {
  for (const name of asked.length ? asked : Object.keys(segments)) {
    if (!segments[name]) throw new Error(`no segment ${name}`)
    await segments[name]()
  }
  await e.finish()
} catch (error) {
  await e.fail(error)
}

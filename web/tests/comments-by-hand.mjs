// Comments by hand (comments-by-hand-1216, rules H1-H10): a person selects something in an image
// and comments on exactly that, with the real mouse and keyboard, through the development host
// (its sample, `public/sample/Sample.psd`: the type layer "Northern Lights", the shape layer
// "Ellipse 1", "Layer 1" and the Background). Commands only read the state back for a check
// (`comment.list`, inspect, `text.info`, `text.caret`).
//
//   node tests/comments-by-hand.mjs <chromium|webkit> [--record <dir>]
//
// Without --record it is a test: every check must pass (exit status 1 otherwise). With --record it
// goes on after a failed check, takes a PNG of the 1440x900 page after each step into <dir> and
// writes <dir>/result.json. A check that needs what the installed @kition/sdk lacks is skipped and
// says so (found from the installed package, not from its version). Needs the engine and fonts
// built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { execFileSync } from 'node:child_process'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const recordAt = process.argv.indexOf('--record')
const record = recordAt > 0 ? resolve(process.argv[recordAt + 1] ?? 'test-results/comments-by-hand') : null
if (record) mkdirSync(record, { recursive: true })
const commit = (() => {
  if (process.env.KIT_COMMIT) return process.env.KIT_COMMIT
  try {
    return execFileSync('git', ['rev-parse', 'HEAD'], { cwd: fileURLToPath(new URL('..', import.meta.url)), encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim()
  } catch {
    return 'unknown'
  }
})()
/** Whether the installed @kition/sdk has the shared comment additions of its next release (the selection's button). */
const sdkNext = (() => {
  try {
    const types = readFileSync(fileURLToPath(new URL('../node_modules/@kition/sdk/dist/types/kit-editor/src/index.d.ts', import.meta.url)), 'utf8')
    return /CommentSelectionButton/.test(types)
  } catch {
    return false
  }
})()

const server = await createServer({ configFile: fileURLToPath(new URL('../vite.config.ts', import.meta.url)), server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const context = await browser.newContext({ viewport: { width: 1440, height: 900 } })
context.setDefaultTimeout(15000)
const page = await context.newPage()
// Autosave off: the steps save by hand.
await page.addInitScript(() => window.localStorage.setItem('kit.photo.autosave', 'off'))
const errors = []
page.on('pageerror', (error) => errors.push(error.message))
const kit = page.frameLocator('#kit')
const mod = (await page.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform))) ? 'Meta' : 'Control'
const NEW_COMMENT_KEY = `${mod}+Alt+KeyM`

/** A failed check: the step ends with this note (in a test, the run fails). */
class Check extends Error {
  constructor(note, status = 'fail') {
    super(note)
    this.status = status
  }
}
const check = (ok, note, status = 'fail') => {
  if (!ok) throw new Check(note, status)
}
const steps = []
let current = null
/** A check the installed SDK cannot pass yet: said, and noted in the step, not failed. */
function skip(name, reason) {
  console.log(`  SKIP ${which} ${current?.id ?? '-'} ${name} - ${reason}`)
  current?.skipped.push(`${name}: ${reason}`)
}
/** A picture of this moment of the step, `<id>-<what>.png`; `main`: the step's picture (its `shot`). */
async function snap(what, main = false) {
  if (!record || !current) return
  // What the step opened has finished appearing (a popover fades in).
  await page.waitForTimeout(500)
  const name = `${current.id}-${what}.png`
  await page.screenshot({ path: join(record, name) }).catch(() => undefined)
  if (main) current.shot = name
}
async function step(id, rule, title, run) {
  let status = 'pass'
  let note
  current = { id, shot: null, skipped: [] }
  try {
    await run()
  } catch (error) {
    status = error instanceof Check ? error.status : 'fail'
    note = error instanceof Check ? error.message : `error: ${String(error?.message ?? error).split('\n')[0]}`
  }
  // No step ends with an error shown to the person ("The command failed").
  const failedToast = kit.locator('.kui-toast[data-level="error"]')
  if (status === 'pass' && (await visible(failedToast))) {
    status = 'fail'
    note = `an error shows: ${(await failedToast.first().textContent())?.trim()}`
  }
  if (status === 'pass' && current.skipped.length) note = `skipped: ${current.skipped.join('; ')}`
  let shot = current.shot
  if (record && !shot) {
    shot = `${id}.png`
    await page.waitForTimeout(500)
    await page.screenshot({ path: join(record, shot) }).catch(() => undefined)
  }
  current = null
  steps.push({ id, rule, title, status, ...(note ? { note } : {}), ...(record ? { shot } : {}) })
  console.log(`${status.toUpperCase()} ${which} ${id}${note ? ` - ${note}` : ''}`)
}

const until = async (test, tries = 60) => {
  for (let i = 0; i < tries; i += 1) {
    if (await test().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const visible = async (locator) => (await locator.count()) > 0 && (await locator.first().isVisible())
const boxOf = async (locator) => ((await visible(locator)) ? locator.first().boundingBox() : null)
const near = (a, b, by = 3) => Math.abs(a - b) <= by
const overlaps = (a, b) => a && b && a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height

const ai = (list) => page.evaluate(async (list) => window.devHost.connection().ai.run(list, false, { origin: 'system' }), list)
const read = async (command, params = {}) => (await ai([{ command, params }])).completed?.[0]?.result ?? null
const details = async () => {
  const answer = await page.evaluate(async () => window.devHost.connection().ai.inspect({ origin: 'system' }))
  return answer.details ?? answer
}
/** comment.list's threads, their ids bare (the agent's `thread:` taken off), as the editor names them. */
const threads = async () =>
  ((await read('comment.list'))?.threads ?? []).map((thread) => ({ ...thread, id: String(thread.id).replace(/^thread:/, '') }))
const threadOf = async (id) => (await threads()).find((thread) => thread.id === id) ?? null
/** The layers as the engine lists them, flattened, with their area as {x, y, width, height}. */
const layers = async () => {
  const out = []
  const walk = (list) => {
    for (const layer of list ?? []) {
      out.push(layer)
      walk(layer.children)
    }
  }
  walk((await details()).layers)
  return out
}
const layerNamed = async (name) => (await layers()).find((layer) => layer.name === name) ?? null
const workspace = kit.getByTestId('photo-workspace')
const surface = kit.getByTestId('kit-canvas-surface')
const view = async () => {
  const [zoom, x, y] = (await workspace.getAttribute('data-view')).split(' ').map(Number)
  return { zoom, x, y, box: await surface.boundingBox() }
}
/** The page point of image point (x, y). */
const screen = async (x, y) => {
  const v = await view()
  return { x: v.box.x + (x - v.x) * v.zoom, y: v.box.y + (y - v.y) * v.zoom }
}
/** The image point under page point (x, y). */
const imageAt = async (x, y) => {
  const v = await view()
  return { x: v.x + (x - v.box.x) / v.zoom, y: v.y + (y - v.box.y) / v.zoom }
}
/** A layer's area on the page, in page pixels. */
const screenArea = async (name) => {
  const area = (await layerNamed(name))?.area
  if (!area) return null
  const a = await screen(area.x, area.y)
  const c = await screen(area.x + area.width, area.y + area.height)
  return { x: a.x, y: a.y, width: c.x - a.x, height: c.y - a.y }
}
const centreOf = async (name) => {
  const b = await screenArea(name)
  return { x: b.x + b.width / 2, y: b.y + b.height / 2 }
}
const tool = () => kit.getByTestId('photo-options-tool').getAttribute('data-tool')
/** Chooses a tool by its key, as a person does. */
async function pick(key, id) {
  await workspace.focus()
  await page.keyboard.press(key)
  return until(async () => (await tool()) === id, 20)
}
const panel = kit.getByTestId('photo-comments-panel')
const composer = kit.getByTestId('photo-comments-panel-composer-input')
const newThread = kit.getByTestId('photo-comments-panel-new-thread')
const marker = (thread) => kit.getByTestId(`photo-comment-marker-${thread}`)
const popover = (thread) => kit.getByTestId(`photo-comment-marker-${thread}-popover`)
const panelRow = (thread) => kit.locator(`[data-testid="photo-comments-panel-thread"][data-thread="${thread}"]`)
const pending = kit.getByTestId('photo-comment-pending')
const placeMode = kit.getByTestId('photo-comment-place')
const typeEditor = kit.getByTestId('photo-type-editor')
/** Where a thread's pin points (its bottom-left corner), in page pixels; null without a pin. */
const pinAt = async (thread) => {
  const box = await boxOf(marker(thread))
  return box ? { x: box.x, y: box.y + box.height } : null
}
/** Whether the thread's pin is at the layer's top-right corner. */
const pinOnCorner = async (thread, name) => {
  const pin = await pinAt(thread)
  const area = (await layerNamed(name))?.area
  if (!pin || !area) return false
  const spot = await screen(area.x + area.width, area.y)
  return near(pin.x, spot.x) && near(pin.y, spot.y)
}
async function showPanel(shown) {
  if ((await visible(panel)) === shown) return
  const button = kit.getByTestId('photo-comments')
  if (!(await visible(button))) return
  await button.click()
  await until(async () => (await visible(panel)) === shown, 30)
}
/** Starts a thread from the panel's New. */
async function panelNew() {
  await showPanel(true)
  const start = (await kit.getByTestId('photo-comments-panel-new').count()) ? kit.getByTestId('photo-comments-panel-new') : kit.getByTestId('photo-comments-panel-empty-new')
  if (await visible(start)) await start.click()
}
/** Types a comment in the open field and sends it with Mod+Enter. */
async function send(text) {
  const focused = await composer.evaluate((node) => node === node.ownerDocument.activeElement).catch(() => false)
  if (!focused) await composer.click()
  await page.keyboard.type(text)
  await page.keyboard.press(`${mod}+Enter`)
}
/** Cancels an open comment field (Escape in it), and a place still asked for. */
async function cancelField() {
  if (await visible(composer)) {
    const focused = await composer.evaluate((node) => node === node.ownerDocument.activeElement).catch(() => false)
    if (!focused) await composer.click()
    await page.keyboard.press('Escape')
  }
  if (await visible(placeMode)) await page.keyboard.press('Escape')
  await until(async () => !(await visible(composer)) && !(await visible(placeMode)), 20)
}
/** Opens the canvas menu at a page point; answers its New Comment row, or null. */
async function canvasRow(x, y) {
  await page.mouse.click(x, y, { button: 'right' })
  await kit.getByTestId('photo-canvas-menu').first().waitFor({ timeout: 3000 }).catch(() => undefined)
  const row = kit.getByTestId('photo-canvas-menu-comment')
  return (await visible(row)) ? row : null
}
/** Opens a layer row's menu; answers its New Comment row, or null. */
async function layerRow(id) {
  await kit.getByTestId(`photo-layer-${id}`).click({ button: 'right' })
  await kit.getByTestId('photo-layers-menu').first().waitFor({ timeout: 3000 }).catch(() => undefined)
  const row = kit.getByTestId('photo-layers-menu-comment')
  return (await visible(row)) ? row : null
}
async function closeMenu() {
  if (await visible(kit.locator('[role="menu"]'))) await page.keyboard.press('Escape')
  await until(async () => !(await visible(kit.locator('[role="menu"]'))), 10)
}
/** A press on a layer's row in the Layers panel: it is the selected layer. */
async function selectLayer(name) {
  const layer = await layerNamed(name)
  await kit.getByTestId(`photo-layer-${layer.id}`).click()
  await until(async () => (await details()).activeLayer === layer.id, 30)
  return layer
}
/** Select › Deselect, then Select › Deselect Layers, from the menu bar: nothing is selected. */
async function selectNothing() {
  for (const row of ['photo-cmd-edit.deselectAll', 'photo-cmd-select.deselectLayers']) {
    await kit.getByTestId('photo-menu-Select').click()
    const item = kit.getByTestId(row)
    if (await until(async () => visible(item), 20)) {
      if (await item.isEnabled().catch(() => false)) await item.click()
      else await page.keyboard.press('Escape')
    } else await page.keyboard.press('Escape')
    await closeMenu()
  }
  await until(async () => (await details()).activeLayer == null, 20)
}
/** The view at a zoom of the whole image (View › Fit on Screen, by its keys). */
async function fit() {
  await workspace.focus()
  await page.keyboard.press(`${mod}+0`)
  await page.waitForTimeout(300)
}
async function save() {
  await workspace.focus()
  await page.keyboard.press(`${mod}+s`)
  return until(async () => page.evaluate(() => window.devHost.changes.at(-1)?.dirty === false), 80)
}
async function openPhoto(role) {
  // The host keeps the document's KDM state, as Kition Desktop does (`?kdm-state=1`).
  const query = new URLSearchParams({ locale: 'en-US', 'kdm-state': '1', ...(role ? { role } : {}) })
  if (page.url().startsWith(origin)) {
    await page.evaluate(async (search) => {
      history.replaceState(null, '', `${location.pathname}?${search}`)
      await window.devHost.reload()
    }, query.toString())
  } else {
    await page.goto(`${origin}/dev.html?${query}`)
  }
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await workspace.waitFor({ timeout: 60000 })
  await until(async () => (await workspace.getAttribute('data-view')) != null, 200)
  await page.waitForTimeout(800)
}
/** The middle of characters `start`..`end` of a type layer, in image pixels (the engine's carets). */
async function wordMiddle(layer, start, end) {
  const [a] = (await read('text.caret', { layer, index: start }))?.segment ?? []
  const [b, bottom] = (await read('text.caret', { layer, index: end }))?.segment ?? []
  if (!a || !b) return null
  return { x: (a[0] + b[0]) / 2, y: (a[1] + bottom[1]) / 2 }
}
const editedSelection = async () => {
  if (!(await visible(typeEditor))) return null
  const text = await typeEditor.getAttribute('data-text')
  const [a, b] = ((await typeEditor.getAttribute('data-selection')) ?? '').split(' ').map(Number)
  return [...(text ?? '')].slice(Math.min(a, b), Math.max(a, b)).join('')
}

const TYPE = 'Northern Lights'
const WORD = 'Lights'
const SHAPE = 'Ellipse 1'
let typeLayer = null
let posted = null
let words = null

try {
  await openPhoto(null)
  typeLayer = await layerNamed(TYPE)

  await step('1-select', ['H1'], 'With the Type tool, double-click the word "Lights" of the type layer "Northern Lights"', async () => {
    check(typeLayer, `the sample has no type layer ${TYPE}`)
    await fit()
    check(await pick('t', 'Type'), 'the Type tool cannot be chosen with T')
    const text = (await read('text.info', { layer: typeLayer.id }))?.text ?? ''
    const start = [...text].join('').indexOf(WORD)
    check(start >= 0, `the type layer does not say ${WORD}: ${JSON.stringify(text)}`)
    const middle = await wordMiddle(typeLayer.id, start + 1, start + WORD.length - 1)
    check(middle, 'the word cannot be found on the canvas')
    const at = await screen(middle.x, middle.y)
    await page.mouse.dblclick(at.x, at.y)
    check(await until(async () => (await editedSelection())?.length > 0, 50), 'double-clicking the word does not select it')
    words = await editedSelection()
    check(words === WORD, `the double click selected ${JSON.stringify(words)}, not ${JSON.stringify(WORD)}`)
  })

  await step('2-start', ['H3', 'H4', 'H1'], 'Start a comment from the right-click menu on the selected word', async () => {
    const middle = await wordMiddle(typeLayer.id, TYPE.indexOf(WORD) + 1, TYPE.indexOf(WORD) + WORD.length - 1)
    const at = await screen(middle.x, middle.y)
    const row = await canvasRow(at.x, at.y)
    await snap('menu')
    let missing = null
    if (row) await row.click()
    else {
      missing = 'the menu on the selected word has no New Comment row (the shortcut was used to go on)'
      await closeMenu()
      await page.keyboard.press(NEW_COMMENT_KEY)
      if (!(await until(async () => visible(composer), 20))) await panelNew()
    }
    check(await until(async () => visible(composer), 30), 'no comment field opened')
    await snap('field', true)
    const quote = newThread.locator('.kui-comment-quote')
    const shownQuote = (await until(async () => visible(quote), 20)) ? (await quote.textContent())?.trim() : null
    check(shownQuote === words, `the field does not show the quoted words (${JSON.stringify(shownQuote)})`)
    check(await until(async () => visible(pending), 20), 'the type layer is not marked while the comment is written')
    const mark = await boxOf(pending)
    const area = await screenArea(TYPE)
    check(mark && overlaps(mark, area), `the mark is not on the type layer: ${JSON.stringify({ mark, area })}`)
    if (missing) throw new Check(missing, 'missing')
  })

  await step('3-posted', ['H1', 'H5'], 'Type a sentence and send it, then close the panel', async () => {
    const before = new Set((await threads()).map((t) => t.id))
    if (!(await visible(composer))) await panelNew()
    await send('Lights could be a little brighter.')
    check(await until(async () => (await threads()).some((t) => !before.has(t.id))), 'the comment was not posted')
    posted = (await threads()).find((t) => !before.has(t.id))
    await showPanel(false)
    // The type edit the double click started: nothing was typed in it.
    if (await visible(typeEditor)) {
      await workspace.focus()
      await page.keyboard.press('Escape')
    }
    check(posted.anchor.ids?.length === 1 && posted.anchor.ids[0] !== 'image', `the thread is not on the type layer: ${JSON.stringify(posted.anchor)}`)
    check(posted.anchor.quote === words, `the thread does not carry the quoted word: ${JSON.stringify(posted.anchor)}`)
    check(await until(async () => pinOnCorner(posted.id, TYPE), 30), `no pin at the type layer's top-right corner (${JSON.stringify({ pin: await pinAt(posted.id), area: (await layerNamed(TYPE))?.area, anchor: posted.anchor })})`)
    check(!(await visible(pending)), 'the place is still marked as pending after sending')
  })

  await step('4-mark-press', ['H6'], 'Press the pin', async () => {
    check(posted, 'no thread to press')
    await showPanel(false)
    check(await visible(marker(posted.id)), 'there is no pin to press', 'missing')
    await marker(posted.id).click()
    const beside = popover(posted.id)
    if (!(await until(async () => visible(beside), 20))) {
      const opened = await visible(panel)
      await snap('thread', true)
      throw new Check(opened ? 'the pin opens the panel, not the thread beside it' : 'pressing the pin shows nothing')
    }
    await snap('thread', true)
    const shown = await boxOf(beside)
    const area = await screenArea(TYPE)
    check(!overlaps(shown, area), `the thread covers the layer it is about: ${JSON.stringify({ thread: shown, layer: area })}`)
    check((await beside.textContent()).includes('Lights could be a little brighter.'), 'the thread beside the pin has not its comment')
    await page.keyboard.press('Escape')
    await until(async () => !(await visible(beside)), 20)
  })

  await step('5-panel-to-place', ['H7', 'H5'], 'Zoom in on another corner of the image, then select the thread in the panel with the mouse', async () => {
    check(posted, 'no thread to select')
    await showPanel(false)
    // Zoom in at the image's bottom-right corner: the pin leaves the view.
    const { width, height } = await details()
    const zoom = kit.getByTestId('kit-zoom')
    await zoom.fill('800')
    await zoom.press('Enter')
    await page.waitForTimeout(300)
    const corner = await screen(width - 4, height - 4)
    const v = await view()
    const dx = corner.x - (v.box.x + v.box.width / 2)
    const dy = corner.y - (v.box.y + v.box.height / 2)
    // Scroll the view there with the wheel, as a person does.
    for (let i = 0; i < 40 && (Math.abs(dx) > 1 || Math.abs(dy) > 1); i += 1) {
      const now = await screen(width - 4, height - 4)
      const left = now.x - (v.box.x + v.box.width / 2)
      const down = now.y - (v.box.y + v.box.height / 2)
      if (Math.abs(left) < 50 && Math.abs(down) < 50) break
      await page.mouse.move(v.box.x + v.box.width / 2, v.box.y + v.box.height / 2)
      await page.mouse.wheel(Math.max(-600, Math.min(600, left)), Math.max(-600, Math.min(600, down)))
      await page.waitForTimeout(60)
    }
    check(await until(async () => (await pinAt(posted.id)) === null, 20), 'the pin is still in view after zooming in elsewhere')
    await snap('away')
    await showPanel(true)
    const row = panelRow(posted.id)
    check(await visible(row), 'the thread is not listed in the panel')
    await row.click()
    check(
      await until(async () => {
        const pin = await pinAt(posted.id)
        const area = await surface.boundingBox()
        return pin && pin.x > area.x && pin.x < area.x + area.width && pin.y > area.y && pin.y < area.y + area.height
      }, 40),
      'the pin is not in view after selecting the thread',
    )
    await snap('back', true)
    check((await marker(posted.id).first().getAttribute('data-selected')) !== null, 'the pin is not drawn stronger')
  })

  await step('6-edit-follows', ['H8'], 'Drag the type layer with the Move tool, then delete it from the Layers panel, then undo', async () => {
    check(posted, 'no thread to follow')
    await showPanel(false)
    await fit()
    await selectLayer(TYPE)
    check(await pick('v', 'Move'), 'the Move tool cannot be chosen with V')
    // Auto-Select off: the drag moves the selected layer wherever it starts.
    const autoSelect = kit.getByTestId('photo-option-autoSelect')
    if (await autoSelect.isChecked().catch(() => false)) await autoSelect.click()
    const from = await centreOf(TYPE)
    const before = (await layerNamed(TYPE)).area
    await page.mouse.move(from.x, from.y)
    await page.mouse.down()
    for (let i = 1; i <= 10; i += 1) await page.mouse.move(from.x + 8 * i, from.y - 4 * i)
    await page.mouse.up()
    check(await until(async () => (await layerNamed(TYPE)).area.x !== before.x, 30), 'the type layer did not move')
    check(await until(async () => pinOnCorner(posted.id, TYPE), 30), `the pin does not follow the type layer when it is dragged (${JSON.stringify({ pin: await pinAt(posted.id), area: (await layerNamed(TYPE))?.area, anchor: (await threadOf(posted.id))?.anchor })})`)
    await snap('moved')
    // Deleted: the thread stays, marked as having lost its place.
    await kit.getByTestId('photo-layer-delete').click()
    check(await until(async () => (await layerNamed(TYPE)) == null, 30), 'the type layer was not deleted')
    check(await until(async () => (await threadOf(posted.id))?.orphaned === true), `with the layer deleted the thread is not orphaned: ${JSON.stringify(await threadOf(posted.id))}`)
    check(await until(async () => !(await visible(marker(posted.id))), 30), 'a pin is still drawn for a deleted layer')
    await showPanel(true)
    check(await until(async () => visible(kit.locator(`[data-testid="photo-comments-panel-thread"][data-thread="${posted.id}"][data-orphaned]`)), 30), 'the panel does not show the thread as having lost its place')
    await snap('gone', true)
    await showPanel(false)
    await workspace.focus()
    await page.keyboard.press(`${mod}+z`)
    check(await until(async () => (await threadOf(posted.id))?.orphaned !== true && (await layerNamed(TYPE)) != null), 'undo does not put the thread back on its layer')
    check(await until(async () => pinOnCorner(posted.id, TYPE), 30), 'undo does not bring the pin back')
  })

  // Saved now, for the next people to open.
  await save()
  const kept = (await threads()).map(({ id, anchor, resolved, orphaned }) => ({ id, anchor, resolved, orphaned: orphaned === true }))

  // The thread the commenter posts in step 7: it lives in the host's stored KDM state alone (a
  // read-only document's file is never written), and is there again after reopening (step 8).
  let theirs = null
  await step('7-commenter', ['H9', 'H3'], "Reopen as a person who may only comment; select the ellipse's layer, start a comment from its row's menu, send it", async () => {
    await openPhoto('commenter')
    const shape = await selectLayer(SHAPE).catch(() => null)
    check(shape && (await details()).activeLayer === shape.id, 'a person who may only comment cannot select a layer')
    const row = await layerRow(shape.id)
    await snap('menu')
    let missing = null
    if (row) await row.click()
    else {
      missing = "the layer row's menu has no New Comment row for a person who may only comment (the panel's New was used to go on)"
      await closeMenu()
      await panelNew()
    }
    check(await until(async () => visible(composer), 30), 'no comment field opened')
    if (!(await until(async () => visible(pending), 20))) missing ??= 'the layer is not marked while the comment is written'
    const before = (await threads()).length
    await send('Who chose this colour?')
    check(await until(async () => (await threads()).length === before + 1), 'the comment was not posted')
    const mine = (await threads()).find((t) => t.comments[0]?.body === 'Who chose this colour?')
    theirs = mine ?? null
    await showPanel(false)
    check(mine && mine.anchor.ids?.length === 1 && mine.anchor.ids[0] !== 'image', `the thread is not on the layer: ${JSON.stringify(mine?.anchor)}`)
    check(await until(async () => pinOnCorner(mine.id, SHAPE), 30), "the commenter's thread has no pin at the layer's corner")
    await snap('posted', true)
    // The menu on the image: a thread at the point pressed.
    await fit()
    const blank = await centreOf('Background')
    const pressed = { x: blank.x - 200, y: blank.y + 150 }
    // The image point pressed: the view moves aside when the comments panel opens.
    const want = await imageAt(pressed.x, pressed.y)
    const blankRow = await canvasRow(pressed.x, pressed.y)
    if (blankRow) {
      await blankRow.click()
      check(await until(async () => visible(composer), 20), "the image's New comment does not open the comment field")
      await page.waitForTimeout(300)
      const mark = await boxOf(pending)
      const spot = await screen(want.x, want.y)
      check(mark && near(mark.x + mark.width / 2, spot.x, 14) && near(mark.y + mark.height / 2, spot.y, 14), `the point pressed is not marked: ${JSON.stringify({ mark, spot })}`)
      await snap('point')
      await cancelField()
      await showPanel(false)
    } else {
      await closeMenu()
      missing ??= 'the menu on the image has no New Comment row for a person who may only comment'
    }
    if (missing) throw new Check(missing, 'missing')
  })

  await step('8-reopen', ['H5', 'H8'], 'Reopen the saved image as its editor', async () => {
    await openPhoto(null)
    const keptIds = new Set(kept.map((t) => t.id))
    const back = (await threads()).filter((t) => keptIds.has(t.id)).map(({ id, anchor, resolved, orphaned }) => ({ id, anchor, resolved, orphaned: orphaned === true }))
    check(JSON.stringify(back) === JSON.stringify(kept), `the threads differ after reopening: ${JSON.stringify(back)} != ${JSON.stringify(kept)}`)
    // The commenter's thread of step 7 too: the file is unchanged since, so the stored KDM state's
    // comments stay.
    if (theirs) {
      const again = (await threads()).find((t) => t.id === theirs.id)
      check(again, `the commenter's thread is lost after reopening: ${JSON.stringify(theirs.anchor)}`)
      check(JSON.stringify(again.anchor) === JSON.stringify(theirs.anchor), `the commenter's thread moved after reopening: ${JSON.stringify(again.anchor)} != ${JSON.stringify(theirs.anchor)}`)
    }
    if (posted) check(await until(async () => pinOnCorner(posted.id, TYPE), 80), `the pin is not at the type layer's corner after reopening (${JSON.stringify({ pin: await pinAt(posted.id), area: (await layerNamed(TYPE))?.area, anchor: (await threadOf(posted.id))?.anchor })})`)
  })

  await step('9-entries', ['H3', 'H1'], "Start New Comment from the panel, the shortcut, the canvas's and the layer row's menus, and on a marquee selection", async () => {
    const entries = []
    const opened = async () => until(async () => visible(composer), 20)
    await showPanel(false)
    await fit()
    const shape = await selectLayer(SHAPE)
    // The panel's New.
    await panelNew()
    entries.push(['the panel New', (await opened()) ? ((await until(async () => visible(pending), 20)) ? null : 'the panel New does not mark the selected layer') : 'the panel has no New'])
    await cancelField()
    // The shortcut.
    await showPanel(false)
    await workspace.focus()
    await page.keyboard.press(NEW_COMMENT_KEY)
    entries.push(['the shortcut', (await opened()) ? null : `${NEW_COMMENT_KEY} does not start a comment`])
    await cancelField()
    // The layer row's menu.
    let row = await layerRow(shape.id)
    if (row) await row.click()
    entries.push(["the layer row's menu", row && (await opened()) ? null : "the layer row's menu has no New Comment"])
    await closeMenu()
    await cancelField()
    // The canvas's menu (the Move tool's).
    await showPanel(false)
    await pick('v', 'Move')
    const at = await centreOf(SHAPE)
    row = await canvasRow(at.x, at.y)
    await snap('menu', true)
    if (row) await row.click()
    entries.push(["the canvas's menu", row && (await opened()) ? null : "the canvas's menu has no New Comment"])
    await closeMenu()
    await cancelField()
    // A marquee selection: the thread is on its bounds.
    await showPanel(false)
    await pick('m', 'RectMarquee')
    const a = await screen(40, 40)
    const b = await screen(160, 120)
    await page.mouse.move(a.x, a.y)
    await page.mouse.down()
    await page.mouse.move(b.x, b.y, { steps: 8 })
    await page.mouse.up()
    const area = await until(async () => (await details()).selectionArea != null, 20) ? (await details()).selectionArea : null
    let marquee = area ? null : 'the marquee made no selection'
    if (area) {
      const before = (await threads()).length
      await workspace.focus()
      await page.keyboard.press(NEW_COMMENT_KEY)
      if (!(await opened())) marquee = 'New Comment on a selection opens no field'
      else {
        const mark = await boxOf(pending)
        const shownArea = { ...(await screen(area.x, area.y)), width: area.width * (await view()).zoom, height: area.height * (await view()).zoom }
        await snap('selection')
        if (!mark || !near(mark.width, shownArea.width, 12) || !near(mark.height, shownArea.height, 12)) marquee = `the selection is not marked while the comment is written: ${JSON.stringify({ mark, shownArea })}`
        await send('Crop to here?')
        await until(async () => (await threads()).length === before + 1, 30)
        const made = (await threads()).find((t) => t.comments[0]?.body === 'Crop to here?')
        const got = made?.anchor.area
        if (!marquee && !(got && got.x === area.x && got.y === area.y && got.width === area.width && got.height === area.height)) marquee = `the thread is not on the selection's bounds: ${JSON.stringify(made?.anchor)} for ${JSON.stringify(area)}`
      }
    }
    entries.push(['a marquee selection', marquee])
    await cancelField()
    await showPanel(false)
    // The selection's button (the shared one of the next SDK): Photo shows it once that SDK is
    // released and pinned; until then there is none.
    skip("the selection's button", sdkNext ? 'Photo does not place the shared selection button yet (it waits for the SDK release)' : 'the installed @kition/sdk has no shared selection button')
    for (const [name, why] of entries) console.log(`  ${why ? 'FAIL' : 'PASS'} ${which} 9-entries ${name}${why ? ` - ${why}` : ''}`)
    const failed = entries.filter(([, why]) => why)
    check(!failed.length, failed.map(([, why]) => why).join('; '))
  })

  let pointed = null
  await step('10-nothing', ['H2', 'H4', 'H5'], 'With nothing selected, New Comment: the field waits for a place; Escape; again, then press a place on the image and send', async () => {
    await showPanel(false)
    await pick('v', 'Move')
    await selectNothing()
    await fit()
    const before = (await threads()).length
    await panelNew()
    const armed = await until(async () => visible(placeMode), 20)
    // The field opens at once and says to click a place; Send waits for one (plan 5.2 D5).
    const sendButton = kit.getByTestId('photo-comments-panel-composer-send')
    if (armed) {
      check(await until(async () => visible(composer), 20), 'New Comment with nothing selected opens no field')
      check(await until(async () => (await composer.getAttribute('placeholder')) === 'Click to place a comment', 20), `the field does not say to click a place: ${await composer.getAttribute('placeholder')}`)
      await composer.click()
      await page.keyboard.type('Too early.')
      check(await until(async () => sendButton.isDisabled(), 20), 'Send works before a place is pressed')
      await page.keyboard.press(`${mod}+Enter`)
      await page.waitForTimeout(300)
      check((await threads()).length === before, 'Mod+Enter sent a comment before a place was pressed')
    }
    await snap('place')
    if (!armed) {
      if (await visible(composer)) {
        await send('Nothing was selected.')
        await until(async () => (await threads()).length > before, 20)
        const made = (await threads()).find((t) => t.comments[0]?.body === 'Nothing was selected.')
        throw new Check(`New Comment with nothing selected does not ask for a place: the thread went to ${JSON.stringify(made?.anchor ?? null)}`)
      }
      throw new Check('New Comment with nothing selected does nothing')
    }
    await page.keyboard.press('Escape')
    check(await until(async () => !(await visible(placeMode)), 20), 'Escape does not cancel pressing a place')
    check(!(await visible(composer)), 'Escape leaves the comment field open')
    check((await threads()).length === before, 'Escape left a thread')
    await workspace.focus()
    await page.keyboard.press(NEW_COMMENT_KEY)
    check(await until(async () => visible(placeMode), 20), 'New Comment does not ask for a place again')
    const pressed = await screen(300, 200)
    const expected = await imageAt(pressed.x, pressed.y)
    await page.mouse.click(pressed.x, pressed.y)
    check(await until(async () => visible(composer), 20), 'pressing a place does not open the comment field')
    check(await until(async () => visible(pending), 20), 'the place pressed is not marked while the comment is written')
    await snap('pending')
    await send('Keep this corner dark.')
    check(await until(async () => (await threads()).length === before + 1), 'the comment was not posted')
    pointed = (await threads()).find((t) => t.comments[0]?.body === 'Keep this corner dark.')
    check(JSON.stringify(pointed.anchor.ids) === '["image"]' && near(pointed.anchor.point?.x, expected.x, 2) && near(pointed.anchor.point?.y, expected.y, 2), `the thread is not at the pressed place: ${JSON.stringify(pointed.anchor)} for ${JSON.stringify(expected)}`)
    check(await until(async () => visible(marker(pointed.id)), 20), 'the place has no pin')
    // The view may have moved aside for the panel: the pin is on the image point pressed.
    const spot = await screen(expected.x, expected.y)
    const pin = await pinAt(pointed.id)
    check(near(pin.x, spot.x, 3) && near(pin.y, spot.y, 3), `the pin is not at the place pressed: ${JSON.stringify({ pin, spot })}`)
    await snap('posted', true)
    // Resolved: no pin, unless it is the thread selected in the panel.
    await showPanel(true)
    await panelRow(pointed.id).click()
    await panelRow(pointed.id).getByTestId('photo-comments-panel-thread-resolve').click()
    check(await until(async () => (await threadOf(pointed.id))?.resolved === true), 'the thread was not resolved')
    if (posted) await panelRow(posted.id).click()
    check(await until(async () => !(await visible(marker(pointed.id))), 20), 'a resolved thread keeps its pin')
    await kit.getByTestId('photo-comments-panel-filter-all').click().catch(() => undefined)
    await panelRow(pointed.id).click()
    check(await until(async () => visible(marker(pointed.id)), 20), 'a resolved thread selected in the panel shows no pin')
    await snap('resolved-selected')
  })

  await step('11-keyboard', ['H10'], 'After sending, and after Escape in the field, the next key goes to the image', async () => {
    await showPanel(false)
    await selectLayer(SHAPE)
    await pick('v', 'Move')
    await workspace.focus()
    await page.keyboard.press(NEW_COMMENT_KEY)
    check(await until(async () => visible(composer), 20), 'no comment field opened')
    await send('Check the keyboard.')
    await page.waitForTimeout(400)
    const where = () =>
      kit.locator('body').evaluate(() => {
        const now = document.activeElement
        if (!now || now === document.body) return 'none'
        return now.closest('[data-testid="photo-comments-panel"]') ? 'panel' : now.closest('[data-testid="photo-workspace"]') ? 'image' : (now.getAttribute('data-testid') ?? now.tagName)
      })
    // M chooses the marquee: the key reached the image.
    await page.keyboard.press('m')
    if (!(await until(async () => (await tool()) === 'RectMarquee', 15))) throw new Check(`after sending, M does not reach the image (the keyboard is in ${await where()})`)
    await workspace.focus()
    await page.keyboard.press(NEW_COMMENT_KEY)
    check(await until(async () => visible(composer), 20), 'no comment field opened the second time')
    await page.keyboard.press('Escape')
    await page.waitForTimeout(300)
    check(!(await visible(composer)), 'Escape does not close the comment field')
    await page.keyboard.press('v')
    if (!(await until(async () => (await tool()) === 'Move', 15))) throw new Check(`after Escape, V does not reach the image (the keyboard is in ${await where()})`)
  })

  await step('12-viewer', ['H9', 'H5', 'H6'], 'Reopen as a person who may only view: see the pins, open a thread, no New', async () => {
    await save()
    await openPhoto('viewer')
    const first = (await threads()).find((t) => !t.orphaned && !t.resolved && t.id === posted?.id) ?? (await threads()).find((t) => !t.orphaned && !t.resolved)
    check(first, 'no thread to open')
    check(await until(async () => visible(marker(first.id)), 30), 'a viewer sees no pins')
    await marker(first.id).click()
    check(await until(async () => (await visible(popover(first.id))) || (await visible(panel)), 20), 'pressing a pin shows no thread')
    await snap('thread', true)
    check(await visible(popover(first.id)), 'the pin opens the panel, not the thread beside it')
    await page.keyboard.press('Escape')
    await showPanel(true)
    check(!(await visible(kit.getByTestId('photo-comments-panel-new'))) && !(await visible(kit.getByTestId('photo-comments-panel-empty-new'))), 'a viewer has New in the panel')
    await showPanel(false)
    await workspace.focus()
    await page.keyboard.press(NEW_COMMENT_KEY)
    await page.waitForTimeout(500)
    check(!(await visible(composer)) && !(await visible(placeMode)), 'the shortcut starts a comment for a viewer')
  })
} catch (error) {
  console.log(`FAIL ${which} setup - ${error?.stack ?? error}`)
  steps.push({ id: 'setup', rule: [], title: 'Open the sample', status: 'fail', note: String(error?.message ?? error).split('\n')[0] })
} finally {
  await browser.close()
  await server.close()
}
if (record) writeFileSync(join(record, 'result.json'), `${JSON.stringify({ kit: 'photo', browser: which, commit, steps, ...(errors.length ? { errors } : {}) }, null, 2)}\n`)
if (errors.length) console.log(`FAIL ${which} page errors - ${errors.join('; ')}`)
const failed = steps.filter((s) => s.status !== 'pass')
console.log(`${which}: comments by hand ${failed.length || errors.length ? `${failed.length} steps not passing` : 'passed'}`)
process.exit(!record && (failed.length || errors.length) ? 1 : 0)

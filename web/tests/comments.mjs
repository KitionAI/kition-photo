// Comments on an image, through the development host: node tests/comments.mjs [chromium|webkit].
// The Note tool's click starts a thread there in the frame's comments panel; its pin sits on that
// point of the image and stays on it as the view zooms; a reply, resolve (the pin goes) and reopen
// (it comes back); saved as the PSD's notes and opened again, the thread keeps its id, its text and
// its pin; a reply deleted, then the thread with its last comment. A person who may only comment
// (`?role=commenter`) presses New with nothing chosen: the field asks for a place and its Send
// waits; a press on the image places it, and the thread is written as them at that point, while
// the image stays as it was.
// Needs the engine and fonts built into public/ (pnpm run engine). Run it with no HTTP proxy set.
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const context = await browser.newContext({ viewport: { width: 1440, height: 900 } })
context.setDefaultTimeout(10000)
const page = await context.newPage()
const mod = (await page.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform))) ? 'Meta' : 'Control'
const errors = []
let failures = 0
page.on('pageerror', (error) => {
  errors.push(error.message)
  console.log(`ERROR ${error.message}`)
})
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 100) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
const ai = (steps) => page.evaluate(async (steps) => window.devHost.connection().ai.run(steps, false), steps)
const inspect = async () => {
  const answer = await page.evaluate(async () => window.devHost.connection().ai.inspect({ origin: 'system' }))
  return answer.details ?? answer
}
const threads = async () => (await ai([{ command: 'comment.list', params: {} }])).completed[0].result.threads
/** The view the canvas reports: zoom and the image point at its top-left corner. */
const view = async () => (await kit.getByTestId('photo-workspace').getAttribute('data-view')).split(' ').map(Number)
/** The page point of image point (x, y). */
const screen = async (x, y) => {
  const box = await kit.getByTestId('kit-canvas-surface').boundingBox()
  const [zoom, left, top] = await view()
  return { x: box.x + (x - left) * zoom, y: box.y + (y - top) * zoom }
}
const near = (a, b, by = 3) => Math.abs(a - b) <= by
/** Where a thread's pin points (its bottom-left corner), in page pixels; null without a pin. */
const pinAt = async (thread) => {
  // comment.list names a thread `thread:<id>`; its pin's test id carries the bare id.
  if (!thread.startsWith('thread:')) throw new Error(`Expected a thread id, received ${thread}`)
  const pin = kit.getByTestId(`photo-comment-marker-${thread.slice('thread:'.length)}`)
  if ((await pin.count()) === 0) return null
  const box = await pin.boundingBox()
  return box ? { x: box.x, y: box.y + box.height } : null
}
const pinOn = async (thread, x, y) => {
  const pin = await pinAt(thread)
  const spot = await screen(x, y)
  return Boolean(pin) && near(pin.x, spot.x) && near(pin.y, spot.y)
}
async function opened(query = '') {
  // Autosave off: the test saves by hand.
  await page.addInitScript(() => window.localStorage.setItem('kit.photo.autosave', 'off'))
  await page.goto(`${origin}/dev.html${query}`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  await kit.getByTestId('photo-workspace').waitFor({ timeout: 60000 })
  return until(async () => (await kit.getByTestId('photo-workspace').getAttribute('data-view')) != null, 200)
}
const panel = () => kit.getByTestId('photo-comments-panel')
async function openPanel() {
  if ((await panel().count()) === 0) await kit.getByTestId('photo-comments').click()
  return until(async () => (await panel().count()) === 1)
}
const input = kit.getByTestId('photo-comments-panel-composer-input')

try {
  step('the image opens', await opened())
  const { width, height } = await inspect()
  step('the comments button is in the top bar', (await kit.getByTestId('photo-comments').count()) === 1)
  const layers = JSON.stringify((await inspect()).layers)

  // The Note tool: a click starts a thread at that point, in the panel.
  await kit.getByTestId('photo-tool-Eyedropper').click({ button: 'right' })
  await kit.getByTestId('photo-tool-Note').click()
  let at = { x: Math.round(width / 4), y: Math.round(height / 3) }
  const press = await screen(at.x, at.y)
  await page.mouse.click(press.x, press.y)
  step('the Note tool asks for the thread\'s text', await until(async () => (await input.count()) === 1))
  await input.fill('Too bright here?')
  await kit.getByTestId('photo-comments-panel-composer-send').click()
  step('the engine holds the thread', await until(async () => (await threads()).length === 1))
  let [thread] = await threads()
  // The clicked pixel (a browser may give the press a whole page pixel: within one image pixel).
  step('at the clicked point of the image', near(thread.anchor.point.x, at.x, 1) && near(thread.anchor.point.y, at.y, 1) && JSON.stringify(thread.anchor.ids) === '["image"]', JSON.stringify(thread.anchor))
  at = { x: thread.anchor.point.x, y: thread.anchor.point.y }
  step('with its text, written by the person', thread.comments.length === 1 && thread.comments[0].body === 'Too bright here?' && thread.comments[0].author !== '', JSON.stringify(thread.comments))
  step('the panel lists it', await until(async () => (await panel().textContent()).includes('Too bright here?')))
  step('the thread is one undo step and nothing else changed', JSON.stringify((await inspect()).layers) === layers)

  // The pin: on the point, as the view zooms.
  step('the pin shows on its point', await until(() => pinOn(thread.id, at.x, at.y)), JSON.stringify({ pin: await pinAt(thread.id), spot: await screen(at.x, at.y) }))
  const zoomBefore = (await view())[0]
  const zoom = kit.getByTestId('kit-zoom')
  await zoom.fill(String(Math.round(zoomBefore * 200)))
  await zoom.press('Enter')
  step('the view zooms', await until(async () => (await view())[0] > zoomBefore * 1.5), JSON.stringify(await view()))
  step('and stays on it when the view zooms', await until(() => pinOn(thread.id, at.x, at.y)), JSON.stringify({ view: await view(), pin: await pinAt(thread.id), spot: await screen(at.x, at.y) }))

  // Zoom in until the note is outside the viewport, then locate it from the panel.
  const replyZoom = (await view())[0]
  await zoom.fill(String(Math.round(zoomBefore * 800)))
  await zoom.press('Enter')
  step('the zoomed view no longer contains the pin', await until(async () => (await view())[0] > zoomBefore * 5 && !(await pinAt(thread.id))))
  const detailZoom = (await view())[0]
  await panel().locator('[data-thread]').first().press('Enter')
  step('activating the comment reveals its pixel', await until(() => pinOn(thread.id, at.x, at.y)))
  step('locating a comment preserves zoom and layers', (await view())[0] === detailZoom && JSON.stringify((await inspect()).layers) === layers)
  // Restore the zoom used for the reply, resolve and file reopen checks below.
  await zoom.fill(String(Math.round(replyZoom * 100)))
  await zoom.press('Enter')
  step('the same point stays marked after zooming back', await until(async () => (await view())[0] === replyZoom && await pinOn(thread.id, at.x, at.y)))

  // Reply.
  await kit.getByTestId('photo-comments-panel-thread-body').first().click()
  const reply = kit.getByTestId('photo-comments-panel-thread-reply-input').first()
  step('the thread takes a reply', await until(async () => (await reply.count()) === 1))
  await reply.fill('A little.')
  await kit.getByTestId('photo-comments-panel-thread-reply-send').first().click()
  step('the reply is in the thread', await until(async () => (await threads())[0]?.comments.length === 2))
  step('after the first comment', (await threads())[0].comments[1].body === 'A little.')

  // Resolve: the pin goes; reopen: it comes back.
  await kit.getByTestId('photo-comments-panel-thread-resolve').first().click()
  step('resolve marks the thread resolved', await until(async () => (await threads())[0]?.resolved === true))
  step('a resolved thread has no pin', await until(async () => (await pinAt(thread.id)) === null))
  await kit.getByTestId('photo-comments-panel-filter-all').click().catch(() => undefined)
  await kit.getByTestId('photo-comments-panel-thread-body').first().click()
  await kit.getByTestId('photo-comments-panel-thread-resolve').first().click()
  step('reopen marks it open', await until(async () => (await threads())[0]?.resolved === false))
  step('and its pin is back', await until(async () => (await pinAt(thread.id)) !== null))

  // Saved (the PSD keeps it as a note) and opened again: the thread and its pin are there.
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press(`${mod}+s`)
  step('the image is saved', await until(async () => page.evaluate(() => window.devHost.changes.at(-1)?.dirty === false)))
  await page.evaluate(() => window.devHost.reload())
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 90000 })
  step('reopened, the image keeps the thread under its id', await until(async () => {
    const [kept] = await threads()
    return kept?.id === thread.id && kept.comments[0].body.startsWith('Too bright here?') && kept.anchor.point.x === at.x
  }, 200), JSON.stringify(await threads().catch(() => null)))
  ;[thread] = await threads()
  step('reopened, its pin shows on its point', await until(() => pinOn(thread.id, at.x, at.y), 200))
  step('reopened, the panel shows the thread', (await openPanel()) && (await until(async () => (await panel().textContent()).includes('Too bright here?'))))

  step('reopened, the first comment is still the person\'s', thread.comments[0].author === 'user:local', JSON.stringify(thread.comments[0]))
  // Delete: a reply, then the thread with its last comment.
  await kit.getByTestId('photo-comments-panel-thread-body').first().click()
  const again = kit.getByTestId('photo-comments-panel-thread-reply-input').first()
  await until(async () => (await again.count()) === 1)
  await again.fill('To delete')
  await kit.getByTestId('photo-comments-panel-thread-reply-send').first().click()
  step('a second reply joins it', await until(async () => (await threads())[0]?.comments.length === 2))
  await kit.getByTestId('photo-comments-panel-thread-body').first().click().catch(() => undefined)
  const deletes = kit.getByTestId('photo-comments-panel-thread-delete')
  step('the person may delete their comments', await until(async () => (await deletes.count()) === 2), String(await deletes.count()))
  await deletes.last().click()
  step('the reply is deleted', await until(async () => (await threads())[0]?.comments.length === 1))
  await kit.getByTestId('photo-comments-panel-thread-body').first().click().catch(() => undefined)
  await until(async () => (await deletes.count()) === 1)
  await deletes.first().click()
  step('deleting the last comment deletes the thread', await until(async () => (await threads()).length === 0))
  step('its pin goes', await until(async () => (await pinAt(thread.id)) === null))
  step('the image stays as it was', JSON.stringify((await inspect()).layers) === layers)

  // A person who may only comment: the image is read-only, a thread on it is theirs.
  step('opens as a commenter', await opened('?role=commenter'))
  const before = JSON.stringify((await inspect()).layers)
  step('the commenter has the comments panel', await openPanel())
  const begin = (await kit.getByTestId('photo-comments-panel-new').count()) ? kit.getByTestId('photo-comments-panel-new') : kit.getByTestId('photo-comments-panel-empty-new')
  await begin.click()
  await until(async () => (await input.count()) === 1)
  // Nothing is chosen: the field asks for a place, and Send waits for one (plan 5.2 D5, D10).
  const send = kit.getByTestId('photo-comments-panel-composer-send')
  step('with nothing chosen, New asks for a place on the image', await until(async () => (await kit.getByTestId('photo-comment-place').count()) === 1))
  step('the field says to click a place', await until(async () => (await input.getAttribute('placeholder')) === 'Click to place a comment'), String(await input.getAttribute('placeholder')))
  await input.fill('A commenter\'s question')
  step('Send waits until a place is pressed', await until(async () => await send.isDisabled()))
  const place = { x: Math.round(width / 4), y: Math.round((height * 2) / 3) }
  const spot = await screen(place.x, place.y)
  await page.mouse.click(spot.x, spot.y)
  step('pressing a place lets Send send', await until(async () => !(await send.isDisabled())))
  await send.click()
  step('the commenter\'s thread is written', await until(async () => (await threads()).some((item) => item.comments[0]?.body === 'A commenter\'s question')))
  const theirs = (await threads()).find((item) => item.comments[0]?.body === 'A commenter\'s question')
  step('at the place pressed on the image, written as the commenter', theirs && JSON.stringify(theirs.anchor.ids) === '["image"]' && near(theirs.anchor.point.x, place.x, 2) && near(theirs.anchor.point.y, place.y, 2) && theirs.comments[0].author === 'dev-commenter', JSON.stringify(theirs))
  step('its pin shows', await until(async () => (await pinAt(theirs.id)) !== null))
  step('the image itself stays as it was', JSON.stringify((await inspect()).layers) === before)
} catch (error) {
  step('ran to the end', false, error instanceof Error ? error.stack : String(error))
}

step('no page errors', errors.length === 0, errors.join(' | '))
await browser.close()
await server.close()
console.log(failures ? `${which}: ${failures} failed` : `${which}: all passed`)
process.exit(failures ? 1 : 0)

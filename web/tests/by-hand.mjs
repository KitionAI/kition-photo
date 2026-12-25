// What the browser tests that work by hand share: the dev page in a real browser, points in the
// document's pixels, real drags, and the colour a person sees at a point (a screenshot's pixel, so
// it does not matter which canvas drew it).
import { mkdirSync } from 'node:fs'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
import { snapOff } from './snap-off.mjs'

/**
 * WebKit on Linux loses an accelerated canvas's pixels now and then: one that was drawn from and then
 * gets a small area (a stroke's) keeps that area alone, and the picture behind it goes transparent.
 * The shared canvas keeps its rendered picture in such a canvas. Here it stays in memory, so these
 * tests see what the editor painted; this goes once the shared canvas asks for that itself.
 */
function keepPicture() {
  if (!navigator.platform.startsWith('Linux')) return
  const get = HTMLCanvasElement.prototype.getContext
  HTMLCanvasElement.prototype.getContext = function (kind, options) {
    return get.call(this, kind, kind === '2d' && !this.isConnected ? { ...options, willReadFrequently: true } : options)
  }
}

/** Counts what the editor has asked its engine and has no answer to yet (`engineAsked`). */
function countAsked() {
  const engines = new Map()
  const { postMessage, terminate } = Worker.prototype
  window.engineAsked = () => [...engines.values()].reduce((sum, open) => sum + open.size, 0)
  Worker.prototype.postMessage = function (message, ...rest) {
    if (message?.request && message.id !== undefined) {
      if (!engines.has(this)) {
        engines.set(this, new Set())
        this.addEventListener('message', ({ data }) => engines.get(this)?.delete(data?.id))
      }
      engines.get(this).add(message.id)
    }
    return postMessage.call(this, message, ...rest)
  }
  Worker.prototype.terminate = function () {
    engines.delete(this)
    return terminate.call(this)
  }
}

/** Opens the editor on the dev page's picture in `which` (chromium or webkit). `close()` prints the page's errors as a step and returns how many steps failed. */
export async function openByHand(which, { locale = 'en-US', width = 1440, height = 900, snapping = false } = {}) {
  const shots = process.env.KITION_SHOTS ?? null
  if (shots) mkdirSync(shots, { recursive: true })
  const server = await createServer({ root: new URL('..', import.meta.url).pathname, configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
  await server.listen()
  const browser = await (which === 'webkit' ? webkit : chromium).launch()
  const page = await browser.newPage({ viewport: { width, height } })
  // A control that is missing fails its step soon, not after half a minute.
  page.setDefaultTimeout(10_000)
  const errors = []
  page.on('pageerror', (error) => errors.push(error.message))
  let failures = 0
  const step = (name, ok, detail = '') => {
    if (!ok) failures += 1
    console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
  }
  const until = async (check, tries = 50) => {
    for (let i = 0; i < tries; i += 1) {
      if (await check().catch(() => false)) return true
      await page.waitForTimeout(100)
    }
    return false
  }
  if (!snapping) await snapOff(page)
  if (which === 'webkit') await page.addInitScript(keepPicture)
  await page.addInitScript(countAsked)
  await page.goto(`http://127.0.0.1:${server.httpServer.address().port}/dev.html?locale=${locale}`)
  const ready = async () => {
    await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60_000 })
    await page.waitForTimeout(800)
  }
  await ready()
  /** Loads the page again: the picture as it was at first, with what the editor keeps between sessions. */
  const reopen = async () => {
    await page.reload()
    await ready()
  }
  const kit = page.frameLocator('#kit')
  const surface = kit.getByTestId('kit-canvas-surface')
  const workspace = kit.getByTestId('photo-workspace')
  const inspect = () => page.evaluate(async () => window.devHost.connection().ai.inspect({ origin: 'system' }))
  const details = async () => (await inspect()).details
  /** Runs an engine command as an agent does; a query's answer is in `results[0]`. */
  const run = (command, params = {}) => page.evaluate(([name, values]) => window.devHost.connection().ai.run([{ command: name, params: values }], false, { origin: 'system' }), [command, params])
  const view = async () => {
    const [zoom, x, y] = (await workspace.getAttribute('data-view')).split(' ').map(Number)
    return { zoom, x, y, box: await surface.boundingBox() }
  }
  /** Where document point (x, y) is on the page. */
  const at = async (x, y) => {
    const v = await view()
    return { x: v.box.x + (x - v.x) * v.zoom, y: v.box.y + (y - v.y) * v.zoom }
  }
  /** The colours a person sees in the square of 2 * `reach` + 1 screen pixels around document point (x, y), each as [red, green, blue]. */
  const patch = async (x, y, reach = 3) => {
    const p = await at(x, y)
    const size = 2 * reach + 1
    const shot = await page.screenshot({ clip: { x: Math.round(p.x) - reach, y: Math.round(p.y) - reach, width: size, height: size } })
    return page.evaluate(
      async ([bytes, side]) => {
        const image = await createImageBitmap(await (await fetch(`data:image/png;base64,${bytes}`)).blob())
        const context = new OffscreenCanvas(side, side).getContext('2d')
        context.drawImage(image, 0, 0)
        const { data } = context.getImageData(0, 0, side, side)
        return Array.from({ length: side * side }, (_, i) => [...data.slice(i * 4, i * 4 + 3)])
      },
      [shot.toString('base64'), size],
    )
  }
  /** The colour a person sees at document point (x, y), as [red, green, blue]. */
  const seen = async (x, y) => (await patch(x, y, 0))[0]
  /** Until the document stays as it is and the engine has answered all the editor asked, however slow the machine (at most 30 s). */
  const settle = async () => {
    const until = Date.now() + 30_000
    let before = (await inspect()).revision
    while (Date.now() < until) {
      const quiet = await workspace.evaluate(async () => {
        const end = performance.now() + 150
        let asked = window.engineAsked()
        while (performance.now() < end) {
          await new Promise((next) => setTimeout(next, 15))
          asked = Math.max(asked, window.engineAsked())
        }
        return asked === 0
      })
      const now = (await inspect()).revision
      if (quiet && now === before) return
      before = now
    }
  }
  /** Presses at `from` and moves to `to` (document points) without letting go; `keys` are held from before the press. */
  const press = async (from, to, { keys = [], steps = 10 } = {}) => {
    const a = await at(...from)
    const b = await at(...to)
    for (const key of keys) await page.keyboard.down(key)
    await page.mouse.move(a.x, a.y)
    await page.mouse.down()
    await page.mouse.move(b.x, b.y, { steps })
    await page.waitForTimeout(150)
  }
  const release = async (keys = []) => {
    await page.mouse.up()
    for (const key of [...keys].reverse()) await page.keyboard.up(key)
    await settle()
  }
  const drag = async (from, to, options = {}) => {
    await press(from, to, options)
    await release(options.keys)
  }
  const hover = async (x, y) => {
    const p = await at(x, y)
    await page.mouse.move(p.x - 1, p.y)
    await page.mouse.move(p.x, p.y)
    await page.waitForTimeout(250)
  }
  const click = async (x, y, { keys = [], ...options } = {}) => {
    const p = await at(x, y)
    for (const key of keys) await page.keyboard.down(key)
    await page.mouse.click(p.x, p.y, options)
    for (const key of [...keys].reverse()) await page.keyboard.up(key)
    await settle()
  }
  /** Chooses a tool by its id: from the rail, or from its slot's flyout. */
  const tool = async (id) => {
    const button = kit.locator(`.kui-tool-slot > [data-testid="photo-tool-${id}"]`)
    if (await button.count()) await button.click()
    else {
      const flyout = kit.locator(`.kui-tool-flyout [data-testid="photo-tool-${id}"]`)
      for (const slot of await kit.locator('.kui-tool-slot > button').all()) {
        await slot.click({ button: 'right' })
        if (await flyout.count()) {
          await flyout.click()
          break
        }
        await page.keyboard.press('Escape')
      }
    }
    await until(async () => (await kit.getByTestId('photo-options-tool').getAttribute('data-tool')) === id, 20)
    await workspace.focus()
  }
  const cursor = () => surface.evaluate((node) => getComputedStyle(node).cursor)
  const shot = async (name) => {
    if (shots) await page.screenshot({ path: `${shots}/${which}-${name}.png` })
  }
  const close = async () => {
    step('the page reported no error', errors.length === 0, errors.slice(0, 3).join(' | '))
    await browser.close()
    await server.close()
    return failures
  }
  return { page, kit, surface, workspace, step, until, inspect, details, run, view, at, seen, patch, settle, press, release, drag, hover, click, tool, cursor, shot, reopen, close }
}

/** Two colours a person would call the same: each channel within `off`. */
export const near = (a, b, off = 12) => a.every((value, i) => Math.abs(value - b[i]) <= off)

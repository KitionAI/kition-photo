// Files in and out of the editor, through the development host:
// node tests/io.mjs [chromium|webkit]. File › Export… (the SDK's export dialog over file.export)
// writes the chosen format at the chosen scale beside the document and keeps the last values; an image on the clipboard pastes as a new layer; a file dropped
// on the canvas is placed where it drops, one dropped on the Layers panel in the middle; the File
// menu offers what the host can do; an engine error shows in the editor's words. SHOTS=<folder>
// saves screenshots.
import { mkdirSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'
/** A readout's area {x, y, width, height} as [x, y, width, height], or null when it is left out. */
const xywh = (area) => (area ? [area.x, area.y, area.width, area.height] : null)

const which = process.argv[2] ?? 'chromium'
const shots = process.env.SHOTS ? fileURLToPath(new URL(process.env.SHOTS, `file://${process.cwd()}/`)) : null
if (shots) mkdirSync(shots, { recursive: true })
const web = fileURLToPath(new URL('..', import.meta.url))
const server = await createServer({ root: web, configFile: fileURLToPath(new URL('../vite.config.ts', import.meta.url)), server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const context = await browser.newContext({ viewport: { width: 1440, height: 900 } })
await context.tracing.start({ screenshots: true, snapshots: true })
if (which === 'chromium') await context.grantPermissions(['clipboard-read', 'clipboard-write'], { origin })
const page = await context.newPage()
const primaryKey = async () => ((await page.evaluate(() => /Mac|iPhone|iPad/i.test(navigator.platform))) ? 'Meta' : 'Control')
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 80) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const inspect = () => page.evaluate(async () => window.devHost.connection().ai.inspect({ origin: 'system' }))
const details = async () => (await inspect()).details
const shot = async (name) => {
  if (shots) await page.screenshot({ path: `${shots}/${name}.png` })
}
const flat = (layers) => (layers ?? []).flatMap((layer) => [layer, ...flat(layer.children)])
const layerCount = async () => flat((await details()).layers).length
const activeLayer = async () => {
  const now = await details()
  return flat(now.layers).find((layer) => layer.id === now.activeLayer) ?? null
}
/** A written file of the development host: its first bytes as text, its size, and its decoded size in pixels. */
const written = (name) =>
  page.evaluate(async (path) => {
    const file = window.devHost.files.get(path)
    if (!file) return null
    const bytes = new Uint8Array(file.bytes)
    const type = path.endsWith('.jpg') ? 'image/jpeg' : path.endsWith('.webp') ? 'image/webp' : 'image/png'
    const bitmap = await createImageBitmap(new Blob([bytes], { type })).catch(() => null)
    return { head: Array.from(bytes.slice(0, 12)), length: bytes.length, width: bitmap?.width ?? null, height: bitmap?.height ?? null }
  }, name)
const filesNamed = (pattern) => page.evaluate((source) => [...window.devHost.files.keys()].filter((path) => new RegExp(source).test(path)), pattern)

try {
  await page.goto(`${origin}/dev.html?locale=zh-CN`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
  const kit = page.frameLocator('#kit')
  const frame = await (await page.$('#kit')).contentFrame()
  const count = (testId) => kit.getByTestId(testId).count()
  const dialog = kit.getByTestId('photo-dialog')
  await page.waitForTimeout(1000)
  const size = { width: (await inspect()).details.width, height: (await inspect()).details.height }

  // The File menu shows what the development host can do: New, Save, Export… and Place; it cannot
  // open a second document (no `open-file`), so Open is not there. Export ▸ is the one export entry
  // (KitCommon CM-F9): the dialog keeps the last values, so there is no Quick Export row.
  await kit.getByTestId('photo-menu-File').click()
  const fileRows = { exportRow: await count('photo-file-export-menu'), quick: await count('photo-file-quick-export'), save: await count('photo-file-save'), open: await count('photo-file-open'), placeRow: await count('photo-cmd-file.placeEmbedded'), upstreamExport: await count('photo-cmd-file.export.exportAs') }
  step('the File menu has New, Save, Export… and Place, and no Open where the host opens nothing', fileRows.exportRow === 1 && fileRows.quick === 0 && fileRows.save === 1 && fileRows.open === 0 && fileRows.placeRow === 1 && fileRows.upstreamExport === 0, JSON.stringify(fileRows))
  await shot('file-menu')

  // Export…: PNG at full size by default, with a preview of the result and its file size.
  const exporting = kit.getByTestId('photo-export-dialog')
  await kit.getByTestId('photo-file-export-menu').hover()
  await kit.getByTestId('photo-file-export-more').click()
  await exporting.waitFor()
  const fileName = kit.getByTestId('photo-export-dialog-file-name')
  step('the suggested export name is the open document’s stem', await fileName.inputValue() === 'Sample')
  step('the dialog asks for nothing the export does not take', !/coalesce/i.test(await exporting.innerText()), (await exporting.innerText()).replace(/\s+/g, ' ').slice(0, 200))
  const preview = kit.getByTestId('photo-export-preview')
  const pressed = (format) => kit.getByTestId(`photo-export-dialog-format-${format}`).getAttribute('aria-pressed')
  await until(async () => (await preview.getAttribute('data-width')) === String(size.width))
  const facts = async () => (await kit.getByTestId('photo-export-dialog-facts').textContent()) ?? ''
  const hasByteSize = async () => /\d(?:\.\d+)? (?:B|KB|MB|GB)\b/.test(await facts())
  await until(async () => Number(await preview.getAttribute('data-bytes')) > 0 && await hasByteSize())
  step('Export… opens on PNG at the image’s size, previewing the file and its size', (await pressed('png')) === 'true' && Number(await preview.getAttribute('data-bytes')) > 0 && await hasByteSize(), await facts())
  // JPEG at 0.5×: both sides follow the scale, and the preview is that file.
  await kit.getByTestId('photo-export-dialog-format-jpg').click()
  // The scale row's Custom segment, then its factor (the segment and the field share a test id prefix).
  await kit.locator('button[data-testid="photo-export-dialog-field-scale-custom"]').click()
  const custom = kit.getByTestId('photo-export-dialog-field-scale-custom-input')
  await custom.fill('0.5')
  await custom.press('Tab')
  const half = { width: Math.round(size.width / 2), height: Math.round(size.height / 2) }
  await until(async () => (await preview.getAttribute('data-width')) === String(half.width) && (await preview.getAttribute('data-height')) === String(half.height))
  const jpegBytes = Number(await preview.getAttribute('data-bytes'))
  step('JPEG at 0.5× keeps the proportions and previews that file', (await count('photo-export-dialog-field-quality')) === 1 && (await preview.getAttribute('data-height')) === String(half.height) && jpegBytes > 0, `${half.width} x ${half.height}, ${jpegBytes} bytes`)
  await shot('export-dialog-jpeg')
  const before = await filesNamed('^Sample.*\\.jpg$')
  await kit.getByTestId('photo-export-dialog-export').click()
  await exporting.waitFor({ state: 'detached' })
  await until(async () => (await filesNamed('^Sample.*\\.jpg$')).length > before.length)
  const jpegName = (await filesNamed('^Sample.*\\.jpg$')).find((name) => !before.includes(name))
  const jpeg = jpegName ? await written(jpegName) : null
  step('Export writes the JPEG beside the document, through the host, at half size', jpeg != null && jpeg.head[0] === 0xff && jpeg.head[1] === 0xd8 && jpeg.width === half.width && jpeg.height === half.height && jpeg.length === jpegBytes, JSON.stringify({ jpegName, ...jpeg, head: jpeg?.head.slice(0, 3) }))

  // Cmd+Alt+Shift+W opens it again with the last settings; WebP at 2×.
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press(`${await primaryKey()}+Alt+Shift+KeyW`)
  await exporting.waitFor({ timeout: 10000 })
  const scalePressed = (scale) => kit.getByTestId(`photo-export-dialog-field-scale-${scale}`).getAttribute('aria-pressed')
  const remembered = (await pressed('jpg')) === 'true' && (await custom.inputValue()).startsWith('0.5')
  await kit.getByTestId('photo-export-dialog-format-webp').click()
  await kit.getByTestId('photo-export-dialog-field-scale-2').click()
  await until(async () => (await preview.getAttribute('data-width')) === String(size.width * 2))
  await kit.getByTestId('photo-export-dialog-export').click()
  await exporting.waitFor({ state: 'detached' })
  await until(async () => (await filesNamed('^Sample.*\\.webp$')).length > 0)
  const webp = await written((await filesNamed('^Sample.*\\.webp$'))[0])
  const riff = webp ? String.fromCharCode(...webp.head.slice(0, 4)) + String.fromCharCode(...webp.head.slice(8, 12)) : ''
  step('Cmd+Alt+Shift+W opens Export… with the last format and size; WebP at 2× writes a double-size WebP', remembered && riff === 'RIFFWEBP' && (webp.width === null || webp.width === size.width * 2), JSON.stringify({ remembered, riff, width: webp?.width }))

  // The dialog keeps the last values (KitCommon CM-F10): File › Export… opens on WebP at 2×.
  await kit.getByTestId('photo-menu-File').click()
  await kit.getByTestId('photo-file-export-menu').hover()
  await kit.getByTestId('photo-file-export-more').click()
  await exporting.waitFor({ timeout: 10000 })
  const again = (await pressed('webp')) === 'true' && (await scalePressed('2')) === 'true'
  await kit.getByTestId('photo-export-dialog-cancel').click()
  await exporting.waitFor({ state: 'detached' })
  step('File › Export… opens again with the last values', again && (await exporting.count()) === 0)

  // Pixel dimensions and scale are alternative inputs to the same export command.
  const openExport = async () => {
    await kit.getByTestId('photo-menu-File').click()
    await kit.getByTestId('photo-file-export-menu').hover()
    await kit.getByTestId('photo-file-export-more').click()
    await exporting.waitFor()
  }
  const saveExport = async (pattern) => {
    const existing = await filesNamed(pattern)
    await kit.getByTestId('photo-export-dialog-export').click()
    await exporting.waitFor({ state: 'detached' })
    await until(async () => (await filesNamed(pattern)).length > existing.length)
    const file = (await filesNamed(pattern)).find((name) => !existing.includes(name))
    return file ? written(file) : null
  }
  const sizing = kit.getByTestId('photo-export-sizing')
  const pixelInput = (field) => kit.getByTestId(`photo-export-dialog-field-${field}-input`)
  const enterPixels = async (field, pixels) => {
    await pixelInput(field).fill(pixels)
    await pixelInput(field).press('Tab')
  }
  const previewAt = (width, height) => until(async () => Number(await preview.getAttribute('data-width')) === width && Number(await preview.getAttribute('data-height')) === height)

  await openExport()
  await kit.getByTestId('photo-export-dialog-format-jpg').click()
  await sizing.selectOption('size')
  await enterPixels('size-width', '300')
  const height = Math.round(300 * size.height / size.width)
  const linked = await previewAt(300, height)
  const bytesAt300 = Number(await preview.getAttribute('data-bytes'))
  step('a linked width sets the height and previews the 300-pixel JPEG', linked && Number(await pixelInput('size-height').inputValue()) === height && bytesAt300 > 0)
  const at300 = await saveExport('^Sample.*\\.jpg$')
  step('the 300-pixel JPEG beside the document matches the preview', at300?.head[0] === 0xff && at300.head[1] === 0xd8 && at300.width === 300 && at300.height === height && at300.length === bytesAt300)

  await openExport()
  await kit.getByTestId('photo-export-dialog-field-size-link').click()
  await enterPixels('size-height', '100')
  step('unlinking the height keeps the width', await previewAt(300, 100))
  await kit.getByTestId('photo-export-dialog-format-png').click()
  await sizing.selectOption('width')
  step('width alone restores the image proportions', await previewAt(300, height))
  await enterPixels('width', '')
  step('clearing the width restores the original dimensions', await previewAt(size.width, size.height))
  const fullPng = await saveExport('^Sample.*\\.png$')
  step('export writes the whole image as a PNG', fullPng?.head[0] === 0x89 && fullPng.head[1] === 0x50 && fullPng.width === size.width && fullPng.height === size.height && (await exporting.count()) === 0)

  await openExport()
  await sizing.selectOption('size')
  const preset = kit.getByTestId('photo-export-dialog-field-size-preset')
  await preset.selectOption('default')
  step('the default photo preset fills both pixel dimensions', await pixelInput('size-width').inputValue() === '1920' && await pixelInput('size-height').inputValue() === '1080')
  await enterPixels('size-width', '320')
  step('a linked edit uses the preset’s proportions and selects Custom', await preset.inputValue() === '' && await previewAt(320, 180))
  await kit.getByTestId('photo-export-dialog-field-size-link').click()
  await preset.selectOption('square')
  await enterPixels('size-height', '200')
  step('selecting a preset preserves unlinked editing', await preset.inputValue() === '' && await previewAt(1080, 200))
  await preset.selectOption('square')
  await fileName.fill('Square proof')
  const transparent = kit.getByTestId('photo-export-dialog-field-background-transparent')
  const swatch = kit.getByTestId('photo-export-dialog-field-background')
  // Make transparency an explicit choice, so switching to JPEG must discard it.
  if (await swatch.isDisabled()) await transparent.click()
  await transparent.click()
  await kit.getByTestId('photo-export-dialog-format-jpg').click()
  step('JPEG resets the transparent background to white', await transparent.count() === 0 && await swatch.isEnabled() && await swatch.inputValue() === '#ffffff')
  const square = await saveExport('^Square proof\\.jpg$')
  step('the host writes the typed name with the selected format and both preset dimensions', square?.head[0] === 0xff && square.head[1] === 0xd8 && square.width === 1080 && square.height === 1080)

  await openExport()
  await sizing.selectOption('scale')
  await kit.getByTestId('photo-export-dialog-format-webp').click()
  await kit.locator('button[data-testid="photo-export-dialog-field-scale-custom"]').click()
  await custom.fill('0.5')
  await custom.press('Tab')
  await fileName.fill('Half size')
  const halfPreview = await previewAt(half.width, half.height)
  const halfWebp = await saveExport('^Half size\\.webp$')
  step('a custom half-scale export writes a half-size WebP', halfPreview && halfWebp != null && String.fromCharCode(...halfWebp.head.slice(0, 4), ...halfWebp.head.slice(8, 12)) === 'RIFFWEBP' && (halfWebp.width === null || (halfWebp.width === half.width && halfWebp.height === half.height)))

  // An image on the clipboard pastes as a new pixel layer, in the middle of the view, in one step.
  await kit.getByTestId('photo-workspace').focus()
  const layersBefore = await layerCount()
  const historyBefore = (await details()).history.length
  await frame.evaluate(async () => {
    const canvas = new OffscreenCanvas(40, 30)
    const context = canvas.getContext('2d')
    context.fillStyle = '#ff0000'
    context.fillRect(0, 0, 40, 30)
    const blob = await canvas.convertToBlob({ type: 'image/png' })
    const data = new DataTransfer()
    data.items.add(new File([blob], 'image.png', { type: 'image/png' }))
    const event = new ClipboardEvent('paste', { bubbles: true, cancelable: true, clipboardData: data })
    if (!event.clipboardData) Object.defineProperty(event, 'clipboardData', { value: data })
    document.body.dispatchEvent(event)
  })
  await until(async () => (await layerCount()) === layersBefore + 1)
  const pasted = await activeLayer()
  const view = (await frame.evaluate(() => document.querySelector('[data-testid="photo-workspace"]').getAttribute('data-view'))).split(' ').map(Number)
  const box = await frame.evaluate(() => {
    const rect = document.querySelector('[data-testid="kit-canvas-surface"]').getBoundingClientRect()
    return { left: rect.left, top: rect.top, width: rect.width, height: rect.height }
  })
  const middle = { x: view[1] + box.width / 2 / view[0], y: view[2] + box.height / 2 / view[0] }
  const pastedCenter = xywh(pasted?.area) ? { x: xywh(pasted.area)[0] + xywh(pasted.area)[2] / 2, y: xywh(pasted.area)[1] + xywh(pasted.area)[3] / 2 } : null
  step(
    'an image on the clipboard pastes as a new pixel layer in the middle of the view, in one history step',
    pasted?.kind === 'raster' && pasted.name === '粘贴的图像' && xywh(pasted.area)?.[2] === 40 && xywh(pasted.area)?.[3] === 30 && Math.abs(pastedCenter.x - Math.min(Math.max(middle.x, 0), size.width)) <= 1.5 && (await details()).history.length === historyBefore + 1,
    JSON.stringify({ kind: pasted?.kind, name: pasted?.name, bounds: xywh(pasted?.area), middle, history: (await details()).history.slice(-2) }),
  )
  await shot('pasted')

  if (which === 'chromium') {
    // The real keys and the system clipboard (Chromium lets the test grant it): Cmd+C puts the
    // layer on it as a PNG; Cmd+V of another app's image pastes that image.
    await kit.getByTestId('photo-workspace').focus()
    await page.keyboard.press(`${await primaryKey()}+KeyC`)
    const copied = await until(async () =>
      frame.evaluate(async () => {
        const items = await navigator.clipboard.read()
        const item = items.find((entry) => entry.types.includes('image/png'))
        if (!item) return false
        const bitmap = await createImageBitmap(await item.getType('image/png'))
        return bitmap.width === 40 && bitmap.height === 30
      }),
    )
    step('Cmd+C puts the layer on the system clipboard as a PNG too', copied)
    await frame.evaluate(async () => {
      const canvas = new OffscreenCanvas(24, 16)
      const context = canvas.getContext('2d')
      context.fillStyle = '#0000ff'
      context.fillRect(0, 0, 24, 16)
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': await canvas.convertToBlob({ type: 'image/png' }) })])
    })
    const keyed = await layerCount()
    await kit.getByTestId('photo-workspace').focus()
    await page.keyboard.press(`${await primaryKey()}+KeyV`)
    await until(async () => (await layerCount()) === keyed + 1)
    const keyedLayer = await activeLayer()
    step('Cmd+V pastes the system clipboard’s image as a new layer', xywh(keyedLayer?.area)?.[2] === 24 && xywh(keyedLayer?.area)?.[3] === 16, JSON.stringify(xywh(keyedLayer?.area)))
  }

  // Cmd+C then Cmd+V: the editor's own copy comes back where it was
  // (in Chromium through the system clipboard, which holds it; elsewhere from the engine's).
  const copiedLayer = await activeLayer()
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press(`${await primaryKey()}+KeyC`)
  await page.waitForTimeout(300)
  const beforeRoundTrip = await layerCount()
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press(`${await primaryKey()}+KeyV`)
  await until(async () => (await layerCount()) === beforeRoundTrip + 1)
  const roundTrip = await activeLayer()
  step('Cmd+C then Cmd+V pastes the copy as a new layer in its place', roundTrip?.id !== copiedLayer?.id && JSON.stringify(xywh(roundTrip?.area)) === JSON.stringify(xywh(copiedLayer?.area)), JSON.stringify({ from: xywh(copiedLayer?.area), to: xywh(roundTrip?.area) }))
  while ((await count('photo-error-close')) > 0) await kit.getByTestId('photo-error-close').first().click()

  // A file dragged from the computer: the canvas shows it is a drop target, and places the image
  // with its middle at the drop point.
  const dropAt = { x: box.left + box.width * 0.3, y: box.top + box.height * 0.35 }
  const viewNow = (await frame.evaluate(() => document.querySelector('[data-testid="photo-workspace"]').getAttribute('data-view'))).split(' ').map(Number)
  const expected = { x: viewNow[1] + (dropAt.x - box.left) / viewNow[0], y: viewNow[2] + (dropAt.y - box.top) / viewNow[0] }
  const drag = (type, at, files) =>
    frame.evaluate(
      async ({ type, at, files }) => {
        const data = new DataTransfer()
        for (const file of files) {
          let blob
          if (file.color) {
            const canvas = new OffscreenCanvas(file.width, file.height)
            const context = canvas.getContext('2d')
            context.fillStyle = file.color
            context.fillRect(0, 0, file.width, file.height)
            blob = await canvas.convertToBlob({ type: 'image/png' })
          } else blob = new Blob([file.text], { type: file.type })
          data.items.add(new File([blob], file.name, { type: file.type }))
        }
        const target = document.elementFromPoint(at.x, at.y) ?? document.body
        const event = new DragEvent(type, { bubbles: true, cancelable: true, clientX: at.x, clientY: at.y, dataTransfer: data })
        if (!event.dataTransfer) Object.defineProperty(event, 'dataTransfer', { value: data })
        target.dispatchEvent(event)
        return event.defaultPrevented
      },
      { type, at, files },
    )
  const logo = [{ name: 'Logo.png', type: 'image/png', color: '#00aa00', width: 20, height: 20 }]
  const allowed = await drag('dragover', dropAt, logo)
  const marked = await kit.getByTestId('photo-workspace').getAttribute('data-drop')
  await shot('drop-target')
  step('a file dragged over the canvas marks it as the drop target', allowed && marked === 'true', JSON.stringify({ allowed, marked }))
  const beforeDrop = await layerCount()
  await drag('drop', dropAt, logo)
  await until(async () => (await layerCount()) === beforeDrop + 1)
  const placed = await activeLayer()
  const placedCenter = xywh(placed?.area) ? { x: xywh(placed.area)[0] + xywh(placed.area)[2] / 2, y: xywh(placed.area)[1] + xywh(placed.area)[3] / 2 } : null
  step(
    'a dropped image is placed as a layer with its middle at the drop point',
    placed?.name === 'Logo' && xywh(placed?.area)?.[2] === 20 && Math.abs(placedCenter.x - expected.x) <= 1.5 && Math.abs(placedCenter.y - expected.y) <= 1.5 && (await kit.getByTestId('photo-workspace').getAttribute('data-drop')) === null,
    JSON.stringify({ name: placed?.name, kind: placed?.kind, bounds: xywh(placed?.area), expected }),
  )
  // On the Layers panel: placed in the middle of the image.
  const panel = await frame.evaluate(() => {
    const rect = document.querySelector('[data-testid="photo-kit-layers"]').getBoundingClientRect()
    return { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 }
  })
  const badge = [{ name: 'Badge.png', type: 'image/png', color: '#ffaa00', width: 10, height: 10 }]
  await drag('dragover', panel, badge)
  const panelMarked = await kit.getByTestId('photo-kit-layers').getAttribute('data-drop')
  const beforePanel = await layerCount()
  await drag('drop', panel, badge)
  await until(async () => (await layerCount()) === beforePanel + 1)
  const badgeLayer = await activeLayer()
  step('a file dropped on the Layers panel is placed in the middle of the image', panelMarked === 'true' && badgeLayer?.name === 'Badge' && Math.abs(xywh(badgeLayer.area)[0] + 5 - size.width / 2) <= 1 && Math.abs(xywh(badgeLayer.area)[1] + 5 - size.height / 2) <= 1, JSON.stringify({ panelMarked, bounds: xywh(badgeLayer?.area) }))

  // An induced engine error (a dropped "PNG" that is not an image) shows in the editor's words, not the engine's.
  const beforeBroken = await layerCount()
  await drag('drop', dropAt, [{ name: 'broken.png', type: 'image/png', text: 'this is not an image' }])
  await kit.getByTestId('photo-error').first().waitFor({ timeout: 10000 })
  const message = await kit.getByTestId('photo-error-message').first().textContent()
  // What shows (innerText): the editor's sentence; the engine's own text is folded under Details.
  const shownText = await kit.getByTestId('photo-error').first().innerText()
  const folded = (await kit.getByTestId('photo-error-detail').first().getAttribute('open')) === null
  await shot('error-translated')
  step('an engine error shows translated, without command ids or the engine’s English, its text folded', message === '此文件不是 Kition Photo 能读取的图像。' && folded && !/file\.placeEmbedded|`|invalid parameters|decode|base64/i.test(shownText) && (await layerCount()) === beforeBroken, shownText)
  await kit.getByTestId('photo-error-close').first().click()
  // A file that is not an image at all is refused by name, before the engine sees it.
  await drag('drop', dropAt, [{ name: 'notes.txt', type: 'text/plain', text: 'hello' }])
  await until(async () => /notes\.txt/.test((await kit.getByTestId('photo-error-message').first().textContent().catch(() => '')) ?? ''))
  step('a dropped file that is not an image is refused by name', /notes\.txt 不是 Kition Photo 能置入的图像/.test(await kit.getByTestId('photo-error-message').first().textContent()) && (await layerCount()) === beforeBroken)
  while ((await count('photo-error-close')) > 0) await kit.getByTestId('photo-error-close').first().click()

  // A long command (Surface Blur at a radius of about 60 again, by Last Filter's key) shows the progress bar
  // after half a second; the editor keeps answering meanwhile; Cancel leaves the image as it was.
  const background = flat((await details()).layers).find((layer) => layer.name === 'Background' && layer.kind === 'raster')
  await kit.getByTestId(`photo-layer-${background.id}`).click()
  await until(async () => (await details()).activeLayer === background.id)
  await kit.getByTestId('photo-menu-Filter').click()
  await kit.locator('[data-kit-ui-id="menu:Filter/Blur"]').first().hover()
  await kit.getByTestId('photo-cmd-filter.blur.surfaceBlur').click()
  await dialog.waitFor()
  const track = await kit.getByTestId('photo-dialog-param-radius-track').boundingBox()
  await page.mouse.click(track.x + track.width * 0.65, track.y + track.height / 2)
  const radiusSet = Number(await kit.getByTestId('photo-dialog-param-radius-track').getAttribute('aria-valuenow'))
  await page.waitForTimeout(400)
  await kit.getByTestId('photo-dialog-ok').click()
  await dialog.waitFor({ state: 'detached', timeout: 60000 })
  await page.waitForTimeout(300)
  const beforeLong = await details()
  await kit.getByTestId('photo-workspace').focus()
  await page.keyboard.press(`${await primaryKey()}+Alt+KeyF`)
  const shown = await until(async () => (await count('photo-busy')) === 1, 50)
  const label = shown ? await kit.getByTestId('photo-busy').getAttribute('data-label') : null
  await shot('busy')
  // The editor answers while the engine works: the File menu opens.
  await kit.getByTestId('photo-menu-File').click()
  const answering = (await count('photo-file-export-menu')) === 1
  await page.keyboard.press('Escape')
  if (shown) await kit.getByTestId('photo-busy-cancel').click()
  const gone = await until(async () => (await count('photo-busy')) === 0, 50)
  const restored = await until(async () => JSON.stringify((await details()).history) === JSON.stringify(beforeLong.history) && (await details()).historyIndex === beforeLong.historyIndex, 200)
  step('a long command shows its progress with Cancel, the editor keeps answering, and Cancel leaves the image as it was', shown && label === '上次滤镜' && answering && gone && restored, JSON.stringify({ radiusSet, shown, label, answering, gone, restored, history: (await details()).history.slice(-2) }))

  // Where the host opens files (`open-file`, dev.html?open=1), File › Open… is there: the host's
  // picker, then `host/open` with the file picked.
  await page.goto(`${origin}/dev.html?locale=zh-CN&open=1`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
  await page.waitForTimeout(800)
  await page.evaluate(async () => {
    const canvas = new OffscreenCanvas(8, 8)
    canvas.getContext('2d').fillRect(0, 0, 8, 8)
    const bytes = await (await canvas.convertToBlob({ type: 'image/png' })).arrayBuffer()
    window.devHost.files.set('Other.png', { bytes, version: 1 })
  })
  await kit.getByTestId('photo-menu-File').click()
  const openRow = await count('photo-file-open')
  if (openRow) await kit.getByTestId('photo-file-open').click()
  await until(async () => (await page.evaluate(() => window.devHost.opens.length)) > 0, 50)
  const opened = await page.evaluate(() => window.devHost.opens.map((request) => request.params?.link?.path ?? null))
  step('where the host opens files, File › Open… picks one through the host and asks the host to open it', openRow === 1 && opened.length === 1 && /Other\.png$/.test(opened[0] ?? ''), JSON.stringify({ openRow, opened }))

  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  step('the IO flow ran to its end', false, error instanceof Error ? error.stack?.split('\n').slice(0, 3).join(' ') : String(error))
} finally {
  if (failures) await context.tracing.stop({ path: `test-results/io-${which}-trace.zip` }).catch(() => undefined)
  await browser.close()
  await server.close()
}
console.log(failures ? `${failures} failed` : 'all passed')
process.exit(failures ? 1 : 0)

import { test, expect } from '@playwright/test'
import { sdk, execute, inspect } from './engine.mjs'

const name = 'Two editors.kphoto'
const peer = { principal: 'photo-ada', name: 'Ada', color: '#bd4776' }
const buffer = bytes => Array.from(bytes)

async function openPair(page) {
  const seed = sdk.PhotoDocument.create(name, 200, 120)
  execute(seed, 'layer.new.layer', { name: 'Ink' })
  const ink = inspect(seed).activeLayer
  execute(seed, 'paint.stroke', { points: [[30, 30, 1], [90, 45, 1]], size: 8, color: '#404040' })
  const group = execute(seed, 'layer.groupLayers', { name: 'Group' }).layer
  execute(seed, 'text.add', { text: 'Type here', x: 45, y: 85, size: 14 })
  const label = inspect(seed).activeLayer
  const ids = JSON.parse(seed.layerObjectIds())
  const file = seed.save(name)
  seed.free()
  await page.goto('/dev.html?locale=en-US&live=1&leases=1&presence=1')
  await expect(page.locator('#status')).toContainText('open in')
  await page.evaluate(([name, bytes]) => window.devHost.open(name, new Uint8Array(bytes).buffer), [name, buffer(file)])
  await expect(page.locator('#status')).toContainText(name + ' open in')
  expect(await page.evaluate(() => window.devHost.connection().capabilities)).toContain('live-editing')
  const [snapshot, blobs] = await page.evaluate(async () => {
    const batch = await window.devHost.connection().replica.exportChanges(new ArrayBuffer(0))
    return [batch.changes, batch.blobs].map(b => Array.from(new Uint8Array(b)))
  })
  const remote = sdk.PhotoDocument.openWithReplica(name, file, Uint8Array.from(snapshot), Uint8Array.from(blobs))
  remote.startLive(0n)
  let seq = 0
  const deliver = async (command, params) => {
    execute(remote, command, params)
    const batch = remote.exportLive()
    remote.acceptLive(BigInt(++seq), batch)
    await page.evaluate(([n, data, blobs]) => window.devHost.connection().live.receive(n, Uint8Array.from(data).buffer, Uint8Array.from(blobs).buffer), [seq, buffer(batch), buffer(remote.blobs())])
  }
  return { ink, group, label, ids, deliver, remote, kit: page.frameLocator('#kit') }
}

const run = (page, command, params) => page.evaluate(async ([command, params]) => (await window.devHost.connection().ai.run([{command, params}], false)).completed[0].result, [command, params])
const version = page => page.evaluate(async () => Array.from(new Uint8Array(await window.devHost.connection().replica.version())))
const marks = (page, presence, scope) => page.evaluate(([peer, presence, scope]) => window.devHost.setPeers([{ ...peer, selection: [], ...presence }], scope ? [{ scope, holder: { self: false, principalId: peer.principal, name: peer.name, color: peer.color } }] : []), [peer, presence, scope])

async function colourPixels(page, locator) {
  await expect(locator).toBeVisible()
  const png = await locator.screenshot()
  return page.evaluate(async bytes => {
    const image = await createImageBitmap(await (await fetch('data:image/png;base64,' + bytes)).blob())
    const canvas = document.createElement('canvas')
    canvas.width = image.width
    canvas.height = image.height
    const ctx = canvas.getContext('2d')
    ctx.drawImage(image, 0, 0)
    const { data } = ctx.getImageData(0, 0, canvas.width, canvas.height)
    let count = 0
    for (let i = 0; i < data.length; i += 4) if (data[i] === 189 && data[i + 1] === 71 && data[i + 2] === 118) count++
    return count
  }, png.toString('base64'))
}

test('peer colours, personal presence and refused edits', async ({ page }) => {
  const { kit, ids, ink, group, label, remote } = await openPair(page)
  try {
    await kit.getByTestId('photo-layer-' + ink).click()
    await expect.poll(() => page.evaluate(() => window.devHost.presences.at(-1)?.selection)).toContain(ids[ink])
    const history = () => page.evaluate(async () => (await window.devHost.connection().ai.inspect()).details.history)
    const before = await version(page), steps = await history()
    const outputs = async () => [(await run(page, 'file.export', { format: 'png' })).data, await page.evaluate(async () => (await window.devHost.connection().ai.preview(64)).png)]
    const clean = await outputs()
    expect(clean.every(x => typeof x === 'string' && x.length > 0)).toBeTruthy()
    for (const theme of ['light', 'dark']) {
      await page.evaluate(theme => window.devHost.setScheme(theme), theme)
      for (const kind of ['selection', 'lease', 'caret']) {
        await marks(page, kind === 'selection' ? { selection: [ids[ink]] } : kind === 'caret' ? { caret: { object: ids[label], field: 'text', offset: 2 } } : {}, kind === 'lease' ? 'layer:' + ids[ink] : null)
        const mark = kit.locator('[data-mark="' + kind + '"]').first()
        expect(await colourPixels(page, mark)).toBeGreaterThan(3)
        if (kind === 'caret') await expect(mark).toContainText(peer.name)
      }
      expect(await outputs()).toEqual(clean)
    }
    for (const [held, cmd, layer] of [[ink, 'layer.setProps', ink], [ink, 'layer.groupLayers', ink], [ink, 'arrange.bringForward', ink], [ink, 'layer.delete', ink], [ink, 'layer.delete', group], [group, 'layer.setProps', ink]]) {
      await marks(page, {}, 'layer:' + ids[held])
      const error = await page.evaluate(async ([command, layer]) => {
        try { await window.devHost.connection().ai.run([{ command, params: command === 'layer.setProps' ? { layer, opacity: 0.4 } : { layer } }], false) }
        catch (error) { return error.data }
      }, [cmd, layer])
      expect(error).toMatchObject({ reason: 'held', holder: { name: peer.name, color: peer.color } })
      await expect(page.locator('#status')).toContainText(peer.name)
      expect(await version(page)).toEqual(before)
      expect(await history()).toEqual(steps)
    }
  } finally { remote.free() }
})

test('a remote change during a stroke and an IME composition keeps the edit', async ({ page }) => {
  const { kit, ink, label, deliver, remote } = await openPair(page)
  try {
    const workspace = kit.getByTestId('photo-workspace')
    await kit.getByTestId('photo-layer-' + ink).click()
    await workspace.focus()
    await page.keyboard.press('b')
    const surface = await kit.getByTestId('kit-canvas-surface').boundingBox()
    const x = surface.x + surface.width / 2, y = surface.y + surface.height / 2
    await page.mouse.move(x, y)
    await page.mouse.down()
    await page.mouse.move(x + 5, y + 2)
    await deliver('layer.setProps', { layer: label, name: 'Remote' })
    await page.mouse.move(x + 15, y + 4)
    await page.mouse.up()
    await expect.poll(() => page.evaluate(async () => (await window.devHost.connection().live.export()).changes.byteLength)).toBeGreaterThan(0)
    await kit.getByTestId('photo-layer-thumb-' + label).dblclick()
    const input = kit.getByTestId('photo-type-input')
    await expect(input).toBeFocused()
    await input.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionstart', { bubbles: true, data: '' })))
    await input.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionupdate', { bubbles: true, data: '猫' })))
    const edit = kit.getByTestId('photo-type-editor')
    await expect(edit).toHaveAttribute('data-text', /猫/)
    const range = await edit.getAttribute('data-selection')
    const view = await workspace.getAttribute('data-view')
    await deliver('layer.setProps', { layer: ink, name: 'Dry ink' })
    await expect(input).toBeFocused()
    await expect(edit).toHaveAttribute('data-selection', range)
    await expect(workspace).toHaveAttribute('data-view', view)
    await input.evaluate(el => el.dispatchEvent(new CompositionEvent('compositionend', { bubbles: true, data: '猫咪' })))
    await expect(edit).toHaveAttribute('data-text', /猫咪/)
    await deliver('layer.delete', { layer: label })
    await expect(edit).toHaveCount(0)
    await expect(kit.getByTestId('photo-layer-' + label)).toHaveCount(0)
    expect((await page.evaluate(async () => (await window.devHost.connection().ai.inspect()).details)).activeLayer).not.toBe(label)
  } finally { remote.free() }
})

test('opening the file with its saved snapshot sends no change', async ({page}) => {
  await page.addInitScript(() => {
    window.photoChanged = 0
    const post = MessagePort.prototype.postMessage
    MessagePort.prototype.postMessage = function(message, ...rest) {
      if (message?.method === 'replica/changed') window.photoChanged++
      return post.call(this, message, ...rest)
    }
  })
  const {ink, remote} = await openPair(page)
  try {
    await run(page, 'layer.setProps', {layer:ink, name:'Checkpoint'})
    await page.evaluate(async () => {
      const session = window.devHost.connection()
      const batch = await session.live.export()
      await session.live.accept(1, batch.changes)
      await session.save()
    })
    const before = await version(page)
    expect(await page.evaluate(name => !!window.devHost.history.replica(name), name)).toBe(true)
    await page.evaluate(() => window.devHost.reload())
    await expect(page.locator('#status')).toContainText(name + ' open in')
    expect(await version(page)).toEqual(before)
    expect(await page.evaluate(async () => (await window.devHost.connection().live.export()).changes.byteLength)).toBe(0)
    const frame = await (await page.locator('#kit').elementHandle()).contentFrame()
    expect(await frame.evaluate(() => window.photoChanged)).toBe(0)
  } finally { remote.free() }
})

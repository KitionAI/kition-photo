// The editor's frame, menus and tool rail as the frame redesign asks (P-UI1..8), through the
// development host in Chinese, 1280 px wide: the top bar's save state, Ask Agent and More; a tool
// rail whose tools (and the tools in its flyouts) each have their own icon and say their name and
// key; an icon on every menu row and different icons on a menu's submenus; File's New Image… and
// one Export submenu; Classic keeping every menu tab's ribbon at 1280 px, without a second Undo;
// no timing readout in the status bar; an edit that saves itself.
// node tests/frame-ui.mjs [chromium|webkit]
import { chromium, webkit } from 'playwright'
import { createServer } from 'vite'

const which = process.argv[2] ?? 'chromium'
const server = await createServer({ configFile: new URL('../vite.config.ts', import.meta.url).pathname, server: { port: 0, host: '127.0.0.1' }, logLevel: 'error' })
await server.listen()
const origin = `http://127.0.0.1:${server.httpServer.address().port}`
const browser = await (which === 'webkit' ? webkit : chromium).launch()
const page = await browser.newPage({ viewport: { width: 1280, height: 860 } })
const errors = []
let failures = 0
page.on('pageerror', (error) => errors.push(error.message))
const step = (name, ok, detail = '') => {
  if (!ok) failures += 1
  console.log(`${ok ? 'PASS' : 'FAIL'} ${which} ${name}${detail ? ` - ${detail}` : ''}`)
}
const until = async (check, tries = 60) => {
  for (let i = 0; i < tries; i += 1) {
    if (await check().catch(() => false)) return true
    await page.waitForTimeout(100)
  }
  return false
}
const kit = page.frameLocator('#kit')
const MENUS = ['File', 'Edit', 'Image', 'Layer', 'Type', 'Select', 'Filter', 'View', 'Window', 'Help']
/** The menu tabs with a ribbon of their own in Classic. */
const RIBBONS = ['Edit', 'Image', 'Layer', 'Select', 'Filter', 'View']
/** The drawn icon of a button or menu row: its first svg's markup. */
const iconOf = (locator) => locator.evaluate((element) => element.querySelector('svg')?.innerHTML ?? '')
const closeMenus = async () => {
  await page.keyboard.press('Escape')
  await page.keyboard.press('Escape')
  await page.waitForTimeout(150)
}
const open = async (modes) => {
  await page.goto(`${origin}/dev.html?locale=zh-CN&modes=${modes}`)
  await page.waitForFunction(() => document.getElementById('status')?.textContent?.includes(' open in '), null, { timeout: 60000 })
  await kit.getByTestId('photo-workspace').waitFor()
  await page.waitForTimeout(800)
}

try {
  await open('menus,classic')

  // P-UI5: the top bar's right side is the save state, Ask Agent and More; no Export, Undo or Redo there.
  const top = kit.locator('.kui-frame-top')
  step('the top bar says Saved', (await kit.getByTestId('photo-save-state').getAttribute('data-state')) === 'saved')
  step('the top bar has Ask Agent and More', (await kit.getByTestId('photo-ask-agent').count()) === 1 && (await kit.getByTestId('photo-more').count()) === 1)
  step('no Export, Undo or Redo in the top bar', (await top.locator('[data-testid="photo-export"], [data-testid="photo-undo"], [data-testid="photo-redo"]').count()) === 0)
  // P-UI7: the status bar shows the image, not how long it took to open and draw.
  step('no timing readout in the status bar', (await kit.getByTestId('photo-web-stats').count()) === 0)

  // P-UI1: every tool on the rail and in its flyouts has an icon of its own, and names itself and its key.
  const tools = new Map()
  for (const button of await kit.locator('.photo-rail .kui-tool-slot > button').all()) {
    tools.set(await button.getAttribute('data-testid'), { icon: await iconOf(button), label: await button.getAttribute('aria-label') })
  }
  for (const slot of await kit.locator('.photo-rail .kui-tool-slot[data-grouped="true"]').all()) {
    await slot.click({ button: 'right' })
    const flyout = kit.locator('.kui-tool-flyout')
    await flyout.waitFor()
    // A tool the rail shows keeps the rail's label (its tooltip); the flyout adds the others.
    for (const item of await flyout.locator('[role="menuitemradio"]').all()) {
      const id = await item.getAttribute('data-testid')
      if (!tools.has(id)) tools.set(id, { icon: await iconOf(item), label: (await item.innerText()).replace(/\s+/g, ' ') })
    }
    await closeMenus()
  }
  const byIcon = new Map()
  for (const [id, { icon }] of tools) byIcon.set(icon, [...(byIcon.get(icon) ?? []), id])
  const shared = [...byIcon.values()].filter((ids) => ids.length > 1)
  step('every tool has its own icon', tools.size >= 45 && shared.length === 0, `${tools.size} tools; shared: ${JSON.stringify(shared)}`)
  step('the healing tools differ', Boolean(tools.get('photo-tool-Healing')) && tools.get('photo-tool-SpotHealing')?.icon !== tools.get('photo-tool-Healing')?.icon)
  step('the two type tools differ', Boolean(tools.get('photo-tool-VerticalType')) && tools.get('photo-tool-Type')?.icon !== tools.get('photo-tool-VerticalType')?.icon)
  step('a tool names itself and its key', tools.get('photo-tool-Move')?.label === '移动工具 (V)' && tools.get('photo-tool-Brush')?.label === '画笔工具 (B)', JSON.stringify([tools.get('photo-tool-Move')?.label, tools.get('photo-tool-Brush')?.label]))

  // P-UI2: every row of every menu has an icon; a menu's submenus have different icons.
  const bare = []
  const sameSubmenus = []
  for (const menu of MENUS) {
    await kit.getByTestId(`photo-menu-${menu}`).click()
    const rows = kit.locator('[role="menu"]').last().locator('[role="menuitem"], [role="menuitemradio"], [role="menuitemcheckbox"]')
    await rows.first().waitFor()
    const seen = new Map()
    for (const row of await rows.all()) {
      if (!(await row.isVisible())) continue
      const name = (await row.innerText()).split('\n')[0].trim()
      const icon = await iconOf(row)
      if (!icon) bare.push(`${menu}: ${name}`)
      if ((await row.getAttribute('aria-haspopup')) === 'menu') {
        if (seen.has(icon)) sameSubmenus.push(`${menu}: ${seen.get(icon)} = ${name}`)
        seen.set(icon, name)
      }
    }
    await closeMenus()
  }
  step('every menu row has an icon', bare.length === 0, bare.join(', '))
  step('the submenus of a menu have different icons', sameSubmenus.length === 0, sameSubmenus.join(', '))

  // P-UI3: File's own New is New Image… beside the host's New; Export ▸ is there once, and the
  // export rows of Photo's own are rows that say what they export.
  await kit.getByTestId('photo-menu-File').click()
  const fileMenu = kit.locator('[role="menu"]').last()
  await fileMenu.locator('[role="menuitem"]').first().waitFor()
  const fileRows = (await fileMenu.locator('[role="menuitem"]').allInnerTexts()).map((text) => text.split('\n')[0].trim())
  step('File › New Image…', (await kit.getByTestId('photo-file-new-document').innerText()).includes('新建图像…'))
  step('File has one Export submenu', fileRows.filter((text) => text === '导出').length === 1, JSON.stringify(fileRows))
  step('File › Export Color Lookup Tables… and Export Paths…', (await kit.getByTestId('photo-cmd-file.export.colorLookupTables').innerText()).includes('导出颜色查找表…') && (await kit.getByTestId('photo-cmd-path.export').innerText()).includes('导出路径…'))
  // H6: a PSD open saves as Kition's own image; it offers no PSD export of itself.
  step('File › Save as Kition Image… with a PSD open', (await kit.getByTestId('photo-file-save-as-kphoto').innerText()).includes('另存为 Kition 图像…') && (await kit.getByTestId('photo-file-export-psd').count()) === 0)
  await kit.getByTestId('photo-file-save-as-kphoto').click()
  step('it writes Sample.kphoto beside the PSD', await until(() => page.evaluate(() => window.devHost.files.has('Sample.kphoto')), 100))
  await closeMenus()
  await kit.getByTestId('photo-menu-File').click()
  await closeMenus()

  // P-UI6: an edit saves itself; the top bar says Saved again and offers no Save button.
  const version = () => page.evaluate(() => window.devHost.files.get('Sample.psd')?.version ?? 0)
  const before = await version()
  await page.evaluate(() => window.devHost.connection().ai.run([{ command: 'layer.new.layer', params: {} }], false, { origin: 'system' }))
  step('an edit saves without Save', await until(async () => (await version()) > before, 100), `version ${before} → ${await version()}`)
  step('and the top bar says Saved', await until(async () => (await kit.getByTestId('photo-save-state').getAttribute('data-state')) === 'saved', 60))
  step('no Save button left', (await kit.getByTestId('photo-save').count()) === 0)

  // P-UI4: Classic keeps every menu tab's ribbon at 1280 px (a submenu without the tab's common
  // commands is one drop-down button), and Edit's ribbon draws Undo once, in the history group.
  await open('classic,menus')
  const stepped = []
  for (const menu of RIBBONS) {
    await kit.getByTestId(`ribbon-tab-${menu}`).click()
    await page.waitForTimeout(500)
    if ((await kit.locator('.kui-app').first().getAttribute('data-mode')) !== 'classic') {
      stepped.push(menu)
      break
    }
    if (menu === 'Edit') step('Edit\'s ribbon draws Undo once', (await kit.locator('[data-kit-ui-id="command:edit.undo"], [data-kit-ui-id="action:undo"]').count()) === 1)
    if (menu === 'Layer') step('Layer\'s submenus are drop-down buttons', (await kit.locator('[data-testid="photo-ribbon-menu-Layer/New Adjustment Layer"]').count()) === 1)
  }
  step('Classic keeps every menu tab\'s ribbon at 1280 px', stepped.length === 0, stepped.join(', '))
  step('no page errors', errors.length === 0, errors.join(' | '))
} catch (error) {
  failures += 1
  console.log(`FAIL ${which} ${error instanceof Error ? error.message.split('\n')[0] : String(error)}`)
} finally {
  await browser.close()
  await server.close()
}
process.exit(failures ? 1 : 0)

import { useImperativeHandle, useLayoutEffect, type KeyboardEvent, type RefObject } from 'react'
import { catalogTabs, fileTab, registerCommandIcons, shortcutMatches, TesseraIcons, useFrameShortcuts, useKitEditor, useUi, type FileMenuRow, type FrameTab, type KitCommand, type KitEditor, type MenuAction, type MenuRow, type Phrases, type Strings } from '@kition/base/editor'
import { PHOTO_MENUS } from './catalog'
import { PhotoMenuRibbon } from './PhotoMenuRibbon'
import { isHiddenCommand, isHiddenInMenus } from './hidden'
import type { Dialogs } from '../dialogs/DialogHost'
import { windowShown, type DockTabs, type WindowState } from './kitMenus'

/** A key handler the shell calls before its own: true when it took the key. */
export type MenuKeys = (event: KeyboardEvent<HTMLDivElement>) => boolean

const KIT = 'kit:'
/** Menus kept in a read-only document. */
const VIEW_MENUS = ['View', 'Window', 'Help']

/** Catalog rows whose shortcut the shell does not bind: Kition's own rows, and engine rows the engine gives another key or none (rows the engine lacks have no key). */
const unbound = (row: MenuRow, engine: ReadonlyMap<string, KitCommand>) =>
  Boolean(row.shortcut) && row.command !== '---' && !isHiddenInMenus(row) && (row.command.startsWith(KIT) || (engine.has(row.command) && engine.get(row.command)!.shortcut !== row.shortcut))

/** Commands on a key with no modifier that the editor's own keys answer: the colours and the brush's size. */
const EDITOR_KEYS: ReadonlySet<string> = new Set(['tool.swapColors', 'tool.defaultColors', 'tool.decreaseBrushSize', 'tool.increaseBrushSize'])

/** Whether `command` is on a key with no modifier (Q, \\) that nothing else answers: the shell binds none of them. */
export const onBareKey = (command: Pick<KitCommand, 'id' | 'shortcut'>) => command.shortcut?.length === 1 && !EDITOR_KEYS.has(command.id) && !isHiddenCommand(command.id)

/** Upstream's catalog while every selected layer is hidden: Hide Layers is the way back. */
const MENUS_WHILE_HIDDEN: typeof PHOTO_MENUS = PHOTO_MENUS.map((row) => (row.command === 'layer.hideLayers' ? { ...row, label: 'Show Layers', command: 'layer.showLayers' } : row))

/** The rows each menu tab's ribbon shows (the most-used), by menu; `kit:` rows keep their prefix. */
const PHOTO_PRIMARY: Record<string, readonly string[]> = {
  Edit: ['edit.undo', 'edit.redo', 'edit.fill', 'edit.stroke', 'edit.transform.again', 'edit.transform.flipHorizontal'],
  Image: ['image.imageSize', 'image.canvasSize', 'image.crop', 'image.trim', 'image.autoTone', 'image.autoContrast', 'image.autoColor', 'image.adjustments.levels', 'image.adjustments.curves', 'image.adjustments.hueSaturation'],
  Layer: ['layer.new.layer', 'layer.new.layerViaCopy', 'layer.duplicate', 'layer.delete', 'layer.mergeDown', 'layer.mergeVisible', 'layer.flattenImage'],
  Select: ['edit.selectAll', 'edit.deselectAll', 'select.inverse', 'select.colorRange', 'select.subject', 'select.modify.feather', 'select.transformSelection'],
  Filter: ['filter.lastFilter', 'filter.blur.gaussianBlur', 'filter.sharpen.unsharpMask', 'filter.noise.addNoise', 'filter.noise.reduceNoise', 'filter.liquify'],
  View: ['kit:view.zoomIn', 'kit:view.zoomOut', 'kit:view.fitOnScreen', 'kit:view.actualPixels'],
}

/**
 * Photo's menus as the editor frame's tabs: upstream's catalog without the rows a browser cannot
 * run or the editor has not built yet, and Kition's own rows (Window and Type › Panels rows,
 * checked while their panel or bar shows, with `dock` saying which tab each group shows; View's
 * zoom rows; Help). An engine row runs through `onCommand` (the dialog host's `invoke`, so a "…"
 * row asks first); `before` puts Kition's own actions at the top of a menu (File › New…).
 */
export function photoMenuTabs({ windows, dock, onKitCommand, onCommand, before, phrase, viewChecked, viewerHides, layersHidden = false }: { windows: WindowState; dock: DockTabs; onKitCommand: (command: string) => void; onCommand: (command: string) => void; before?: Readonly<Record<string, readonly MenuAction[]>>; phrase: Phrases; viewChecked?: (command: string) => boolean | undefined; viewerHides?: (command: string) => boolean; layersHidden?: boolean }): FrameTab[] {
  // `viewChecked`: the check marks of View's rows the editor answers (Rulers, Show, Snap).
  // `viewerHides`: in a read-only document, the rows that edit, left out rather than greyed.
  // `layersHidden`: every selected layer is hidden.
  const hidden = viewerHides ? (row: MenuRow) => isHiddenInMenus(row) || viewerHides(row.command) : isHiddenInMenus
  return catalogTabs(layersHidden ? MENUS_WHILE_HIDDEN : PHOTO_MENUS, { phrase, hidden, onKitCommand, onCommand, before, checked: (command) => windowShown(windows, command, dock) ?? viewChecked?.(command), view: VIEW_MENUS }).map((tab) =>
    PHOTO_PRIMARY[tab.id] && tab.menu ? { ...tab, ribbon: <PhotoMenuRibbon tab={tab} tree={tab.menu} primary={PHOTO_PRIMARY[tab.id]} onCommand={onCommand} /> } : tab,
  )
}

/** The File menu's shared rows (KitCommon CM-S1): the SDK draws them, in their order, with the shared labels. */
const SHARED_FILE = new Set(['file.newFromTemplate', 'file.import', 'file.place', 'file.saveCopy', 'file.export', 'file.print', 'file.properties'])

/**
 * The rows of upstream's File › Export submenu that Photo keeps, as rows of their own: the shared
 * Export ▸ holds the image formats, and a second "Export ▸" beside it could not be told apart.
 */
const OWN_EXPORTS: Readonly<Record<string, string>> = { 'file.export.colorLookupTables': 'file.exportLookupTables', 'path.export': 'file.exportPaths' }

/** The icons of Photo's own File submenus, by upstream's name (the menu path is the shown label). */
const FILE_SUBMENU_ICONS = { Generate: TesseraIcons.ImageUpIcon, Automate: TesseraIcons.WorkflowIcon, Scripts: TesseraIcons.SquareTerminalIcon } as const

/**
 * Photo's own File rows, in upstream's order, for the File menu's group of the kit's own (CM-S1):
 * the catalog's File rows a browser runs, without the shared ones; Export's rows as rows of their
 * own (`OWN_EXPORTS`), and another submenu (Automate, Scripts, Generate) as a submenu of its rows.
 */
export function photoFileRows(phrase: Phrases, t: Strings): FileMenuRow[] {
  const own: Array<FileMenuRow & { path?: string }> = []
  const submenus = new Map<string, Array<{ label: string; command: string; shortcut?: string | null }>>()
  for (const row of PHOTO_MENUS) {
    if (row.path[0] !== 'File' || row.command === '---' || SHARED_FILE.has(row.command) || isHiddenInMenus(row)) continue
    const item = { label: OWN_EXPORTS[row.command] ? t(OWN_EXPORTS[row.command]) : phrase(row.label), command: row.command, ...(row.shortcut ? { shortcut: row.shortcut } : {}) }
    if (row.path.length < 2 || OWN_EXPORTS[row.command]) {
      own.push(item)
      continue
    }
    const name = row.path[1]
    let rows = submenus.get(name)
    if (!rows) {
      rows = []
      submenus.set(name, rows)
      own.push({ label: phrase(name), rows })
      // The SDK names a kit's own File submenu by its shown label (`File/<label>`), so its icon is
      // registered under that label, in the editor's language.
      const icon = FILE_SUBMENU_ICONS[name as keyof typeof FILE_SUBMENU_ICONS]
      if (icon) registerCommandIcons({ [`File/${phrase(name)}`]: icon })
    }
    rows.push(item)
  }
  return own
}

/**
 * The File menu (KitCommon CM-S1), the SDK's: Export… and Properties… in their places with the
 * shared labels, Photo's own rows in the group between them, and `before`, the host's actions the
 * editor offers (New Image…, Open…, Save, Save As…), at the top.
 */
export function photoFileTab(editor: Pick<KitEditor, 'byId' | 'host' | 't'>, { phrase, t, onKitCommand, onCommand, before }: { phrase: Phrases; t: Strings; onKitCommand: (command: string) => void; onCommand: (command: string) => void; before?: readonly MenuAction[] }): FrameTab {
  return fileTab(editor, { own: photoFileRows(phrase, t), hidden: (row: string | MenuRow) => isHiddenCommand(typeof row === 'string' ? row : row.command), onKitCommand, onCommand, ...(before ? { before } : {}) })
}

/**
 * Answers the catalog shortcuts the shell does not bind (F7 Layers, Cmd+Alt+I Image Size; Q Quick
 * Mask, a key with no modifier) through `keys`, refusing what the host denies, and every shortcut of a command that asks first (Cmd+L
 * Levels, Shift+F5 Fill, Shift+F6 Feather): it opens the dialog instead of the shell running the
 * command with the engine's defaults. The keys of commands hidden on the web (Cmd+Alt+W Close
 * All) are the shell's to skip (`hiddenCommands`), so a host button can still take them. It draws
 * nothing; it sits inside the editor provider for the editor's state.
 */
export function PhotoMenuKeys({ onKitCommand, keys, dialogs, showShortcuts }: { showShortcuts: RefObject<(() => void) | null>; onKitCommand: (command: string) => void; keys: RefObject<MenuKeys | null>; dialogs: Dialogs }) {
  const { byId, commands, enabled, run } = useKitEditor()
  const shortcuts = useFrameShortcuts()
  useImperativeHandle(showShortcuts, () => () => shortcuts?.show(), [shortcuts])
  const ui = useUi()
  useLayoutEffect(() => {
    keys.current = (event) => {
      // A command that asks first takes its key whatever happens next: the shell must not run it bare.
      const asking =
        PHOTO_MENUS.find((item) => item.shortcut && !item.command.startsWith(KIT) && shortcutMatches(item.shortcut, event, undefined, true) && !isHiddenInMenus(item) && dialogs.asks(item.command))?.command ??
        commands.find((command) => command.shortcut && shortcutMatches(command.shortcut, event, undefined, true) && !isHiddenCommand(command.id) && dialogs.asks(command.id))?.id
      if (asking) {
        dialogs.open(asking)
        return true
      }
      const row = PHOTO_MENUS.find((item) => unbound(item, byId) && shortcutMatches(item.shortcut!, event, undefined, true))
      if (row?.command.startsWith(KIT)) {
        if (ui.state(`control:${row.command.slice(KIT.length)}`, row.path).denied) return false
        onKitCommand(row.command)
        return true
      }
      const command = row?.command ?? commands.find((item) => onBareKey(item) && shortcutMatches(item.shortcut!, event, undefined, true))?.id
      if (!command || !enabled(command) || ui.state(`command:${command}`, row?.path).denied) return false
      void run(command)
      return true
    }
  })
  return null
}

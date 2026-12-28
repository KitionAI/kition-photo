import { EditorFrame, useKitEditor, useUi, type EditorFrameProps, type KitShortcutRow } from '@kition/base/editor'
import { PHOTO_TOOLS } from '../tools/catalog'
import { PHOTO_MENUS } from './catalog'
import { isHiddenInMenus } from './hidden'

/**
 * Photo's own rows in the frame's one list of keyboard shortcuts (KitCommon CM-S8), beside the
 * engine's commands the frame lists itself: the tools' letters, in the rail's order (the tools of
 * one letter together), and the menu rows whose key the editor answers rather than an engine
 * command (Kition's own rows: Window's panels, View's zoom, Edit › Free Transform; and catalog rows
 * whose key differs from their command's), each under its menu.
 */
export function PhotoFrame(props: EditorFrameProps) {
  const { phrase, byId, t } = useKitEditor()
  const ui = useUi()
  const visible = (id: string, path?: readonly string[]) => {
    const state = ui.state(id, path)
    return !state.hidden && !state.denied
  }
  const rows: KitShortcutRow[] = []
  const byKey = new Map<string, string[]>()
  for (const tool of PHOTO_TOOLS) if (tool.key && visible(`tool:${tool.id}`)) byKey.set(tool.key, [...(byKey.get(tool.key) ?? []), phrase(tool.label)])
  for (const [key, labels] of byKey) rows.push({ group: t('help.tools'), label: labels.join(', '), keys: [key] })
  const seen = new Set<string>()
  for (const row of PHOTO_MENUS) {
    if (!row.shortcut || row.command === '---' || isHiddenInMenus(row) || seen.has(row.command)) continue
    const own = row.command.startsWith('kit:') || (byId.has(row.command) && byId.get(row.command)!.shortcut !== row.shortcut)
    const id = row.command.startsWith('kit:') ? `control:${row.command.slice(4)}` : `command:${row.command}`
    if (!own || !visible(id, row.path) || !visible(id)) continue
    seen.add(row.command)
    rows.push({ group: phrase(row.path[0]), label: phrase(row.label), keys: [row.shortcut] })
  }
  return <EditorFrame {...props} shortcuts={rows} />
}

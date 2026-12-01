import type { KitCommand, KitShortcutRow, Phrases } from '@kition/sdk/editor'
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
export function photoShortcuts(phrase: Phrases, byId: ReadonlyMap<string, KitCommand>, tools: string): KitShortcutRow[] {
  const rows: KitShortcutRow[] = []
  const byKey = new Map<string, string[]>()
  for (const tool of PHOTO_TOOLS) if (tool.key) byKey.set(tool.key, [...(byKey.get(tool.key) ?? []), phrase(tool.label)])
  for (const [key, labels] of byKey) rows.push({ group: tools, label: labels.join(', '), keys: [key] })
  const seen = new Set<string>()
  for (const row of PHOTO_MENUS) {
    if (!row.shortcut || row.command === '---' || isHiddenInMenus(row) || seen.has(row.command)) continue
    const own = row.command.startsWith('kit:') || (byId.has(row.command) && byId.get(row.command)!.shortcut !== row.shortcut)
    if (!own) continue
    seen.add(row.command)
    rows.push({ group: phrase(row.path[0]), label: phrase(row.label), keys: [row.shortcut] })
  }
  return rows
}

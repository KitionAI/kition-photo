import { catalogMenuTree, CommandButton, CommandItem, commandIcon, MenuItem, RibbonButton, RibbonGroup, RibbonMenu, RibbonStack, useKitEditor, useUi, type CatalogNode, type FrameTab, type MenuRow, type MenuTree } from '@kition/base/editor'

const rowId = (row: MenuRow) => row.command.startsWith('kit:') ? `control:${row.command.slice(4)}` : `command:${row.command}`
const rowsIn = (nodes: readonly CatalogNode[]): MenuRow[] => nodes.flatMap((node) => node.kind === 'row' ? [node.row] : node.kind === 'submenu' ? rowsIn(node.children) : [])
/** A row's icon, as its menu row draws it (`kit:` rows by their id without the prefix). */
const iconOf = (row: MenuRow, byId: ReturnType<typeof useKitEditor>['byId']) => commandIcon(byId.get(row.command) ?? { id: row.command.replace(/^kit:/, ''), title: row.label })
type Submenu = Extract<CatalogNode, { kind: 'submenu' }>

/** A catalog action in Photo's ribbon, with the same menu policies and dispatch as its menu row (`onCommand`: a "…" row asks first). */
function PhotoMenuAction({ row, tree, primary, onCommand }: { row: MenuRow; tree: MenuTree; primary: boolean; onCommand: (command: string) => void }) {
  const { byId, phrase, testId } = useKitEditor()
  const ui = useUi()
  const id = rowId(row)
  const state = ui.state(id, row.path)
  if (state.hidden || ui.state(id).hidden) return null
  const label = phrase(row.label)
  const pressed = tree.checked?.(row.command)
  const icon = iconOf(row, byId)
  if (row.command.startsWith('kit:')) {
    return <RibbonButton label={label} icon={icon} primary={primary} pressed={pressed} disabled={state.disabled} onClick={() => { if (!state.denied) tree.onKitCommand?.(row.command) }} data-testid={`${testId}-${id.replace(':', '-')}`} data-kit-ui-id={id} />
  }
  return <CommandButton command={row.command} label={label} icon={icon} primary={primary} pressed={pressed} disabled={state.disabled} onRun={onCommand} />
}

/**
 * A submenu as one drop-down button of the ribbon: its label and icon (the menu row's), and its
 * rows, as the menu draws them, when it opens. Nested submenus' rows follow in order.
 */
function PhotoSubmenuButton({ sub, tree, onCommand }: { sub: Submenu; tree: MenuTree; onCommand: (command: string) => void }) {
  const { byId, phrase, testId } = useKitEditor()
  const ui = useUi()
  const rows = rowsIn(sub.children).filter((row) => !ui.state(rowId(row), row.path).hidden && !ui.state(rowId(row)).hidden)
  if (!rows.length) return null
  return (
    <RibbonMenu icon={commandIcon({ id: sub.path, title: sub.label })} label={phrase(sub.label)} testId={`${testId}-ribbon-menu-${sub.path}`}>
      {rows.map((row, index) => {
        const id = rowId(row)
        const state = ui.state(id, row.path)
        if (row.command.startsWith('kit:')) return <MenuItem key={`${row.command}@${index}`} icon={iconOf(row, byId)} label={phrase(row.label)} disabled={state.disabled} checked={tree.checked?.(row.command)} onSelect={() => { if (!state.denied) tree.onKitCommand?.(row.command) }} uiId={id} />
        return <CommandItem key={`${row.command}@${index}`} command={row.command} path={row.path} label={phrase(row.label)} icon={iconOf(row, byId)} shortcut={row.shortcut ?? undefined} checked={tree.checked?.(row.command)} onRun={onCommand} />
      })}
    </RibbonMenu>
  )
}

/**
 * A menu tab's ribbon in Classic, through the SDK's public ribbon composition API. The tab's own
 * rows are its first group, with a drop-down button for each submenu that holds none of the tab's
 * common commands (`primary`); a submenu that holds one is a group of its own, its rows as buttons.
 * So a menu of many submenus (Layer has sixteen) still fits a 1280 px window instead of stepping
 * the whole editor down to Menus. Undo and Redo are not drawn again: Classic's ribbon starts with
 * them. Menus mode uses the tab's catalog.
 */
export function PhotoMenuRibbon({ tab, tree, primary, onCommand }: { tab: FrameTab; tree: MenuTree; primary: readonly string[]; onCommand: (command: string) => void }) {
  const { byId, phrase } = useKitEditor()
  const ui = useUi()
  const nodes = catalogMenuTree(tree.rows,
    (row) => !tree.hidden?.(row) && !ui.state(rowId(row), row.path).hidden && !ui.state(rowId(row)).hidden,
    (path) => ui.buttons(`menu:${path}`).length > 0 && !ui.state(`menu:${path}`).hidden,
  ).find((menu) => menu.label === tab.id)?.children ?? []
  // The history group at the ribbon's start holds Undo and Redo while the host shows them there.
  const above = new Set([...(ui.state('action:undo').hidden ? [] : ['edit.undo']), ...(ui.state('action:redo').hidden ? [] : ['edit.redo'])])
  const own = nodes.flatMap((node) => node.kind === 'row' && !above.has(node.row.command) ? [node.row] : [])
  const submenus = nodes.flatMap((node) => node.kind === 'submenu' && rowsIn(node.children).length ? [node] : [])
  // A submenu the host adds buttons to stays a group, where its buttons go.
  const grouped = submenus.filter((sub) => rowsIn(sub.children).some((row) => primary.includes(row.command)) || ui.buttons(`menu:${sub.path}`).length > 0)
  const folded = submenus.filter((sub) => !grouped.includes(sub))
  const first = own[0]
  return (
    <>
      {own.length || folded.length ? (
        <RibbonGroup id={`menu:${tab.id}`} label={tab.label} icon={first ? iconOf(first, byId) : undefined}>
          <RibbonStack>
            {own.map((row, index) => <PhotoMenuAction key={`${row.command}@${index}`} row={row} tree={tree} primary={primary.includes(row.command)} onCommand={onCommand} />)}
            {folded.map((sub) => <PhotoSubmenuButton key={sub.path} sub={sub} tree={tree} onCommand={onCommand} />)}
          </RibbonStack>
        </RibbonGroup>
      ) : null}
      {grouped.map((sub) => (
        <RibbonGroup key={sub.path} id={`menu:${sub.path}`} label={phrase(sub.label)} icon={commandIcon({ id: sub.path, title: sub.label })}>
          <RibbonStack>
            {rowsIn(sub.children).map((row, index) => <PhotoMenuAction key={`${row.command}@${index}`} row={row} tree={tree} primary={primary.includes(row.command)} onCommand={onCommand} />)}
          </RibbonStack>
        </RibbonGroup>
      ))}
    </>
  )
}

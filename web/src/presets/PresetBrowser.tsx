import { useEffect, useRef, useState, type CSSProperties, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react'
import { createPortal } from 'react-dom'
import { ContextMenu, IconButton, KitElement, MenuItem, MenuSeparator, PanelFooter, SubMenu, TesseraIcons, toast, useKitEditor, useKitStore, type ContextMenuPoint } from '@kition/base/editor'
import { Slider } from '@kition/tessera/ui'
import { DEFAULT_PRESET_VIEW, PRESET_SIZE, groupOpen, groupTaken, isList, nameTaken, presetLabel, toggleGroup, validPresetView, type PresetGroup, type PresetItem, type PresetView } from './library'

const { ChevronDownIcon, ChevronRightIcon, FolderPlusIcon, PlusIcon, TrashIcon } = TesseraIcons

/** How far the pointer moves (px) before a press on a preset drags it. */
const DRAG_START = 4
/** Where a dragged preset can be dropped to become a fill layer. */
const CANVAS = '[data-testid="kit-canvas-surface"]'

type Named = { kind: 'preset' | 'group'; key: string; name: string }

type Props = {
  /** The panel (`gradients`, `patterns`): its test ids, and the key of its size and open groups. */
  panel: string
  /** The Kit UI element prefix of its controls (`gradient`, `pattern`). */
  control: string
  label: string
  groups: readonly PresetGroup[]
  /** The key of the preset the tools paint with. */
  current: string | null
  /** A preset's picture at `side` CSS pixels, or none while it is drawn. */
  picture: (key: string, side: number) => CSSProperties
  /** A click: the preset becomes the current one. */
  onPick: (key: string) => void
  /** A double-click, or a drop on the canvas: a new fill layer of it. */
  onApply: (key: string) => void
  /** One of the library's group edits (`…presets.edit`). */
  onEdit: (params: Record<string, unknown>) => Promise<unknown>
  /** A new preset in `group`; answers its key and name, to be named at once. */
  onNew: (group: string | undefined) => Promise<PresetItem | null>
  newLabel: string
  /** Rows of the panel's own under a menu's. */
  menuEnd?: ReactNode
  children?: ReactNode
}

/**
 * A preset library in its groups, as the Gradients and Patterns panels show it: a group opens and
 * closes with a click; a click on a preset makes it the current one, a double-click (or a drop on
 * the canvas) adds a fill layer of it, and a drop on a group moves it there. Its menu renames,
 * deletes and moves; the footer has the pictures' size (the smallest is a list with names), a new
 * group, a new preset and Delete. The arrow keys move between presets, F2 renames and Delete deletes.
 */
export function PresetBrowser({ panel, control, label, groups, current, picture, onPick, onApply, onEdit, onNew, newLabel, menuEnd, children }: Props) {
  const { phrase, t } = useKitEditor()
  const [view, setView] = useKitStore<PresetView>('kit.photo', `presets.${panel}`, { initial: DEFAULT_PRESET_VIEW, validate: validPresetView })
  const [selected, setSelected] = useState<string | null>(null)
  const [renaming, setRenaming] = useState<Named | null>(null)
  const [menu, setMenu] = useState<{ at: ContextMenuPoint; of: Named } | null>(null)
  const [drag, setDrag] = useState<{ key: string; x: number; y: number; over: string | null } | null>(null)
  const press = useRef<{ key: string; x: number; y: number; dragged: boolean } | null>(null)
  const list = useRef<HTMLDivElement>(null)

  const show = (name: string) => presetLabel(name, phrase)
  const all = groups.flatMap((group) => group.items)
  const chosen = all.find((item) => item.key === (selected ?? current)) ?? null
  const homeOf = (key: string) => groups.find((group) => group.items.some((item) => item.key === key))?.name
  const rows = isList(view.size)
  // The grid is one stop for Tab: the chosen preset while its group is open, else the first shown.
  const shown = groups.flatMap((group, index) => (groupOpen(view, index, group.name) ? group.items : []))
  const stop = shown.find((item) => item.key === chosen?.key) ?? shown[0]

  const pick = (key: string) => {
    setSelected(key)
    onPick(key)
  }
  const remove = (key: string) => {
    setSelected(null)
    void onEdit({ action: 'delete', preset: key })
  }
  const rename = (from: Named, text: string | null) => {
    setRenaming(null)
    list.current?.focus({ preventScroll: true })
    const name = text?.trim()
    if (!name || name === from.name || name === show(from.name)) return
    if (from.kind === 'group' ? groupTaken(groups, from.name, name) : nameTaken(groups, from.key, name)) {
      toast('warning', t('presets.nameTaken', { name }))
      return
    }
    if (from.kind === 'group') {
      // The group stays open or closed under its new name.
      if (view.toggled.includes(from.name)) setView({ ...view, toggled: view.toggled.map((other) => (other === from.name ? name : other)) })
      void onEdit({ action: 'renameGroup', group: from.name, name })
      return
    }
    // A preset whose key is its name is known by the new one.
    if (from.key === from.name) setSelected(name)
    void onEdit({ action: 'rename', preset: from.key, name })
  }
  const addGroup = async () => {
    const made = (await onEdit({ action: 'newGroup', name: phrase('Group') })) as { group?: string } | null
    if (made?.group) setRenaming({ kind: 'group', key: made.group, name: made.group })
  }
  const add = async () => {
    const home = chosen ? homeOf(chosen.key) : undefined
    const made = await onNew(home)
    if (!made) return
    setSelected(made.key)
    setRenaming({ kind: 'preset', ...made })
  }

  // A preset made or found in a closed group opens it, so it is seen and can be named.
  useEffect(() => {
    if (renaming?.kind !== 'preset') return
    const index = groups.findIndex((group) => group.items.some((item) => item.key === renaming.key))
    if (index >= 0 && !groupOpen(view, index, groups[index].name)) setView(toggleGroup(view, groups[index].name))
  }, [groups, renaming, setView, view])

  const over = (x: number, y: number) => {
    const at = document.elementFromPoint(x, y)
    const group = at?.closest<HTMLElement>('[data-preset-group]')
    if (group && list.current?.contains(group)) return `group:${group.dataset.presetGroup}`
    return at?.closest(CANVAS) ? 'canvas' : null
  }
  const dragging = (item: PresetItem) => ({
    onPointerDown: (event: PointerEvent<HTMLButtonElement>) => {
      if (event.button === 0) press.current = { key: item.key, x: event.clientX, y: event.clientY, dragged: false }
    },
    onPointerMove: (event: PointerEvent<HTMLButtonElement>) => {
      const from = press.current
      if (!from || from.key !== item.key) return
      if (!from.dragged) {
        if (Math.hypot(event.clientX - from.x, event.clientY - from.y) < DRAG_START) return
        from.dragged = true
        event.currentTarget.setPointerCapture(event.pointerId)
      }
      setDrag({ key: item.key, x: event.clientX, y: event.clientY, over: over(event.clientX, event.clientY) })
    },
    onPointerUp: (event: PointerEvent<HTMLButtonElement>) => {
      const from = press.current
      if (!from?.dragged) return
      const to = over(event.clientX, event.clientY)
      setDrag(null)
      if (to === 'canvas') onApply(item.key)
      else if (to && to.slice('group:'.length) !== homeOf(item.key)) void onEdit({ action: 'move', preset: item.key, to: to.slice('group:'.length) })
    },
    onPointerCancel: () => {
      press.current = null
      setDrag(null)
    },
  })
  useEffect(() => {
    if (!drag) return
    const escape = (event: globalThis.KeyboardEvent) => {
      if (event.key !== 'Escape') return
      event.preventDefault()
      event.stopPropagation()
      press.current = null
      setDrag(null)
    }
    window.addEventListener('keydown', escape, true)
    return () => window.removeEventListener('keydown', escape, true)
  }, [drag])

  /** The arrow keys go from preset to preset: up and down to the nearest one above or below. */
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const at = (event.target as HTMLElement).closest<HTMLElement>('[data-preset]')
    if (!at || event.altKey || event.ctrlKey || event.metaKey) return
    const item = all.find((one) => one.key === at.dataset.preset)
    if (item && event.key === 'F2') setRenaming({ kind: 'preset', ...item })
    else if (item && (event.key === 'Delete' || event.key === 'Backspace')) remove(item.key)
    else {
      const cells = [...(list.current?.querySelectorAll<HTMLElement>('[data-preset]') ?? [])]
      const index = cells.indexOf(at)
      let next: HTMLElement | undefined
      if (event.key === 'ArrowRight') next = cells[index + 1]
      else if (event.key === 'ArrowLeft') next = cells[index - 1]
      else if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
        const down = event.key === 'ArrowDown'
        const box = at.getBoundingClientRect()
        const beyond = cells.map((cell) => ({ cell, to: cell.getBoundingClientRect() })).filter(({ to }) => (down ? to.top > box.top + 1 : to.top < box.top - 1))
        const row = beyond.length ? (down ? Math.min(...beyond.map(({ to }) => to.top)) : Math.max(...beyond.map(({ to }) => to.top))) : 0
        next = beyond.filter(({ to }) => Math.abs(to.top - row) < 1).sort((a, b) => Math.abs(a.to.left - box.left) - Math.abs(b.to.left - box.left))[0]?.cell
      } else return
      next?.focus()
    }
    event.preventDefault()
    event.stopPropagation()
  }

  const openMenu = (event: { preventDefault: () => void; clientX: number; clientY: number; currentTarget: Element }, of: Named) => {
    event.preventDefault()
    const box = event.currentTarget.getBoundingClientRect()
    setMenu({ at: event.clientX || event.clientY ? { x: event.clientX, y: event.clientY } : { x: box.left + 16, y: box.bottom }, of })
  }
  const nameField = (of: Named) => <NameField key={`${of.kind}:${of.key}`} name={show(of.name)} label={phrase(of.kind === 'group' ? 'Rename Group…' : 'Rename…')} onDone={(text) => rename(of, text)} />
  const dragged = drag ? all.find((item) => item.key === drag.key) : null

  return (
    <div className="photo-presets" data-testid={`photo-${panel}`}>
      {children}
      <KitElement id={`control:${control}.presets.list`}>
        <div className="photo-presets-groups" ref={list} tabIndex={-1} onKeyDown={onKeyDown} aria-label={label} role="group" data-list={rows || undefined}>
          {groups.map((group, index) => {
            const open = groupOpen(view, index, group.name)
            const named: Named = { kind: 'group', key: group.name, name: group.name }
            const Arrow = open ? ChevronDownIcon : ChevronRightIcon
            return (
              <section key={group.name} className="photo-presets-group" data-preset-group={group.name} data-drop={(drag?.over === `group:${group.name}` && homeOf(drag.key) !== group.name) || undefined}>
                {renaming?.kind === 'group' && renaming.key === group.name ? (
                  nameField(renaming)
                ) : (
                  <button type="button" className="photo-presets-head" aria-expanded={open} onClick={() => setView(toggleGroup(view, group.name))} onContextMenu={(event) => openMenu(event, named)} data-testid={`photo-${panel}-group-${group.name}`}>
                    <Arrow size={12} aria-hidden="true" />
                    <span>{phrase(group.name)}</span>
                    <span className="photo-presets-count">{group.items.length}</span>
                  </button>
                )}
                {open && group.items.length ? (
                  <div className="photo-presets-grid" style={{ '--preset-size': `${view.size}px` } as CSSProperties}>
                    {group.items.map((item) => {
                      const being = renaming?.kind === 'preset' && renaming.key === item.key
                      return (
                        <div key={item.key} className="photo-presets-item">
                          <button
                            type="button"
                            className="photo-presets-cell"
                            title={rows ? undefined : show(item.name)}
                            aria-label={show(item.name)}
                            aria-pressed={chosen?.key === item.key}
                            tabIndex={stop?.key === item.key ? 0 : -1}
                            data-preset={item.key}
                            data-testid={`photo-${panel}-preset-${item.name}`}
                            onClick={(event) => {
                              // The click that ends a drag, and the second of a double-click, pick nothing.
                              if (press.current?.dragged) press.current = null
                              else if (event.detail < 2) pick(item.key)
                            }}
                            onDoubleClick={() => onApply(item.key)}
                            onContextMenu={(event) => openMenu(event, { kind: 'preset', ...item })}
                            {...dragging(item)}
                          >
                            <span className="photo-presets-picture" style={picture(item.key, view.size)} />
                            {rows && !being ? <span className="photo-presets-name">{show(item.name)}</span> : null}
                          </button>
                          {being && rows ? nameField(renaming) : null}
                        </div>
                      )
                    })}
                  </div>
                ) : null}
                {/* In the grid there is no room beside a picture: its name is typed under the group. */}
                {!rows && renaming?.kind === 'preset' && open && group.items.some((item) => item.key === renaming.key) ? nameField(renaming) : null}
              </section>
            )
          })}
        </div>
      </KitElement>
      <PanelFooter
        start={
          <KitElement id={`control:${control}.presets.size`}>
            <Slider className="photo-presets-size" min={PRESET_SIZE.min} max={PRESET_SIZE.max} step={1} value={view.size} label={phrase('Thumbnail size (smallest: list)')} onChange={(size) => setView({ ...view, size })} testId={`photo-${panel}-size`} />
          </KitElement>
        }
        end={
          <>
            <KitElement id={`control:${control}.presets.newGroup`}>
              <IconButton icon={FolderPlusIcon} label={phrase('Create new group')} onClick={() => void addGroup()} data-testid={`photo-${panel}-new-group`} />
            </KitElement>
            <KitElement id={`control:${control}.presets.new`}>
              <IconButton icon={PlusIcon} label={newLabel} onClick={() => void add()} data-testid={`photo-${panel}-new`} />
            </KitElement>
            <KitElement id={`control:${control}.presets.delete`}>
              <IconButton icon={TrashIcon} label={phrase('Delete')} disabled={!chosen} onClick={() => chosen && remove(chosen.key)} data-testid={`photo-${panel}-delete`} />
            </KitElement>
          </>
        }
      />
      <KitElement id={`control:${control}.presets.menu`}>
        <ContextMenu at={menu?.at ?? null} onClose={() => setMenu(null)} label={label} testId={`photo-${panel}-menu`}>
          {menu ? (
            <>
              {menu.of.kind === 'group' ? (
                <>
                  <MenuItem label={phrase('Rename Group…')} onSelect={() => setRenaming(menu.of)} uiId={`control:${control}.presets.menu`} testId={`photo-${panel}-menu-renameGroup`} />
                  <MenuItem label={phrase('Delete Group')} onSelect={() => void onEdit({ action: 'deleteGroup', group: menu.of.key })} uiId={`control:${control}.presets.menu`} testId={`photo-${panel}-menu-deleteGroup`} />
                </>
              ) : (
                <>
                  <MenuItem label={t('presets.newLayer')} onSelect={() => onApply(menu.of.key)} uiId={`control:${control}.presets.menu`} testId={`photo-${panel}-menu-apply`} />
                  <MenuSeparator />
                  <MenuItem label={phrase('Rename…')} onSelect={() => setRenaming(menu.of)} uiId={`control:${control}.presets.menu`} testId={`photo-${panel}-menu-rename`} />
                  <MenuItem label={phrase('Delete')} onSelect={() => remove(menu.of.key)} uiId={`control:${control}.presets.menu`} testId={`photo-${panel}-menu-delete`} />
                  {groups.length > 1 ? (
                    <SubMenu label={phrase('Move to')} path={`${panel}/move`} uiId={`control:${control}.presets.menu`} testId={`photo-${panel}-menu-move`}>
                      {groups
                        .filter((group) => group.name !== homeOf(menu.of.key))
                        .map((group) => (
                          <MenuItem key={group.name} label={phrase(group.name)} onSelect={() => void onEdit({ action: 'move', preset: menu.of.key, to: group.name })} uiId={`control:${control}.presets.menu`} testId={`photo-${panel}-menu-move-${group.name}`} />
                        ))}
                    </SubMenu>
                  ) : null}
                </>
              )}
              {menuEnd}
            </>
          ) : null}
        </ContextMenu>
      </KitElement>
      {drag && dragged
        ? createPortal(
            <span className="photo-presets-ghost" data-drop={drag.over ? true : undefined} style={{ ...picture(dragged.key, 40), left: drag.x, top: drag.y }} aria-hidden="true" data-testid={`photo-${panel}-ghost`} />,
            document.body,
          )
        : null}
    </div>
  )
}

/** The name typed in place: Enter or leaving keeps it, Escape does not. */
function NameField({ name, label, onDone }: { name: string; label: string; onDone: (text: string | null) => void }) {
  const field = useRef<HTMLInputElement>(null)
  const over = useRef(false)
  const done = (text: string | null) => {
    if (over.current) return
    over.current = true
    onDone(text)
  }
  useEffect(() => {
    field.current?.focus()
    field.current?.select()
  }, [])
  return (
    <input
      ref={field}
      className="kui-input photo-presets-rename"
      defaultValue={name}
      aria-label={label}
      onBlur={(event) => done(event.target.value)}
      onKeyDown={(event) => {
        event.stopPropagation()
        if (event.key === 'Enter') done(event.currentTarget.value)
        else if (event.key === 'Escape') done(null)
      }}
      data-testid="photo-presets-rename"
    />
  )
}

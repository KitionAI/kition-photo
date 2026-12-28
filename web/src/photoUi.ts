import { defineKitUi } from '@kition/base/editor'
import { RAIL_TOOLS } from './tools/catalog'
import { PHOTO_MENUS } from './menus/catalog'
import { isHiddenInMenus } from './menus/hidden'
import { OPTION_ELEMENTS } from './options/controls'
import { DOCK_PANELS, PANEL_CONTROLS } from './panels/dock'

/**
 * Every element the Photo editor draws (Kit UI protocol section 9): its menu catalog (the rows the
 * menu bar can draw, with Kition's own rows) and its own tools, panels (each dock tab,
 * `panel:<tab>`; a group's strip carries its active tab's id), and controls (the rail's column toggle, colours, and Quick Mask button,
 * the options bar and each of its fields, `control:options.<field>`, the status bar's own part, the dialogs' OK, Cancel and Preview, `control:dialog.<button>`, and
 * the panels' own, `control:<panel>.<name>`), and the frame's comments button (`command:view.comments`).
 * Ids are public: a host hides or disables them by these names.
 */
export const PHOTO_UI = defineKitUi({
  tabs: [{ id: 'tab:home', label: 'homeTab' }],
  tools: RAIL_TOOLS.map((tool) => ({ id: `tool:${tool.id}`, label: tool.label })),
  panels: DOCK_PANELS,
  controls: [
    { id: 'control:colors', label: 'colors' },
    { id: 'control:quickMask', label: 'Edit in Quick Mask Mode' },
    { id: 'control:toolRail.columns', label: 'railTwoColumns' },
    { id: 'control:options', label: 'toolOptions' },
    { id: 'control:status', label: 'Status Bar' },
    // Every command dialog's OK, Cancel and Preview (`dialogs/DialogFrame.tsx`).
    { id: 'control:dialog.ok', label: 'OK' },
    { id: 'control:dialog.cancel', label: 'Cancel' },
    { id: 'control:dialog.preview', label: 'Preview' },
    ...OPTION_ELEMENTS,
    ...PANEL_CONTROLS,
  ],
  // The frame's comments button in the top bar (`command:view.comments`, KitCommon CM-C10) runs
  // the frame's own command, which no engine menu lists: declared under View, where the panel toggles.
  menus: [...PHOTO_MENUS.filter((row) => !isHiddenInMenus(row)), { path: ['View'], label: 'Comments', shortcut: null, command: 'view.comments' }],
})

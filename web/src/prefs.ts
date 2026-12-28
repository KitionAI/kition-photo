import { useKitStore } from '@kition/base/editor'

/**
 * Edit › Preferences › General: only settings
 * that take effect in this editor. Kept in the kit store, so they last across sessions and every
 * Photo tab follows them.
 */
export type PhotoPrefs = {
  /** The painting tools' cursor: the brush's outline, or a precise crosshair (Caps Lock gives the other). */
  brushCursor: 'outline' | 'precise'
  /** The plain wheel zooms about the pointer instead of scrolling. */
  zoomWithWheel: boolean
  /** The Move tool's Show Transform Controls, set when the preference is saved. */
  showTransform: boolean
  /**
   * Use Shift Key for Tool Switch: the engine's preference, which the
   * tool keys read; kept here too so it lasts, and given to the engine of each document opened.
   * On by default: a tool's key again keeps
   * the tool, Shift with it cycles the slot.
   */
  shiftToolSwitch: boolean
  /** Free Transform's corners keep the proportions, and Shift frees them (the default); off, Shift keeps them. */
  proportionalTransform: boolean
}

/** The engine's preference behind Use Shift Key for Tool Switch (upstream's Preferences › Tools). */
export const SHIFT_SWITCH = 'tools.useShiftKeyForToolSwitch'

export const DEFAULT_PREFS: PhotoPrefs = { brushCursor: 'outline', zoomWithWheel: false, showTransform: false, shiftToolSwitch: true, proportionalTransform: true }

/** A stored value as preferences: each known field of the right kind, the default for the rest. */
export function validPrefs(raw: unknown): PhotoPrefs | undefined {
  if (!raw || typeof raw !== 'object') return undefined
  const value = raw as Record<string, unknown>
  return {
    brushCursor: value.brushCursor === 'precise' ? 'precise' : 'outline',
    zoomWithWheel: value.zoomWithWheel === true,
    showTransform: value.showTransform === true,
    shiftToolSwitch: value.shiftToolSwitch !== false,
    proportionalTransform: value.proportionalTransform !== false,
  }
}

/** The preferences and their setter (one owner: the editor passes them to the dialog). */
export function usePhotoPrefs() {
  return useKitStore<PhotoPrefs>('kit.photo', 'preferences', { initial: DEFAULT_PREFS, validate: validPrefs })
}

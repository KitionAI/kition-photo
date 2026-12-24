// Imports carry `.ts` so `node --test` loads this module as it is.
import { blendLabel, humanize } from './params.ts'
import { contourLabel } from './layerStyle.ts'

/** The editor's strings and upstream's phrases (`useKitEditor`'s `t` and `phrase`). */
export type Words = { t: (key: string, values?: Record<string, string | number>) => string; phrase: (english: string) => string }

/** The editor's own string `key`, or null when its catalogs lack it (the editor's `t` answers the key itself then, or upstream's phrase of it). */
function own({ t }: Words, key: string) {
  const text = t(key)
  return text === key ? null : text
}

/**
 * The labels a person sees for parameters whose name is not the label: a parameter's name follows
 * the commands' vocabulary, the label the editor's habit (a stroke's width is its Size, a filter's
 * variety its Type). By command, then parameter; English, through upstream's phrases.
 */
const LABELS: Readonly<Record<string, Readonly<Record<string, string>>>> = {
  'layer.layerStyle.stroke': { width: 'Size' },
  'edit.smartScale': { scaleX: 'Width', scaleY: 'Height' },
  'filter.distort.wave': { kind: 'Type' },
  'filter.pixelate.mezzotint': { kind: 'Type' },
  'filter.stylize.extrude': { kind: 'Type' },
  'image.mode.duotone': { kind: 'Type' },
  'filter.stylize.tiles': { count: 'Number of Tiles' },
  'layer.editableFilter.blendingOptions': { index: 'Filter Number (0 Is the Lowest)' },
  'file.export.saveForWebLegacy': { scale: 'Percent' },
  'file.automate.contactSheetII': { fontFamily: 'Font' },
  'image.analysis.placeScaleMarker': { fontFamily: 'Font' },
  'select.focusArea': { range: 'In-Focus Range' },
  'slice.set': { kind: 'Slice Type', url: 'URL', message: 'Message Text', altText: 'Alt Text', cellText: 'Cell Text' },
  'slice.divide': { horizontal: 'Slices Down', vertical: 'Slices Across' },
}

/**
 * The same for a choice whose word means something else in another dialog (a radial blur's Zoom, a
 * lens flare's zoom lens): by command, then parameter, then value.
 */
const OPTION_LABELS: Readonly<Record<string, Readonly<Record<string, Readonly<Record<string, string>>>>>> = {
  'image.applyImage': { blending: { add: 'Add Channels' } },
  'image.calculations': { blending: { add: 'Add Channels' } },
  'filter.render.lensFlare': { lens: { zoom: '50-300mm Zoom' } },
  'image.adjustments.selectiveColor': { colors: { whites: 'White' } },
  'layer.newAdjustmentLayer.selectiveColor': { colors: { whites: 'White' } },
}

/**
 * A parameter's label: the label table's for `command`, else the editor's own (`param.<key>` in
 * `strings.ts`), else its name in Title Case through upstream's phrases ("Radius" → "半径"). Never
 * the raw key.
 */
export function paramLabel(words: Words, key: string, command?: string) {
  const shown = command ? LABELS[command]?.[key] : undefined
  // A label upstream's catalog translates for another place ("Type" is its Type menu) has the editor's own words.
  return shown ? (own(words, `label.${shown}`) ?? words.phrase(shown)) : (own(words, `param.${key}`) ?? words.phrase(humanize(key)))
}

/**
 * A choice's label: the choice table's for `command` and its parameter `key`, else the editor's own
 * (`option.<value>`), a blend mode's upstream label, else the value in Title Case through upstream's
 * phrases.
 */
export function optionLabel(words: Words, value: string, command?: string, key?: string) {
  const shown = command && key ? OPTION_LABELS[command]?.[key]?.[value] : undefined
  if (shown) return own(words, `label.${shown}`) ?? words.phrase(shown)
  return own(words, `option.${value}`) ?? words.phrase(blendLabel(value) ?? contourLabel(value) ?? humanize(value))
}

/** A command's title for its dialog: upstream's phrase of it, without the trailing "…". */
export function dialogTitle(words: Words, title: string) {
  return words.phrase(title).replace(/\s*(…|\.\.\.)\s*$/, '')
}

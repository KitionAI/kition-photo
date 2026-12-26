// Imports carry `.ts` so `node --test` loads this module as it is.
import { BLEND_MODES as LAYER_BLEND_MODES } from '../tools/options.ts'
import { shownAngle, storedAngle } from '../angles.ts'
import { hexOf, toEngine } from '../engineColor.ts'
import { shownPercent, storedRatio } from '../percent.ts'
import { PHOTO_FILTERS } from '../photoFilters.ts'

/**
 * A command's parameters as the generic dialog's fields: a slider for a
 * number with a range, a number field for one without, a drop-down for a choice, a check box, a
 * colour, or a text field. The keys every command shares (which layer, region, target, colours for
 * this call, the undo coalescing) and the ones a person never sets (a random seed, raw JSON) are
 * left out, so the engine's defaults apply to them. Pure, so it is tested without a browser.
 */

type SchemaNode = {
  type?: string
  description?: string
  enum?: unknown[]
  default?: unknown
  minimum?: number
  maximum?: number
  unit?: string
  oneOf?: SchemaNode[]
}

/** A command as the engine lists it (`KitCommand`'s fields this module reads). */
export type ParamsCommand = { id: string; params?: string | null; schema?: unknown }

/** Keys every command (or every pixel command) shares: not the dialog's to ask. */
export const SHARED_KEYS: ReadonlySet<string> = new Set(['at', 'coalesce', 'layer', 'region', 'target', 'backgroundColor', 'foregroundColor', 'seed', 'add', 'path', 'document', 'file', 'dir'])

/**
 * Keys that say what a command acts on, which the control that opened the dialog gives: not asked,
 * and passed along as given. `slice.set`'s alignments number an HTML table's nine cells, which no
 * control names yet.
 */
export const GIVEN_KEYS: Readonly<Record<string, readonly string[]>> = {
  'slice.set': ['slice', 'number', 'horizontalAlign', 'verticalAlign', 'cellTextIsHtml'],
  'slice.divide': ['slice', 'number'],
}

/** Values a dialog has no control for: a gradient fill layer's end colour is its gradient's, set in the gradient editor; Smart Scale's size is asked in percent alone; one document is open, and Apply Image's sources are asked with its layers (`sources.ts`). */
const NOT_ASKED: Readonly<Record<string, readonly string[]>> = { 'layer.newFillLayer.gradient': ['to'], 'edit.smartScale': ['width', 'height'], 'image.applyImage': ['sourceDocument', 'sourceInvert', 'maskDocument', 'maskInvert'] }

/** A new fill or adjustment layer's name, which the editor gives it (`layerNames.ts`); Layer › New asks for one. */
const namedByTheEditor = (command: string, key: string) => key === 'name' && /^layer\.new(Fill|Adjustment)Layer\./.test(command)

/** The part of `given` that names what the command acts on (`GIVEN_KEYS`), for its params. */
export function givenTarget(command: string, given: Readonly<Record<string, unknown>> | undefined): Record<string, unknown> {
  return Object.fromEntries(Object.entries(given ?? {}).filter(([key, value]) => value !== undefined && GIVEN_KEYS[command]?.includes(key)))
}

export type ParamField =
  | { key: string; kind: 'slider'; min: number; max: number; softMax: number; decimals: number; initial: number; counterClockwise?: true; percent?: true }
  | { key: string; kind: 'number'; min: number; max: number; decimals: number; initial: number | null; counterClockwise?: true; percent?: true }
  | { key: string; kind: 'choice'; options: readonly string[]; initial: string }
  | { key: string; kind: 'check'; initial: boolean }
  /**
   * `current`: it starts at the editor's foreground or background colour each time, never at the
   * last OK's. `follows`: choosing another option of that field gives it the option's colour.
   */
  | { key: string; kind: 'color'; initial: string; current?: true; follows?: { key: string; colors: Readonly<Record<string, string>> } }
  | { key: string; kind: 'text'; initial: string }

const NUMBER = String.raw`-?\d+(?:\.\d+)?`

/** The range and default the compact `params` text gives a key (`"radius":0.1..1000=1`), if any. */
export function rangeFromParams(params: string | null | undefined, key: string): { min: number; max: number; initial?: number } | null {
  if (!params) return null
  const match = new RegExp(String.raw`"${key}":(${NUMBER})\.\.(${NUMBER})(?:=(${NUMBER}))?`).exec(params)
  if (!match) return null
  const [min, max] = [Number(match[1]), Number(match[2])]
  if (!(min < max)) return null
  return match[3] === undefined ? { min, max } : { min, max, initial: Number(match[3]) }
}

/** The range a description gives ("0.1 to 1000", "-180 to 180"), if any. */
export function rangeFromDescription(description: string | undefined): { min: number; max: number } | null {
  const match = description ? new RegExp(String.raw`^\s*(${NUMBER})\s+to\s+(${NUMBER})`).exec(description) : null
  if (!match) return null
  const [min, max] = [Number(match[1]), Number(match[2])]
  return min < max ? { min, max } : null
}

/** Decimals a value keeps: integers none; a narrow range two, a wide one one. */
function decimalsFor(integer: boolean, min: number, max: number) {
  if (integer) return 0
  return max - min <= 20 ? 2 : 1
}

/**
 * The slider's own range: a very wide one (Gaussian Blur's radius to 1000) slides to 250, and
 * the typed value still reaches the maximum.
 */
export function softMaxFor(min: number, max: number) {
  return max - min > 500 && min >= 0 ? Math.min(max, 250) : max
}

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value))

/**
 * Starting values for parameters whose engine default asks nothing useful:
 * New Guide has no default position, New Guide Layout's zero columns make no guides, and a warp has
 * no default style (its first, Custom, bends nothing), one part down and across divides no slice,
 * and a flame's own colour has no default; these dialogs start with a value.
 */
// Written as [key, value] pairs: the engine's preferences scan (`prefs_usage.rs`) reads a key written
// as an object member in any web source as a preference being read.
const STARTING: Readonly<Record<string, Readonly<Record<string, number | string>>>> = Object.fromEntries(
  ([
    ['view.newGuide', [['position', 0]]],
    ['view.newGuideLayout', [['columns', 8], ['gutter', 20]]],
    ['edit.transform.warp', [['style', 'arc']]],
    ['layer.objectLayers.warp', [['style', 'arc']]],
    ['slice.divide', [['horizontal', 2], ['vertical', 2]]],
    // Its colour is used only with Use Custom Color, and has no default: a flame's orange, not black.
    ['filter.render.flame', [['color', '#ff8c1a']]],
    // Left out, the filter keeps its own; a dialog's slider shows it whole.
    ['layer.editableFilter.blendingOptions', [['opacity', 1]]],
  ] as const).map(([command, values]) => [command, Object.fromEntries(values)]),
)

/** The editor's colours, for the parameters that default to one of them. */
export type CurrentColors = { foreground: string; background: string }
const PLAIN_COLORS: CurrentColors = { foreground: '#000000', background: '#ffffff' }

/** Colours that belong to another parameter's choice: a photo filter's own. */
const PHOTO_FILTER_COLOR = { color: { key: 'filter', colors: Object.fromEntries(PHOTO_FILTERS.map(([id, , color]) => [id, color])) } }
const FOLLOWS: Readonly<Record<string, Readonly<Record<string, { key: string; colors: Readonly<Record<string, string>> }>>>> = {
  'image.adjustments.photoFilter': PHOTO_FILTER_COLOR,
  'layer.newAdjustmentLayer.photoFilter': PHOTO_FILTER_COLOR,
}

/**
 * A colour's field. It starts where the engine's default is, which the schema gives in words
 * (`default {"rgb":"#FFFFFF"}`, `default foreground`): a dialog left as it opened does what the
 * command does by itself.
 */
function colorField(command: ParamsCommand, key: string, node: SchemaNode, colors: CurrentColors): ParamField {
  const follows = FOLLOWS[command.id]?.[key]
  if (follows) {
    const choices = (command.schema as Record<string, SchemaNode> | null)?.[follows.key]
    const first = choices?.default ?? choices?.enum?.[0]
    return { key, kind: 'color', initial: (typeof first === 'string' ? follows.colors[first] : undefined) ?? '#000000', follows }
  }
  const starting = STARTING[command.id]?.[key]
  if (typeof starting === 'string') return { key, kind: 'color', initial: starting }
  const said = /\bdefault (?:the )?(?:(foreground|background)|\{"rgb":"(#[0-9a-f]{6})"\})/i.exec(node.description ?? '')
  if (said?.[1]) return { key, kind: 'color', initial: colors[said[1].toLowerCase() as keyof CurrentColors], current: true }
  const plain = typeof node.default === 'string' && /^#[0-9a-f]{6}$/i.test(node.default) ? node.default : null
  return { key, kind: 'color', initial: plain ?? hexOf(node.default) ?? said?.[2]?.toLowerCase() ?? '#000000' }
}

/** One key's field, or null when the dialog does not ask for it. */
export function fieldFor(command: ParamsCommand, key: string, node: SchemaNode, colors: CurrentColors = PLAIN_COLORS): ParamField | null {
  if (SHARED_KEYS.has(key) || GIVEN_KEYS[command.id]?.includes(key) || NOT_ASKED[command.id]?.includes(key) || namedByTheEditor(command.id, key)) return null
  const starting = STARTING[command.id]?.[key]
  if (node.enum?.length && node.enum.every((value) => typeof value === 'string')) {
    const options = node.enum as string[]
    const wanted = starting ?? node.default
    const initial = typeof wanted === 'string' && options.includes(wanted) ? wanted : options[0]
    return { key, kind: 'choice', options, initial }
  }
  if (node.type === 'boolean') return { key, kind: 'check', initial: node.default === true }
  if (node.type === 'number' || node.type === 'integer') {
    const integer = node.type === 'integer'
    const range =
      rangeFromParams(command.params, key) ??
      rangeFromDescription(node.description) ??
      (node.minimum !== undefined && node.maximum !== undefined && node.minimum < node.maximum ? { min: node.minimum, max: node.maximum } : null)
    const fallback = typeof starting === 'number' ? starting : typeof node.default === 'number' ? node.default : undefined
    if (range) {
      const initial = clamp(fallback ?? ('initial' in range && typeof range.initial === 'number' ? range.initial : Math.max(range.min, Math.min(0, range.max))), range.min, range.max)
      return { key, kind: 'slider', min: range.min, max: range.max, softMax: Math.max(initial, softMaxFor(range.min, range.max)), decimals: decimalsFor(integer, range.min, range.max), initial }
    }
    return { key, kind: 'number', min: node.minimum ?? -1_000_000, max: node.maximum ?? 1_000_000, decimals: integer ? 0 : 2, initial: fallback ?? null }
  }
  if (node.type === 'string') {
    if (/colou?r$/i.test(key)) return colorField(command, key, node, colors)
    // A free blend-mode name ("normal", "multiply", …) reads as a choice of the modes.
    // `blending` works channel by channel (Apply Image, Calculations): it has two sums of its own and no mode of whole colours.
    if (key === 'blending') return { key, kind: 'choice', options: CHANNEL_BLENDING, initial: typeof node.default === 'string' && CHANNEL_BLENDING.includes(node.default) ? node.default : 'normal' }
    if (key === 'mode' || key === 'blend') return { key, kind: 'choice', options: BLEND_MODES, initial: typeof node.default === 'string' && BLEND_MODES.includes(node.default) ? node.default : 'normal' }
    return { key, kind: 'text', initial: typeof node.default === 'string' ? node.default : '' }
  }
  // A colour (`kdm.Color`, an object in the schema) shows as a colour field; it sends the object.
  if ((node.type === 'json' || node.type === 'object') && /colou?r$/i.test(key)) return colorField(command, key, node, colors)
  // Arrays, objects, JSON and either-or values keep the engine's defaults.
  return null
}

/**
 * The angle parameters a person sees and types counter-clockwise (`angles.ts`): the engine takes
 * them clockwise (x+ toward y+), the dialog shows the customary sign.
 */
export const COUNTER_CLOCKWISE: Readonly<Record<string, readonly string[]>> = {
  'layer.layerStyle.globalLight': ['angle'],
  'filter.blur.motionBlur': ['angle'],
  'filter.stylize.emboss': ['angle'],
  'filter.stylize.oilPaint': ['angle'],
  'filter.render.relight': ['angle'],
  'filter.render.lightingEffects': ['angle'],
  'filter.blurGallery.tiltShift': ['angle'],
  'gradient.presets.apply': ['angle'],
  'layer.newFillLayer.gradient': ['angle'],
  'layer.newFillLayer.pattern': ['angle'],
  'pattern.presets.apply': ['angle'],
  'edit.fill': ['angle'],
  'paint.bucket': ['angle'],
}

/** A numeric field as the dialog shows it when its angle is shown counter-clockwise: range and start turned over. */
function counterClockwise(field: ParamField): ParamField {
  if (field.kind === 'slider') {
    const initial = shownAngle(field.initial)
    return { ...field, min: -field.max, max: -field.min, softMax: Math.max(initial, -field.min), initial, counterClockwise: true }
  }
  if (field.kind === 'number') return { ...field, min: -field.max, max: -field.min, initial: field.initial === null ? null : shownAngle(field.initial), counterClockwise: true }
  return field
}

/**
 * A numeric field the engine takes as a ratio (`"unit": "ratio"`, 1 is 100%), as the dialog shows
 * it: in percent (`percent.ts`).
 */
function inPercent(field: ParamField): ParamField {
  if (field.kind === 'slider') {
    const [min, max, initial] = [shownPercent(field.min), shownPercent(field.max), shownPercent(field.initial)]
    return { ...field, min, max, softMax: Math.max(initial, shownPercent(field.softMax)), decimals: decimalsFor(false, min, max), initial, percent: true }
  }
  if (field.kind === 'number') return { ...field, min: shownPercent(field.min), max: shownPercent(field.max), initial: field.initial === null ? null : shownPercent(field.initial), percent: true }
  return field
}

/** The fields the generic dialog shows for `command`, in the schema's order. */
export function paramFields(command: ParamsCommand, colors: CurrentColors = PLAIN_COLORS): ParamField[] {
  const schema = (command.schema ?? {}) as Record<string, SchemaNode>
  const turned = COUNTER_CLOCKWISE[command.id] ?? []
  return Object.entries(schema).flatMap(([key, node]) => {
    const field = fieldFor(command, key, node, colors)
    if (!field) return []
    if (node.unit === 'ratio') return [inPercent(field)]
    return [turned.includes(key) ? counterClockwise(field) : field]
  })
}

export type ParamValues = Record<string, string | number | boolean | null>

/** The fields' starting values: the remembered ones where they still fit, else each field's own. */
export function initialValues(fields: readonly ParamField[], remembered: Readonly<Record<string, unknown>> = {}): ParamValues {
  return Object.fromEntries(
    fields.map((field) => {
      const kept = remembered[field.key]
      return [field.key, fits(field, kept) ? (kept as string | number | boolean | null) : field.initial]
    }),
  )
}

/** The values a dialog keeps for the next time: not the ones that start at the editor's current colours. */
export function keptValues(fields: readonly ParamField[], values: ParamValues): ParamValues {
  const current = new Set(fields.filter((field) => field.kind === 'color' && field.current).map((field) => field.key))
  return Object.fromEntries(Object.entries(values).filter(([key]) => !current.has(key)))
}

/** The values with `key` set, and every colour that follows it set to the new choice's own. */
export function withValue(fields: readonly ParamField[], values: ParamValues, key: string, value: ParamValues[string]): ParamValues {
  const followed = fields.flatMap((field) => {
    const color = field.kind === 'color' && field.follows?.key === key && typeof value === 'string' ? field.follows.colors[value] : undefined
    return color ? [[field.key, color] as const] : []
  })
  return { ...values, [key]: value, ...Object.fromEntries(followed) }
}

/** Whether `value` is one `field` can show. */
export function fits(field: ParamField, value: unknown): boolean {
  switch (field.kind) {
    case 'slider':
    case 'number':
      return (value === null && field.kind === 'number') || (typeof value === 'number' && Number.isFinite(value) && value >= field.min && value <= field.max)
    case 'choice':
      return typeof value === 'string' && field.options.includes(value)
    case 'check':
      return typeof value === 'boolean'
    case 'color':
      return typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value)
    case 'text':
      return typeof value === 'string'
  }
}

/** The command's parameters from the fields' values: an empty text or number leaves its key out (the engine's default). */
export function paramsOf(fields: readonly ParamField[], values: ParamValues): Record<string, unknown> {
  const out: Record<string, unknown> = {}
  for (const field of fields) {
    const value = values[field.key]
    if (value === null || value === undefined) continue
    if (field.kind === 'text' && value === '') continue
    if (field.kind === 'color' && typeof value === 'string') out[field.key] = toEngine(value)
    else if ((field.kind === 'slider' || field.kind === 'number') && typeof value === 'number' && field.percent) out[field.key] = storedRatio(value)
    else out[field.key] = (field.kind === 'slider' || field.kind === 'number') && field.counterClockwise && typeof value === 'number' ? storedAngle(value) : value
  }
  return out
}

/** The layer blend modes, as the engine names them (upstream's list, `tools/options.ts`). */
export const BLEND_MODES: string[] = LAYER_BLEND_MODES.map(([mode]) => mode)

/** The blends of Apply Image and Calculations: the layer modes that work on one channel, and Add beside Subtract. */
export const CHANNEL_BLENDING: string[] = BLEND_MODES.filter((mode) => !['dissolve', 'darkerColor', 'lighterColor', 'hue', 'saturation', 'color', 'luminosity'].includes(mode)).flatMap((mode) => (mode === 'subtract' ? ['add', mode] : [mode]))

/** A blend mode's English label ("Linear Dodge (Add)"), or null for another word. */
export function blendLabel(mode: string): string | null {
  return LAYER_BLEND_MODES.find(([value]) => value === mode)?.[1] ?? null
}

/**
 * Words for a key or a choice in English Title Case ("cellSize" → "Cell Size", "gray-gamma-2.2" →
 * "Gray Gamma 2.2"), the form upstream's translation catalogs list them in.
 */
export function humanize(word: string) {
  const spaced = word
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/[-_]+/g, ' ')
    .trim()
  return spaced.replace(/(^|\s)([a-z])/g, (_, space: string, letter: string) => `${space}${letter.toUpperCase()}`)
}

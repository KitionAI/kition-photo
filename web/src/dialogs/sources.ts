/**
 * The sources Apply Image, Calculations and Match Color take from the document: which layer (or the
 * whole picture as it shows), which of its channels, inverted or not, and a mask to work through.
 * The engine takes each as one value (`source: {layer, channel, invert}`); the dialog asks for them
 * one by one, and `withSources` puts them together again.
 */
import type { PhotoInfo } from '../photo'
import { shownName } from '../layerNames.ts'
import type { ParamField, ParamValues } from './params'

type Words = { t: (key: string, values?: Record<string, string | number>) => string; phrase: (english: string) => string }

/** A source in a dialog: `gray` when one plane is taken from it, `mask` when it may be none. */
type Part = { name: string; gray?: true; mask?: true }

const PARTS: Readonly<Record<string, readonly Part[]>> = {
  'image.applyImage': [{ name: 'source' }, { name: 'mask', gray: true, mask: true }],
  'image.calculations': [{ name: 'source1', gray: true }, { name: 'source2', gray: true }, { name: 'mask', gray: true, mask: true }],
}
const MATCH_COLOR = 'image.adjustments.matchColor'

/** The layer kinds with pixels of their own to read. */
const hasPixels = (kind: string) => !['Group', 'Adjustment', 'Fill'].includes(kind)

/** A field of the dialog with the labels of its choices; a mask's come after the command's own fields. */
export type SourceField = { field: ParamField; labels: Record<string, string>; last: boolean }

/** The fields of `command`'s sources, for the document as it is and the layers chosen in `values`. */
export function sourceFields(command: string, info: Pick<PhotoInfo, 'layers' | 'channels' | 'hasSelection'>, values: ParamValues, { t, phrase }: Words): SourceField[] {
  const layers = info.layers.filter((layer) => layer.id !== undefined && hasPixels(layer.kind))
  const ids = layers.map((layer) => String(layer.id))
  const names = Object.fromEntries(layers.map((layer) => [String(layer.id), shownName(layer, phrase)]))
  const choice = (key: string, options: string[], labels: Record<string, string>, last: boolean): SourceField => ({ field: { key, kind: 'choice', options, initial: options[0] }, labels, last })
  if (command === MATCH_COLOR) return [choice('sourceLayer', ['none', 'merged', ...ids], { ...names, none: phrase('None'), merged: t('dialog.merged') }, false)]
  return (PARTS[command] ?? []).flatMap(({ name, gray, mask }) => {
    const last = mask === true
    const from = layers.find((layer) => String(layer.id) === values[`${name}Layer`])
    const colors = info.channels?.colors ?? []
    const channels: [string, string][] = [
      ...(mask ? [['none', phrase('None')] as [string, string]] : []),
      ['composite', gray ? phrase('Gray') : phrase(info.channels?.composite ?? 'RGB')],
      ...(colors.length > 1 ? colors.map(({ name: color }): [string, string] => [color.toLowerCase(), phrase(color)]) : []),
      ...(from ? [['transparency', phrase('Transparency')] as [string, string]] : []),
      ...(from?.hasMask ? [['mask', phrase('Layer Mask')] as [string, string]] : []),
      ...(info.hasSelection ? [['selection', phrase('Selection')] as [string, string]] : []),
      ...(info.channels?.alpha ?? []).map((alpha): [string, string] => [`alpha:${alpha.index}`, alpha.name]),
    ]
    const channel = choice(`${name}Channel`, channels.map(([key]) => key), Object.fromEntries(channels), last)
    const layer = choice(`${name}Layer`, ['merged', ...ids], { ...names, merged: t('dialog.merged') }, last)
    const invert: SourceField = { field: { key: `${name}Invert`, kind: 'check', initial: false }, labels: {}, last }
    return mask ? [channel, layer, invert] : [layer, channel, invert]
  })
}

/** Whether `key` matters for the values chosen: a mask's layer without a mask does not, nor Scale and Offset outside Add and Subtract. */
export function asksNow(command: string, key: string, values: ParamValues): boolean {
  if (!PARTS[command]) return true
  if (key === 'maskLayer' || key === 'maskInvert') return values.maskChannel !== undefined && values.maskChannel !== 'none'
  if (key === 'scale' || key === 'offset') return values.blending === 'add' || values.blending === 'subtract'
  return true
}

const channelOf = (value: unknown) => {
  const alpha = /^alpha:(\d+)$/.exec(String(value))
  return alpha ? Number(alpha[1]) : value
}

/** `params` with the sources' fields put together as the engine takes them. */
export function withSources(command: string, params: Record<string, unknown>): Record<string, unknown> {
  if (command === MATCH_COLOR) {
    const { sourceLayer, ...rest } = params
    // The document itself (the engine holds the open one alone) is the source, whole or one layer of it.
    if (sourceLayer === undefined || sourceLayer === 'none') return rest
    return { ...rest, source: 0, ...(sourceLayer === 'merged' ? {} : { sourceLayer: Number(sourceLayer) }) }
  }
  const parts = PARTS[command]
  if (!parts) return params
  const own = new Set(parts.flatMap(({ name }) => [`${name}Layer`, `${name}Channel`, `${name}Invert`]))
  const out = Object.fromEntries(Object.entries(params).filter(([key]) => !own.has(key)))
  for (const { name } of parts) {
    const layer = params[`${name}Layer`]
    const channel = params[`${name}Channel`]
    if (channel === undefined || channel === 'none') continue
    out[name] = { channel: channelOf(channel), ...(layer === undefined || layer === 'merged' ? {} : { layer: Number(layer) }), ...(params[`${name}Invert`] === true ? { invert: true } : {}) }
  }
  return out
}

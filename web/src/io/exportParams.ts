// Imports carry `.ts` so `node --test` loads this module as it is.
import type { ExportField, ExportValue } from '@kition/tessera/ui'

/**
 * What Photo's export dialog sends and shows (`exportOptions.tsx`): pure, so `node --test` checks it.
 */

/** The parameters `file.export` takes from the dialog's fields (`format` and `ids` come from its rows). */
const FIELD_PARAMETERS = ['scale', 'quality', 'lossless', 'background'] as const

/**
 * `file.export`'s pixel size (`width`, `height`), which the dialog leaves to agents: its size is the
 * scale row (1×, 2×, 3× or a custom factor; CM-F14), and a number field once typed cannot be
 * emptied again to give the scale back.
 */
const AGENTS_ONLY = new Set(['width', 'height'])

const given = (value: unknown) => value !== undefined && value !== null && value !== ''

/**
 * The parameters of `file.export` for the dialog's `value` and `scope`, as the dialog sends them:
 * a field's value where the person gave one (the defaults it shows are the engine's own), only
 * for the formats it applies to.
 */
export function previewParams(value: ExportValue, scope: string | undefined, layer: number | null): Record<string, unknown> {
  const params: Record<string, unknown> = { format: value.format }
  if (scope === 'layer' && layer != null) params.ids = [String(layer)]
  const lossless = value.format === 'webp' && value.lossless === true
  for (const name of FIELD_PARAMETERS) {
    const field = value[name]
    if (!given(field)) continue
    if (name === 'quality' && !(value.format === 'jpg' || (value.format === 'webp' && !lossless))) continue
    if (name === 'lossless' && value.format !== 'webp') continue
    if (name === 'background' && value.format === 'jpg' && field === 'transparent') continue
    params[name] = field
  }
  return params
}

/**
 * The fields the dialog shows: the scale row for the size (not `width` and `height`), `quality`
 * for JPEG and lossy WebP, and the background as the engine starts it: transparent for PNG, TIFF
 * and WebP, white for JPEG, which takes a colour only.
 */
export function shownFields(value: ExportValue, made: readonly ExportField[]): ExportField[] {
  return made
    .filter((field) => !AGENTS_ONLY.has(field.name))
    .filter((field) => !(field.name === 'quality' && value.format === 'webp' && value.lossless === true))
    .map((field) => (field.name === 'background' && field.kind === 'color' ? (value.format === 'jpg' ? { ...field, transparent: false, default: '#ffffff' } : { ...field, default: 'transparent' }) : field))
}

// Imports carry `.ts` so `node --test` loads this module as it is.
import type { ExportField, ExportValue } from '@kition/tessera/ui'

/**
 * What Photo's export dialog sends and shows (`exportOptions.tsx`): pure, so `node --test` checks it.
 */

/** The parameters `file.export` takes from the dialog's fields (`format` and `ids` come from its rows). */
const FIELD_PARAMETERS = ['scale', 'width', 'height', 'quality', 'lossless', 'background'] as const

const given = (value: unknown) => value !== undefined && value !== null && value !== ''

/**
 * The parameters of `file.export` for the dialog's `value` and `scope`, as the dialog sends them:
 * a field's value where the person gave one (the defaults it shows are the engine's own), only
 * for the formats it applies to, and `scale` left out once a width or height is given.
 */
export function previewParams(value: ExportValue, scope: string | undefined, layer: number | null): Record<string, unknown> {
  const params: Record<string, unknown> = { format: value.format }
  if (scope === 'layer' && layer != null) params.ids = [String(layer)]
  const sized = given(value.width) || given(value.height)
  const lossless = value.format === 'webp' && value.lossless === true
  for (const name of FIELD_PARAMETERS) {
    const field = value[name]
    if (!given(field)) continue
    if (name === 'scale' && sized) continue
    if (name === 'quality' && !(value.format === 'jpg' || (value.format === 'webp' && !lossless))) continue
    if (name === 'lossless' && value.format !== 'webp') continue
    if (name === 'background' && value.format === 'jpg' && field === 'transparent') continue
    params[name] = field
  }
  return params
}

/**
 * The fields the dialog shows: a width or height given hides `scale` (the engine takes one or the
 * other), `quality` is lossy WebP's and JPEG's, and the background starts as the engine's own:
 * transparent for PNG, TIFF and WebP, white for JPEG, which takes a colour only.
 */
export function shownFields(value: ExportValue, made: readonly ExportField[]): ExportField[] {
  const sized = given(value.width) || given(value.height)
  return made
    .filter((field) => !(field.name === 'scale' && sized))
    .filter((field) => !(field.name === 'quality' && value.format === 'webp' && value.lossless === true))
    .map((field) => (field.name === 'background' && field.kind === 'color' ? (value.format === 'jpg' ? { ...field, transparent: false, default: '#ffffff' } : { ...field, default: 'transparent' }) : field))
}

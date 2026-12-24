// Imports carry `.ts` so `node --test` loads this module as it is.
import type { ExportField, ExportValue } from '@kition/tessera/ui'
import { toEngine } from '../engineColor.ts'

/**
 * What Photo's export dialog sends and shows (`exportOptions.tsx`): pure, so `node --test` checks it.
 */

/** The parameters `file.export` takes from the dialog's fields (`format` and `ids` come from its rows). */
const FIELD_PARAMETERS = ['scale', 'quality', 'lossless', 'background'] as const

export type Sizing = 'scale' | 'size' | 'width' | 'height'
export type PixelSize = { width: number; height: number }

const given = (value: unknown) => value !== undefined && value !== null && value !== ''

/**
 * The parameters of `file.export` for the dialog's `value` and `scope`, as the dialog sends them:
 * a field's value where the person gave one (the defaults it shows are the engine's own), only
 * for the formats it applies to.
 */
export function previewParams(value: ExportValue, scope: string | undefined, layer: number | null, sizing: Sizing = 'scale', native?: PixelSize): Record<string, unknown> {
  const params: Record<string, unknown> = { format: value.format }
  if (scope === 'layer' && layer != null) params.ids = [String(layer)]
  for (const side of ['width', 'height'] as const) {
    const pixels = value[side] ?? native?.[side]
    if (sizing === 'size' && given(pixels)) params[side] = pixels
    if (sizing === side && given(value[side])) params[side] = value[side]
  }
  const lossless = value.format === 'webp' && value.lossless === true
  for (const name of FIELD_PARAMETERS) {
    const field = value[name]
    if (!given(field)) continue
    if (name === 'scale' && sizing !== 'scale') continue
    if (name === 'quality' && !(value.format === 'jpg' || (value.format === 'webp' && !lossless))) continue
    if (name === 'lossless' && value.format !== 'webp') continue
    if (name === 'background' && (value.format === 'jpg' || value.format === 'mp4') && field === 'transparent') continue
    // The dialog's colour field holds `#rrggbb`; the engine takes the colour object.
    params[name] = name === 'background' && typeof field === 'string' && field.startsWith('#') ? toEngine(field) : field
  }
  return params
}

// The engine takes scale or pixel dimensions. Its single-side form derives the missing side.
export function shownFields(value: ExportValue, made: readonly ExportField[], sizing: Sizing = 'scale', native?: PixelSize): ExportField[] {
  const fields: ExportField[] = []
  for (const field of made) {
    if (field.kind === 'size') {
      if (sizing === 'size') fields.push({ ...field, default: native })
      if (sizing === 'width' || sizing === 'height') {
        fields.push({ kind: 'number', name: sizing, label: field.label, min: field.min, max: field.max, unit: 'px', step: 1, clearable: true })
      }
      continue
    }
    if (field.name === 'scale' || field.name === 'width' || field.name === 'height') {
      if (field.name === sizing) fields.push(field)
      continue
    }
    if (field.name === 'quality' && value.format === 'webp' && value.lossless === true) continue
    if (field.kind === 'color' && field.name === 'background') {
      fields.push(value.format === 'jpg' || value.format === 'mp4' ? { ...field, transparent: false, default: '#ffffff' } : { ...field, default: 'transparent' })
    } else if ((FIELD_PARAMETERS as readonly string[]).includes(field.name)) {
      // Only what `previewParams` sends: the command's other parameters (`coalesce`) are the editor's own.
      fields.push(field)
    }
  }
  return fields
}

import { useEffect, useMemo, useRef, useState } from 'react'
import { Select, useKitStore, type ExportOptions } from '@kition/base/editor'
import { DOCUMENT_PRESETS } from '../dialogs/sizes'
import type { PhotoInfo } from '../photo'
import { fromBase64 } from './files'
import { explainError } from './errors'
import { previewParams, shownFields, type Sizing } from './exportParams'

/** How long the preview waits for the values to settle before it asks the engine. */
const PREVIEW_MS = 250

/** The engine of the open document, as the editor's session holds it. */
type ExportEngine = { execute: (command: string, params?: Record<string, unknown>) => Promise<string> } | null | undefined

/** A preview made for one set of parameters. */
type Made = { key: string; url: string; width: number; height: number; bytes: number } | { key: string; error: string }

/** Photo's export dialog options for the frame (`exportOptions`), with the selected layer's id. */
export function usePhotoExportOptions({ engine, info, t }: { engine: ExportEngine; info: PhotoInfo | null; t: (key: string, values?: Record<string, string | number>) => string }): ExportOptions {
  const layer = info?.activeLayer ?? null
  const [sizing, setSizing] = useKitStore<Sizing>('kit.photo', 'exportSizing', {
    initial: 'scale',
    validate: (raw) => raw === 'scale' || raw === 'size' || raw === 'width' || raw === 'height' ? raw : undefined,
  })
  const [made, setMade] = useState<Made | null>(null)
  const wanted = useRef<string | null>(null)
  const timer = useRef<number | null>(null)
  const now = useRef({ engine, t })
  now.current = { engine, t }
  // The last preview's picture goes when another replaces it, and when the editor closes.
  useEffect(() => () => (made && 'url' in made ? URL.revokeObjectURL(made.url) : undefined), [made])
  useEffect(() => () => (timer.current !== null ? window.clearTimeout(timer.current) : undefined), [])

  return useMemo<ExportOptions>(() => {
    /** Asks the engine for the file `params` make, once the values have settled. */
    const request = (key: string, params: Record<string, unknown>) => {
      if (wanted.current === key) return
      wanted.current = key
      if (timer.current !== null) window.clearTimeout(timer.current)
      timer.current = window.setTimeout(() => {
        timer.current = null
        const doc = now.current.engine
        if (!doc) return
        void doc
          .execute('file.export', params)
          .then((text) => {
            const answer = JSON.parse(text) as { data: string; mime: string; width: number; height: number }
            const bytes = fromBase64(answer.data)
            if (wanted.current !== key) return
            setMade({ key, url: URL.createObjectURL(new Blob([bytes.slice().buffer], { type: answer.mime })), width: answer.width, height: answer.height, bytes: bytes.length })
          })
          .catch((reason: unknown) => {
            if (wanted.current === key) setMade({ key, error: now.current.t(explainError(reason).key) })
          })
      }, PREVIEW_MS)
    }
    const nativeSize = (scope: string | undefined) => {
      if (scope === 'layer') {
        const bounds = info?.activeBounds
        return bounds ? { width: bounds.x1 - bounds.x0, height: bounds.y1 - bounds.y0 } : undefined
      }
      return info ? { width: info.width, height: info.height } : undefined
    }
    return {
      scopes: [
        { id: 'image', label: t('export.scope.image') },
        { id: 'layer', label: t('export.scope.layer'), disabled: layer == null, params: () => (layer == null ? {} : { ids: [String(layer)] }) },
      ],
      defaultScope: 'image',
      sizePresets: Object.entries(DOCUMENT_PRESETS)
        .filter(([, preset]) => preset.unit === 'pixels')
        .map(([id, { width, height }]) => ({ id, label: t(`dialog.preset.${id}`), width, height })),
      formatLabels: { png: 'PNG', jpg: 'JPEG', webp: 'WebP', tiff: 'TIFF', mp4: 'MP4' },
      fields: (value, scope, fields) => shownFields(value, fields, sizing, nativeSize(scope)),
      extraActions: () => (
        <Select aria-label={t('export.sizing')} value={sizing} onChange={(event) => setSizing(event.target.value as Sizing)} data-testid="photo-export-sizing">
          {(['scale', 'size', 'width', 'height'] as const).map((mode) => <option key={mode} value={mode}>{t(`export.sizing.${mode}`)}</option>)}
        </Select>
      ),
      preview: (value, scope) => {
        // A still preview should never encode the full timeline on each field change.
        if (value.format === 'mp4' && scope === 'layer') return { content: null, error: t('export.movieScope') }
        const params = previewParams(value, scope, layer, sizing, nativeSize(scope))
        const movie = value.format === 'mp4'
        if (movie) {
          params.format = 'png'
          params.background ??= { rgb: '#FFFFFF' }
        }
        const key = JSON.stringify(params)
        if (made?.key === key) {
          if ('error' in made) return { content: null, error: made.error }
          return {
            content: <img className="photo-export-picture" src={made.url} alt={t('export.preview')} data-testid="photo-export-preview" data-width={made.width} data-height={made.height} data-bytes={made.bytes} />,
            width: made.width,
            height: made.height,
            bytes: movie ? undefined : made.bytes,
          }
        }
        request(key, params)
        const shown = made && 'url' in made ? <img className="photo-export-picture" src={made.url} alt={t('export.preview')} /> : null
        return { content: shown, pending: true }
      },
    }
  }, [info, layer, made, setSizing, sizing, t])
}

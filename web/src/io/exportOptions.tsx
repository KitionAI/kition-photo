import { useEffect, useMemo, useRef, useState } from 'react'
import type { ExportOptions } from '@kition/sdk/editor'
import { fromBase64 } from './files'
import { explainError } from './errors'
import { previewParams, shownFields } from './exportParams'

/** How long the preview waits for the values to settle before it asks the engine. */
const PREVIEW_MS = 250

/**
 * File › Export… (KitCommon CM-F): the editor frame's export dialog over `file.export`, given
 * Photo's scopes (the image, or the selected layer alone: `ids`), its fields (`scale`, or a width
 * and height that keep the proportions when one is given; `background` without "transparent" for
 * JPEG), and a preview: the exported file itself, with its pixel size and its bytes, made by the
 * engine a moment after the values settle.
 */

/** The engine of the open document, as the editor's session holds it. */
type ExportEngine = { execute: (command: string, params?: Record<string, unknown>) => Promise<string> } | null | undefined

/** A preview made for one set of parameters. */
type Made = { key: string; url: string; width: number; height: number; bytes: number } | { key: string; error: string }

/** Photo's export dialog options for the frame (`exportOptions`), with the selected layer's id. */
export function usePhotoExportOptions({ engine, layer, t }: { engine: ExportEngine; layer: number | null; t: (key: string, values?: Record<string, string | number>) => string }): ExportOptions {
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
    return {
      scopes: [
        { id: 'image', label: t('export.scope.image') },
        { id: 'layer', label: t('export.scope.layer'), disabled: layer == null, params: () => (layer == null ? {} : { ids: [String(layer)] }) },
      ],
      defaultScope: 'image',
      formatLabels: { png: 'PNG', jpg: 'JPEG', webp: 'WebP', tiff: 'TIFF' },
      fields: (value, _scope, fields) => shownFields(value, fields),
      preview: (value, scope) => {
        const params = previewParams(value, scope, layer)
        const key = JSON.stringify(params)
        if (made?.key === key) {
          if ('error' in made) return { content: null, error: made.error }
          return {
            content: <img className="photo-export-picture" src={made.url} alt={t('export.preview')} data-testid="photo-export-preview" data-width={made.width} data-height={made.height} data-bytes={made.bytes} />,
            width: made.width,
            height: made.height,
            bytes: made.bytes,
          }
        }
        request(key, params)
        const shown = made && 'url' in made ? <img className="photo-export-picture" src={made.url} alt={t('export.preview')} /> : null
        return { content: shown, pending: true }
      },
    }
  }, [layer, made, t])
}

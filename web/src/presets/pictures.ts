import { useEffect, useRef, useState } from 'react'
import type { KitEngine } from '@kition/base/editor'
import { decodeThumbnail } from '../panels/thumbnails'

/** A pattern's picture as a data URL, or null when the engine has none for it. */
async function picture(doc: KitEngine, id: string, side: number): Promise<string | null> {
  const decoded = decodeThumbnail(await doc.invoke<Uint8Array>('patternThumbnail', id, side))
  if (!decoded) return null
  const canvas = document.createElement('canvas')
  canvas.width = decoded.width
  canvas.height = decoded.height
  canvas.getContext('2d')?.putImageData(new ImageData(decoded.rgba, decoded.width, decoded.height), 0, 0)
  return canvas.toDataURL('image/png')
}

/**
 * The patterns' pictures (`patternThumbnail`: a small tile repeats, a large one is reduced), `side`
 * device pixels, each asked for once: a pattern's pixels never change under its id.
 */
export function usePatternPictures(doc: KitEngine | null, ids: readonly string[], side: number): ReadonlyMap<string, string> {
  const pictures = useRef(new Map<string, string>())
  const [, setDrawn] = useState(0)
  const source = `${side}`
  const wanted = ids.join('|')
  useEffect(() => {
    pictures.current = new Map()
    setDrawn((count) => count + 1)
  }, [doc, source])
  useEffect(() => {
    if (!doc) return
    let current = true
    void (async () => {
      for (const id of wanted ? wanted.split('|') : []) {
        if (pictures.current.has(id)) continue
        const url = await picture(doc, id, side).catch(() => null)
        if (!current) return
        if (url) {
          pictures.current.set(id, url)
          setDrawn((count) => count + 1)
        }
      }
    })()
    return () => {
      current = false
    }
  }, [doc, side, wanted])
  return pictures.current
}

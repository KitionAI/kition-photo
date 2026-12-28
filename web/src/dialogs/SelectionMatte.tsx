import { useEffect, useRef, useState } from 'react'
import { deviceScale, useKitEditor, type KitCanvasView } from '@kition/base/editor'
import { decodeThumbnail } from '../panels/thumbnails'
import { useLive, type Live } from '../panels/live'
import { mattePixel, type Matte } from './colorRange'

/** The matte's longest side, in the selection's own reduced pixels: enough to judge an edge by. */
const MATTE_SIDE = 1024

/** The selection's picture drawn over the canvas (`selectionThumbnail`) while Color Range shows a matte (`shown`): white where it is selected, or the rest covered. */
export function SelectionMatte({ shown, view, size }: { shown: Live<Matte>; view: Live<KitCanvasView | null>; size: { width: number; height: number } | null }) {
  const matte = useLive(shown)
  if (matte === 'none' || !size) return null
  return <Drawn matte={matte} view={view} size={size} />
}

function Drawn({ matte, view, size }: { matte: Matte; view: Live<KitCanvasView | null>; size: { width: number; height: number } }) {
  const { session } = useKitEditor()
  const { doc, change } = session
  const at = useLive(view)
  const canvas = useRef<HTMLCanvasElement>(null)
  const mask = useSelectionMask(doc, change.revision, Math.min(MATTE_SIDE, Math.max(size.width, size.height)))
  useEffect(() => {
    const context = canvas.current?.getContext('2d')
    if (!context || !mask) return
    const pixels = new Uint8ClampedArray(mask.rgba.length)
    for (let i = 0; i < pixels.length; i += 4) pixels.set(mattePixel(matte, mask.rgba[i]), i)
    context.canvas.width = mask.width
    context.canvas.height = mask.height
    context.putImageData(new ImageData(pixels, mask.width, mask.height), 0, 0)
  }, [mask, matte])
  if (!at) return null
  return <canvas ref={canvas} className="photo-selection-matte" data-testid="photo-selection-matte" data-matte={matte} style={{ left: -at.x * at.zoom, top: -at.y * at.zoom, width: size.width * at.zoom, height: size.height * at.zoom }} aria-hidden="true" />
}

type Mask = NonNullable<ReturnType<typeof decodeThumbnail>>

/** The selection as a gray picture, its longer side `side` pixels, read again after every change; the last one until then. */
export function useSelectionMask(doc: ReturnType<typeof useKitEditor>['session']['doc'], revision: number, side: number): Mask | null {
  const [mask, setMask] = useState<Mask | null>(null)
  useEffect(() => {
    if (!doc) return
    let current = true
    void doc.invoke<Uint8Array>('selectionThumbnail', side).then(
      (bytes) => current && setMask(decodeThumbnail(bytes)),
      () => undefined,
    )
    return () => {
      current = false
    }
  }, [doc, revision, side])
  return mask
}

/** Device pixels for a picture shown `side` CSS pixels large. */
export const pictureSide = (side: number) => Math.round(side * deviceScale())

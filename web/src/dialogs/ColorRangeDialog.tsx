import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from 'react'
import { createPortal } from 'react-dom'
import { Button, IconButton, Segmented, TesseraIcons, useKitEditor, type KitCommand } from '@kition/base/editor'
import { decodeThumbnail } from '../panels/thumbnails'
import type { Live } from '../panels/live'
import type { PhotoInfo } from '../photo'
import { DialogFrame, DIALOG_TEST_ID } from './DialogFrame'
import { CheckRow, ChoiceRow, SliderRow } from './controls'
import { dialogTitle } from './labels'
import { COLOR_RANGES, MATTES, colorRangeInitial, colorRangeParams, dropperOf, isTonal, withSample, type ColorRange, type Dropper, type Matte } from './colorRange'
import { pictureSide, useSelectionMask } from './SelectionMatte'

const Pipette = TesseraIcons.PipetteIcon

/** The dialog's picture: its longer side, in CSS pixels. */
const PICTURE = 200

const DROPPERS: readonly [Dropper, string][] = [
  ['sample', 'Eyedropper'],
  ['add', 'Add to Sample'],
  ['subtract', 'Subtract from Sample'],
]

/** The document point under a page point; null off the canvas. */
export type PointAt = (clientX: number, clientY: number) => { x: number; y: number; inside: boolean } | null

/**
 * Select › Color Range: the colours like the ones picked with the eyedroppers, on the canvas or on
 * the dialog's own picture (Shift adds, Alt subtracts); a hue family; the highlights, midtones or
 * shadows; or what the proof setup cannot print. The canvas shows the selection as it is set, also
 * through a matte, and OK leaves one history step.
 */
export function ColorRangeDialog({ command, info, pointAt, shown, onClose }: { command: KitCommand; info: PhotoInfo; pointAt: PointAt; shown: Live<Matte>; onClose: () => void }) {
  const words = useKitEditor()
  const { phrase, t, session } = words
  const [state, setState] = useState<ColorRange>(colorRangeInitial)
  const [chosen, setChosen] = useState<Dropper>('sample')
  const [matte, setMatte] = useState<Matte>('none')
  const [picture, setPicture] = useState<'selection' | 'image'>('selection')
  const [previewing, setPreviewing] = useState(true)
  const sampling = state.select === 'sampledColors'
  const tonal = isTonal(state.select)
  const set = (patch: Partial<ColorRange>) => setState((current) => ({ ...current, ...patch }))
  const label = (english: string) => phrase(english).replace(/[:：]\s*$/, '')

  // The canvas is the eyedropper's while the dialog takes samples: a press picks there before the
  // tool sees it, and a drag of the plain eyedropper keeps picking. The dialog's backdrop is over
  // the canvas, so the cursor and its sign are drawn here.
  const [over, setOver] = useState<{ x: number; y: number; dropper: Dropper } | null>(null)
  const now = useRef({ chosen, sampling, pointAt })
  now.current = { chosen, sampling, pointAt }
  useEffect(() => {
    let pressed = false
    const keep = (event: Event) => {
      event.preventDefault()
      event.stopPropagation()
      event.stopImmediatePropagation()
    }
    const inDialog = (event: Event) => event.target instanceof Element && event.target.closest(`[data-testid="${DIALOG_TEST_ID}"]`) != null
    const pick = (event: PointerEvent) => {
      const at = now.current.pointAt(event.clientX, event.clientY)
      if (at?.inside) setState((current) => withSample(current, [at.x, at.y], dropperOf(now.current.chosen, event)))
      return at != null
    }
    const down = (event: PointerEvent) => {
      if (event.button !== 0 || !now.current.sampling || inDialog(event) || !pick(event)) return
      pressed = true
      keep(event)
    }
    const move = (event: PointerEvent) => {
      const picks = now.current.sampling && (pressed || !inDialog(event)) && now.current.pointAt(event.clientX, event.clientY)?.inside
      setOver(picks ? { x: event.clientX, y: event.clientY, dropper: dropperOf(now.current.chosen, event) } : null)
      if (!pressed || !(event.buttons & 1)) return
      if (dropperOf(now.current.chosen, event) === 'sample') pick(event)
      keep(event)
    }
    const up = (event: PointerEvent) => {
      if (!pressed) return
      pressed = false
      keep(event)
    }
    const key = (event: KeyboardEvent) => {
      if (event.key === 'Shift' || event.key === 'Alt') setOver((current) => current && { ...current, dropper: dropperOf(now.current.chosen, event) })
    }
    window.addEventListener('pointerdown', down, true)
    window.addEventListener('pointermove', move, true)
    window.addEventListener('pointerup', up, true)
    window.addEventListener('keydown', key, true)
    window.addEventListener('keyup', key, true)
    return () => {
      window.removeEventListener('pointerdown', down, true)
      window.removeEventListener('pointermove', move, true)
      window.removeEventListener('pointerup', up, true)
      window.removeEventListener('keydown', key, true)
      window.removeEventListener('keyup', key, true)
    }
  }, [])
  const picking = over != null
  useEffect(() => {
    document.documentElement.toggleAttribute('data-photo-picks', picking)
    return () => document.documentElement.removeAttribute('data-photo-picks')
  }, [picking])
  useEffect(() => shown.set(previewing ? matte : 'none'), [matte, previewing, shown])
  useEffect(() => () => shown.set('none'), [shown])

  const added = state.samples.filter((sample) => !sample.subtract).length
  const taken = state.samples.length - added
  const samples = !state.samples.length ? phrase('Sample: foreground colour') : taken ? t('dialog.samplesTaken', { count: added, taken }) : t('dialog.samples', { count: added })
  // Without the canvas preview there is no selection to picture: the image, to pick from.
  const view = previewing ? picture : 'image'

  return (
    <DialogFrame command={command.id} title={dialogTitle(words, command.title)} params={colorRangeParams(state)} previewing onPreviewing={setPreviewing} onReset={() => setState(colorRangeInitial())} onClose={onClose}>
      <div className="photo-dialog-fields photo-color-range">
        <ChoiceRow label={label('Select:')} value={state.select} choices={COLOR_RANGES.map(([value, english]) => [value, phrase(english)] as const)} onChange={(select) => set({ select })} testId="photo-dialog-select" />
        <CheckRow label={phrase('Localized Color Clusters')} checked={state.localized} disabled={!sampling} onChange={(localized) => set({ localized })} testId="photo-dialog-localized" />
        {sampling ? <SliderRow label={label('Fuzziness:')} value={state.fuzziness} min={0} max={200} fallback={40} onChange={(fuzziness) => set({ fuzziness })} testId="photo-dialog-fuzziness" /> : null}
        {sampling && state.localized ? <SliderRow label={`${label('Range:')} (%)`} value={state.range} min={0} max={100} fallback={100} onChange={(range) => set({ range })} testId="photo-dialog-range" /> : null}
        {tonal ? <SliderRow label={`${label('Fuzziness:')} (%)`} value={state.toneFuzziness} min={0} max={100} fallback={20} onChange={(toneFuzziness) => set({ toneFuzziness })} testId="photo-dialog-fuzziness" /> : null}
        {state.select === 'shadows' ? <SliderRow label={label('Shadows up to:')} value={state.shadowsLevel} min={0} max={255} fallback={65} onChange={(shadowsLevel) => set({ shadowsLevel })} testId="photo-dialog-shadows" /> : null}
        {state.select === 'highlights' ? <SliderRow label={label('Highlights from:')} value={state.highlightsLevel} min={0} max={255} fallback={190} onChange={(highlightsLevel) => set({ highlightsLevel })} testId="photo-dialog-highlights" /> : null}
        {state.select === 'midtones' ? (
          <>
            <SliderRow label={label('Midtones from:')} value={state.midtones[0]} min={0} max={255} fallback={105} onChange={(low) => set({ midtones: [low, state.midtones[1]] })} testId="photo-dialog-midtones-low" />
            <SliderRow label={label('Midtones to:')} value={state.midtones[1]} min={0} max={255} fallback={150} onChange={(high) => set({ midtones: [state.midtones[0], high] })} testId="photo-dialog-midtones-high" />
          </>
        ) : null}
        <div className="photo-color-range-body">
          <Picture info={info} view={view} picks={sampling} onPick={(at, keys) => setState((current) => withSample(current, at, dropperOf(chosen, keys)))} drags={chosen === 'sample'} label={phrase('Color Range preview')} doc={session.doc} revision={session.change.revision} />
          <div className="photo-color-range-side">
            <div className="photo-color-range-droppers" role="group" aria-label={phrase('Eyedropper')}>
              {DROPPERS.map(([dropper, english]) => (
                <span key={dropper} className="photo-color-range-dropper" data-sign={dropper === 'add' ? '+' : dropper === 'subtract' ? '−' : undefined}>
                  <IconButton icon={Pipette} label={phrase(english)} aria-pressed={chosen === dropper} disabled={!sampling} onClick={() => setChosen(dropper)} data-testid={`photo-dialog-dropper-${dropper}`} />
                </span>
              ))}
            </div>
            <p className="photo-color-range-samples" data-testid="photo-dialog-samples">
              {sampling ? samples : null}
            </p>
            <Button disabled={!sampling || !state.samples.length} onClick={() => set({ samples: [] })} data-testid="photo-dialog-clear">
              {phrase('Clear Samples')}
            </Button>
            <CheckRow label={phrase('Invert')} checked={state.invert} onChange={(invert) => set({ invert })} testId="photo-dialog-invert" />
          </div>
        </div>
        <Segmented
          label={phrase('Color Range preview')}
          value={view}
          segments={[
            { value: 'selection', label: phrase('Selection'), disabled: !previewing },
            { value: 'image', label: phrase('Image') },
          ]}
          onChange={setPicture}
          testId="photo-dialog-view"
        />
        <ChoiceRow label={label('Selection Preview:')} value={matte} disabled={!previewing} choices={MATTES.map(([value, english]) => [value, phrase(english)] as const)} onChange={setMatte} testId="photo-dialog-matte" />
        <p className="photo-dialog-hint">{t('dialog.colorRangeHint')}</p>
        {over && over.dropper !== 'sample'
          ? createPortal(
              <span className="photo-color-range-sign" style={{ left: over.x, top: over.y }} data-testid="photo-color-range-sign" aria-hidden="true">
                {over.dropper === 'add' ? '+' : '−'}
              </span>,
              document.body,
            )
          : null}
      </div>
    </DialogFrame>
  )
}

type PictureProps = { info: PhotoInfo; view: 'selection' | 'image'; picks: boolean; drags: boolean; onPick: (at: [number, number], keys: { shiftKey: boolean; altKey: boolean }) => void; label: string; doc: ReturnType<typeof useKitEditor>['session']['doc']; revision: number }

/** The dialog's small picture: the selection in gray, or the image; a press on it picks the colour there. */
function Picture({ info, view, picks, drags, onPick, label, doc, revision }: PictureProps) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const side = pictureSide(PICTURE)
  const mask = useSelectionMask(doc, revision, side)
  const [image, setImage] = useState<typeof mask>(null)
  // The image is not changed by a selection: read once.
  useEffect(() => {
    if (!doc) return
    let current = true
    void doc.invoke<Uint8Array>('navigatorImage', side).then(
      (bytes) => current && setImage(decodeThumbnail(bytes)),
      () => undefined,
    )
    return () => {
      current = false
    }
  }, [doc, side])
  const shown = view === 'image' ? image : mask
  useEffect(() => {
    const context = canvas.current?.getContext('2d')
    if (!context || !shown) return
    context.canvas.width = shown.width
    context.canvas.height = shown.height
    context.putImageData(new ImageData(shown.rgba, shown.width, shown.height), 0, 0)
  }, [shown])
  const pick = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const box = event.currentTarget.getBoundingClientRect()
    const place = (fraction: number, size: number) => Math.min(size - 1, Math.max(0, Math.floor(fraction * size)))
    onPick([place((event.clientX - box.left) / box.width, info.width), place((event.clientY - box.top) / box.height, info.height)], event)
  }
  const scale = PICTURE / Math.max(info.width, info.height, 1)
  return (
    <div className="photo-color-range-picture" style={{ width: PICTURE, height: PICTURE }}>
      <canvas
        ref={canvas}
        role="img"
        aria-label={label}
        style={{ width: Math.max(1, info.width * scale), height: Math.max(1, info.height * scale) }}
        data-picks={picks || undefined}
        data-view={view}
        data-testid="photo-dialog-picture"
        onPointerDown={(event) => {
          if (!picks || event.button !== 0) return
          event.currentTarget.setPointerCapture?.(event.pointerId)
          pick(event)
        }}
        onPointerMove={(event) => {
          if (picks && drags && event.buttons & 1 && !event.shiftKey && !event.altKey) pick(event)
        }}
      />
    </div>
  )
}

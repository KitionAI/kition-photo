import { useEffect, useRef } from 'react'
import { useKitEditor } from '@kition/base/editor'
import { useColorPicker } from '../color/ColorPickerHost'
import { toEngine } from '../engineColor'

/** A colour stop of the gradient on the canvas, asked for its colour. */
export type StopAsk = { layer: number; index: number; color: string }

/** The Color Picker for the stop double-clicked on the canvas: OK colours it, one history step. */
export function StopColor({ ask, onDone }: { ask: StopAsk | null; onDone: () => void }) {
  const { run, t } = useKitEditor()
  const pick = useColorPicker()
  const now = useRef({ run, t, pick, onDone })
  now.current = { run, t, pick, onDone }
  useEffect(() => {
    if (!ask) return
    const { run, t, pick, onDone } = now.current
    void pick?.({ title: t('gradient.stopColor'), value: ask.color }).then((color) => {
      if (color) void run('gradient.fill.stop', { layer: ask.layer, action: 'color', index: ask.index, color: toEngine(color) })
      onDone()
    })
  }, [ask])
  return null
}

import { useLive, type Live } from '../panels/live'
import type { CanvasPoint } from './BrushCursor'
import type { SelectionMode } from './options'

/** Half the glyph (screen pixels), and where it sits from the crosshair. */
const HALF = 4
const BESIDE = 14

const GLYPH: Readonly<Record<Exclude<SelectionMode, 'replace'>, string>> = {
  add: `M${-HALF} 0H${HALF}M0 ${-HALF}V${HALF}`,
  subtract: `M${-HALF} 0H${HALF}`,
  intersect: `M${-HALF * 0.8} ${-HALF * 0.8}L${HALF * 0.8} ${HALF * 0.8}M${-HALF * 0.8} ${HALF * 0.8}L${HALF * 0.8} ${-HALF * 0.8}`,
}

/** The sign by a selection tool's cursor of what the next press does to the selection: + adds, − takes away, × keeps what both have. `centred`: in the brush circle of Quick Selection. */
export function SelectionBadge({ pointer, mode, centred }: { pointer: Live<CanvasPoint>; mode: SelectionMode; centred: boolean }) {
  const at = useLive(pointer)
  if (!at || mode === 'replace') return null
  const side = HALF * 2 + 6
  const beside = centred ? 0 : BESIDE
  return (
    <svg className="photo-brush-cursor" data-testid="photo-selection-badge" data-mode={mode} width={side} height={side} viewBox={`${-side / 2} ${-side / 2} ${side} ${side}`} style={{ left: at.x + beside - side / 2, top: at.y + beside - side / 2 }} aria-hidden="true">
      <path d={GLYPH[mode]} fill="none" stroke="rgba(0, 0, 0, 0.8)" strokeWidth={4} strokeLinecap="round" />
      <path d={GLYPH[mode]} fill="none" stroke="#ffffff" strokeWidth={1.6} strokeLinecap="round" />
    </svg>
  )
}

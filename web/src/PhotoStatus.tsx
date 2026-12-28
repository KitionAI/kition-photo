import { BarSeparator, Hint, KitElement, useKitEditor } from '@kition/base/editor'
import type { PhotoInfo } from './photo'
import type { PhotoToolId } from './tools/catalog'
import { TOOL_HINTS } from './tools/hints'
import { fill } from './options/fields'

/** Upstream's mode names in the status bar (`canvas::mode_label`), by the engine's mode. */
const MODE_LABELS: Readonly<Record<string, string>> = { rgb: 'RGB', grayscale: 'Gray', cmyk: 'CMYK', lab: 'Lab', indexed: 'Indexed', bitmap: 'Bitmap', duotone: 'Duotone', multichannel: 'Multichannel' }

/**
 * The status bar's own part (Kit UI `control:status`), as upstream's `status_bar`: the colour mode
 * and depth, the document's size, its layer count, and the active tool's hint. The frame adds the
 * unsaved and agent marks after it, the render timing, and the zoom control at the right end
 * (KitCommon CM-S2).
 */
export function PhotoStatus({ info, tool }: { info: PhotoInfo; tool: PhotoToolId }) {
  const { phrase } = useKitEditor()
  const hint = TOOL_HINTS[tool]
  // Upstream's plural phrase: "one|other" in English, one form in Chinese.
  const forms = phrase('{n} layer|{n} layers').split('|')
  const layers = fill(forms[forms.length > 1 && info.layers.length !== 1 ? 1 : 0], { n: String(info.layers.length) })
  return (
    <KitElement id="control:status">
      <span className="photo-status" data-testid="photo-status">
        <span>{fill(phrase('{mode} Color · {bits} bit'), { mode: phrase(MODE_LABELS[info.mode] ?? info.mode), bits: String(info.depth) })}</span>
        <BarSeparator />
        <span className="tabular-nums">{`${info.width} × ${info.height} px`}</span>
        <BarSeparator />
        <span>{layers}</span>
        {hint ? (
          <>
            <BarSeparator />
            <Hint testId="photo-status-hint">{fill(phrase(hint.text), { ...hint.keys })}</Hint>
          </>
        ) : null}
      </span>
    </KitElement>
  )
}

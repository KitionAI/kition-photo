import { deviceScale, useEngineQuery, useKitEditor } from '@kition/base/editor'
import type { PhotoInfo } from '../photo'
import { PresetBrowser } from '../presets/PresetBrowser'
import { PRESET_SIZE, patternGroups, type PatternLibrary } from '../presets/library'
import { usePatternPictures } from '../presets/pictures'
import { usePresets } from '../presets/usePresets'

/**
 * The Patterns panel: the pattern library in its groups (`pattern.presets.*`). A click makes a
 * pattern the one the fills, the Pattern Stamp and new pattern layers take and, with a pattern
 * fill layer selected, gives it to that layer (one history step); a double-click or a drop on the
 * canvas adds a pattern fill layer. The New button makes a pattern of the selection, or of the
 * whole image without one.
 */
export function PatternsPanel({ info }: { info: PhotoInfo }) {
  const { phrase, query, run, session } = useKitEditor()
  const { version, changed } = usePresets()
  const library = useEngineQuery<PatternLibrary>('pattern.presets.list', undefined, version)
  const groups = patternGroups(library)
  const scale = deviceScale()
  const pictures = usePatternPictures(session.doc, groups.flatMap((group) => group.items.map((item) => item.key)), Math.round(PRESET_SIZE.max * scale))

  const pick = async (pattern: string) => {
    // On a fill layer the command changes the layer too, when it is a pattern's: an edit then.
    if (info.layers.find((layer) => layer.id === info.activeLayer)?.kind === 'Fill') await run('pattern.presets.select', { pattern })
    else await query('pattern.presets.select', { pattern, applyToLayer: false })
    changed()
  }
  const edit = async (params: Record<string, unknown>) => {
    const answer = await query('pattern.presets.edit', params)
    changed()
    return answer
  }

  return (
    <PresetBrowser
      panel="patterns"
      control="pattern"
      label={phrase('Patterns')}
      groups={groups}
      current={library?.current ?? null}
      // The picture is a window onto the pattern laid out at its own size.
      picture={(key) => {
        const url = pictures.get(key)
        return url ? { backgroundImage: `url(${url})`, backgroundSize: `${PRESET_SIZE.max}px` } : {}
      }}
      onPick={(key) => void pick(key)}
      onApply={(key) => void run('pattern.presets.apply', { pattern: key })}
      onEdit={edit}
      onNew={async (group) => {
        const made = await query<{ pattern: string }>('pattern.presets.new', group ? { group } : {})
        changed()
        if (!made?.pattern) return null
        const now = await query<PatternLibrary>('pattern.presets.list')
        const pattern = now?.groups.flatMap((one) => one.patterns).find((one) => one.id === made.pattern)
        return pattern ? { key: pattern.id, name: pattern.name } : null
      }}
      newLabel={phrase('Create new pattern from the selection')}
    />
  )
}

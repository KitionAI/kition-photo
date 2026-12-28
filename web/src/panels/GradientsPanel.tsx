import { MenuItem, MenuSeparator, TesseraIcons, useEngineQuery, useKitEditor } from '@kition/base/editor'
import type { PhotoColorStore } from '../colors'
import { cssGradient, fromEngine, toEngine } from '../gradient/gradient'
import type { PhotoInfo } from '../photo'
import { PresetBrowser } from '../presets/PresetBrowser'
import { gradientGroups, presetLabel, type GradientLibrary } from '../presets/library'
import { usePresets } from '../presets/usePresets'

const { RotateCcwIcon } = TesseraIcons

/**
 * The Gradients panel: the gradient the tools paint with on top, and the gradient library
 * (`gradient.presets.*`) under it. A click makes a gradient the current one and, with a gradient
 * fill layer selected, gives it to that layer (one history step); a double-click or a drop on the
 * canvas adds a gradient fill layer. The New button keeps the current gradient as a preset.
 */
export function GradientsPanel({ info, colors }: { info: PhotoInfo; colors: PhotoColorStore }) {
  const { phrase, t, query, run, session } = useKitEditor()
  const { version, changed, editGradients } = usePresets()
  const library = useEngineQuery<GradientLibrary>('gradient.presets.list', undefined, version)
  const { foreground, background } = colors
  const presets = new Map((library?.groups ?? []).flatMap((group) => group.presets).map((preset) => [preset.name, preset]))
  const current = fromEngine(library?.current)
  const name = library?.current?.name

  const pick = async (key: string) => {
    const preset = presets.get(key)
    if (!preset) return
    await query('gradient.presets.select', { preset: key, applyToLayer: false })
    changed()
    const layer = info.layers.find((one) => one.id === info.activeLayer)
    if (layer?.kind !== 'Fill' || !session.doc) return
    // A solid colour or a pattern has no gradient: the command refuses it.
    const gradient = await session.doc.execute('gradient.fill.get', { layer: layer.id }).then(() => true, () => false)
    if (gradient) await run('gradient.fill.set', { layer: layer.id, midpoints: [], ...toEngine(fromEngine(preset)) })
  }

  return (
    <PresetBrowser
      panel="gradients"
      control="gradient"
      label={phrase('Gradients')}
      groups={gradientGroups(library)}
      current={name && presets.has(name) ? name : null}
      picture={(key) => ({ background: cssGradient(fromEngine(presets.get(key)), foreground, background) })}
      onPick={(key) => void pick(key)}
      onApply={(key) => void run('gradient.presets.apply', { preset: key })}
      onEdit={(params) => editGradients('gradient.presets.edit', params)}
      onNew={async (group) => {
        const made = await editGradients<{ name: string }>('gradient.presets.new', { name: phrase('Custom'), ...(group && { group }) })
        return made && { key: made.name, name: made.name }
      }}
      newLabel={phrase('Create new gradient')}
      menuEnd={
        <>
          <MenuSeparator />
          <MenuItem label={phrase('Restore Default Gradients')} icon={RotateCcwIcon} onSelect={() => void editGradients('gradient.presets.reset')} uiId="control:gradient.presets.menu" testId="photo-gradients-menu-reset" />
        </>
      }
    >
      <div className="photo-presets-current" title={t('gradient.current')} role="img" aria-label={name ? `${t('gradient.current')}: ${presetLabel(name, phrase)}` : t('gradient.current')} style={{ background: cssGradient(current, foreground, background) }} data-testid="photo-gradients-current" />
    </PresetBrowser>
  )
}

import { useMemo, useState } from 'react'
import { toast, useKitEditor, type KitCommand } from '@kition/base/editor'
import type { PhotoInfo } from '../photo'
import { DialogFrame } from './DialogFrame'
import { CheckRow, ChoiceRow, ColorRow, NumberRow, SliderRow, TextRow } from './controls'
import { dialogTitle, optionLabel, paramLabel } from './labels'
import { makeDocument } from './otherDocument'
import { fits, givenTarget, initialValues, keptValues, paramFields, paramsOf, withValue, type CurrentColors, type ParamField, type ParamValues } from './params'
import { makesDocument, previews } from './routes'
import { asksNow, sourceFields, withSources, type SourceField } from './sources'

/** The values each command's dialog was last OK'd with, for the session (each dialog remembers its own). */
const remembered = new Map<string, ParamValues>()

/**
 * Choices a command takes from the document rather than its schema: Load Selection's channel (the
 * saved selections, then the active layer's transparency and mask), and the layers and channels
 * Apply Image, Calculations and Match Color read (`sources.ts`).
 */
function documentFields(command: string, info: PhotoInfo, values: ParamValues, words: Parameters<typeof sourceFields>[3]): SourceField[] {
  if (command !== 'select.loadSelection') return sourceFields(command, info, values, words)
  const active = info.layers.find((layer) => layer.id === info.activeLayer)
  const alpha = info.channels?.alpha ?? []
  const options = [...alpha.map((channel) => channel.name), 'transparency', ...(active?.hasMask ? ['mask'] : [])]
  const labels: Record<string, string> = { transparency: words.t('dialog.layerTransparency', { name: active?.name ?? '' }), mask: words.t('dialog.layerMask', { name: active?.name ?? '' }) }
  return [{ field: { key: 'channel', kind: 'choice', options, initial: options[0] }, labels, last: false }]
}

/** What `command`'s dialog opens with: the values last OK'd; for Rename Layer the layer's name, never another layer's, and for Duplicate the document's, as a copy (`copyName`). */
function openingValues(command: string, info: PhotoInfo, copyName: string): Readonly<Record<string, unknown>> | undefined {
  if (command === 'image.duplicate') return { ...remembered.get(command), name: copyName }
  if (command === 'layer.renameLayer') return { name: info.layers.find((layer) => layer.id === info.activeLayer)?.name ?? '' }
  return remembered.get(command)
}

/**
 * The generic parameter dialog: a control per parameter a person sets,
 * labelled in the editor's language, with a live preview for filters and adjustments. It opens
 * with the values last OK'd (the engine's defaults the first time, and always for a colour that
 * defaults to the foreground or the background); Alt+Cancel resets them.
 */
export function ParamsDialog({ command, info, colors, values: given, onClose }: { command: KitCommand; info: PhotoInfo; colors: CurrentColors; values?: Record<string, unknown>; onClose: () => void }) {
  const words = useKitEditor()
  const own = useMemo(() => paramFields(command, colors), [command, colors])
  const fieldsFor = (extra: readonly SourceField[]) => [...extra.filter((item) => !item.last).map((item) => item.field), ...own, ...extra.filter((item) => item.last).map((item) => item.field)]
  const { host, session, t } = words
  const copyName = t('dialog.copyOf', { name: host.init.document.name.replace(/\.[^.]+$/, '') })
  const [values, setValues] = useState<ParamValues>(() => {
    const opening = { ...openingValues(command.id, info, copyName), ...given } as ParamValues
    return initialValues(fieldsFor(documentFields(command.id, info, opening, words)), opening)
  })
  const extra = documentFields(command.id, info, values, words)
  const fields = fieldsFor(extra)
  const labels: Readonly<Record<string, Readonly<Record<string, string>>>> = Object.fromEntries(extra.map((item) => [item.field.key, item.labels]))
  const set = (key: string, value: ParamValues[string]) =>
    setValues((current) => {
      const next = withValue(fields, current, key, value)
      // A layer chosen as a source has its own channels: one it has not starts again.
      for (const { field } of documentFields(command.id, info, next, words)) if (!fits(field, next[field.key])) next[field.key] = field.initial
      return next
    })
  const params = withSources(command.id, { ...paramsOf(fields.filter((field) => asksNow(command.id, field.key, values)), values), ...givenTarget(command.id, given) })
  /** OK of a command that makes a document of its own: the open one stays as it is. */
  const make = async () => {
    if (!session.doc) return
    const made = await makeDocument(session.doc, host, command.id, params, typeof params.name === 'string' && params.name ? params.name : copyName)
    if ('path' in made) toast('success', t('dialog.created', { path: made.path }))
  }
  const label = (key: string) => paramLabel(words, key, command.id)
  const testId = (key: string) => `photo-dialog-param-${key}`
  return (
    <DialogFrame
      command={command.id}
      title={dialogTitle(words, command.title)}
      params={params}
      previewing={previews(command.id)}
      okDisabled={command.id === 'layer.renameLayer' && !params.name}
      onReset={() => setValues(initialValues(fieldsFor(documentFields(command.id, info, {}, words))))}
      onRun={makesDocument(command.id, params) ? make : undefined}
      onClose={(committed) => {
        // A slice's options are its own: the next slice does not start with them.
        if (committed && command.id !== 'slice.set') remembered.set(command.id, keptValues(fields, values))
        onClose()
      }}
    >
      <div className="photo-dialog-fields">
        {fields.filter((field) => asksNow(command.id, field.key, values)).map((field) => {
          const value = values[field.key]
          switch (field.kind) {
            case 'slider':
              return <SliderRow key={field.key} label={label(field.key)} value={typeof value === 'number' ? value : field.initial} min={field.min} max={field.max} softMax={field.softMax} decimals={field.decimals} fallback={field.initial} onChange={(next) => set(field.key, next)} testId={testId(field.key)} />
            case 'number':
              return <NumberRow key={field.key} label={label(field.key)} value={typeof value === 'number' ? value : null} min={field.min} max={field.max} decimals={field.decimals} onChange={(next) => set(field.key, next)} testId={testId(field.key)} />
            case 'choice':
              return (
                <ChoiceRow
                  key={field.key}
                  label={label(field.key)}
                  value={typeof value === 'string' ? value : field.initial}
                  choices={field.options.map((option) => [option, labels[field.key]?.[option] ?? optionLabel(words, option, command.id, field.key)] as const)}
                  onChange={(next) => set(field.key, next)}
                  testId={testId(field.key)}
                />
              )
            case 'check':
              return <CheckRow key={field.key} label={label(field.key)} checked={value === true} onChange={(next) => set(field.key, next)} testId={testId(field.key)} />
            case 'color':
              return <ColorRow key={field.key} label={label(field.key)} value={typeof value === 'string' ? value : field.initial} onChange={(next) => set(field.key, next)} testId={testId(field.key)} />
            case 'text':
              return <TextRow key={field.key} label={label(field.key)} value={typeof value === 'string' ? value : ''} placeholder={field.key === 'name' ? words.t('dialog.layerNameHint') : undefined} onChange={(next) => set(field.key, next)} testId={testId(field.key)} />
          }
        })}
      </div>
    </DialogFrame>
  )
}

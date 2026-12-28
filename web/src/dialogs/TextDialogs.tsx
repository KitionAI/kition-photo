import { useEffect, useRef, useState } from 'react'
import { Button, PreviewDialog, useKitEditor, type KitCommand } from '@kition/base/editor'
import type { PhotoInfo } from '../photo'
import { CheckRow, FieldRow, TextRow } from './controls'
import { DIALOG_BUTTONS, DIALOG_TEST_ID, useDialogPlace } from './DialogFrame'
import { dialogTitle } from './labels'
import { excerpt, inCharacters, type Excerpt } from './textExcerpt'

/**
 * The two dialogs that go through the type layers' words: Edit › Check Spelling… shows each word
 * the dictionary lacks, with what it may have meant; Edit › Find and Replace Text… goes from one
 * place to the next. Both stay open while a person works, every change is its own history step, and
 * the layer a word stands in is the active one, so the canvas shows it.
 */

type Props = { command: KitCommand; info: PhotoInfo; onClose: () => void }

/** The words around a place, with the place itself marked. */
function Place({ at, layer }: { at: Excerpt; layer: string }) {
  return (
    <div className="photo-dialog-place" data-testid="photo-dialog-place">
      <span className="photo-dialog-hint">{layer}</span>
      <p>
        {at.before}
        <mark>{at.hit}</mark>
        {at.after}
      </p>
    </div>
  )
}

/** The text of a layer and making it the active one, for a place in it. */
function useLayerText(info: PhotoInfo) {
  const { query, run } = useKitEditor()
  const latest = useRef(info)
  latest.current = info
  return {
    nameOf: (layer: number) => latest.current.layers.find((item) => item.id === layer)?.name ?? '',
    text: async (layer: number) => (await query<{ text: string }>('text.info', { layer }))?.text ?? '',
    activate: async (layer: number) => {
      if (latest.current.activeLayer !== layer) await run('layer.select', { layer, mode: 'replace' })
    },
  }
}

type Misspelling = { layer: number; start: number; end: number; word: string; suggestions: string[] }

export function SpellingDialog({ command, info, onClose }: Props) {
  const words = useKitEditor()
  const { t, phrase, query, run } = words
  const place = useDialogPlace()
  const layers = useLayerText(info)
  const [allLayers, setAllLayers] = useState(true)
  const [ignored, setIgnored] = useState<readonly string[]>([])
  // The words found, and how many of them Ignore has passed.
  const [list, setList] = useState<{ found: Misspelling[]; passed: number } | null>(null)
  const [shown, setShown] = useState<Excerpt | null>(null)
  const [to, setTo] = useState('')
  const item = list?.found[list.passed] ?? null

  const check = async (all = allLayers, ignore = ignored, passed = 0) => {
    const answer = await query<{ misspellings: Misspelling[] }>(command.id, { action: 'list', allLayers: all, ignore: [...ignore] })
    const next = { found: answer?.misspellings ?? [], passed }
    setList(next)
    await show(next.found[passed] ?? null)
  }
  const show = async (next: Misspelling | null) => {
    setTo(next?.suggestions[0] ?? '')
    setShown(next ? excerpt(await layers.text(next.layer), next.start, next.end) : null)
    if (next) await layers.activate(next.layer)
  }
  const first = useRef(check)
  useEffect(() => void first.current(), [])

  const change = async (word = to) => {
    if (!item || !word) return
    await run(command.id, { action: 'change', layer: item.layer, start: item.start, end: item.end, word: item.word, replace: word })
    await check(allLayers, ignored, list?.passed)
  }
  const changeAll = async () => {
    if (!item || !to) return
    await run(command.id, { action: 'changeAll', word: item.word, replace: to, allLayers })
    await check()
  }
  const ignore = async () => {
    if (!list) return
    setList({ ...list, passed: list.passed + 1 })
    await show(list.found[list.passed + 1] ?? null)
  }
  const ignoreAll = async () => {
    if (!item) return
    const next = [...ignored, item.word]
    setIgnored(next)
    await check(allLayers, next)
  }
  const add = async () => {
    if (!item) return
    await run(command.id, { action: 'addToDictionary', word: item.word })
    await check()
  }
  const left = list ? list.found.length - list.passed : 0
  return (
    <PreviewDialog
      position={place.position}
      onMove={place.onMove}
      title={dialogTitle(words, command.title)}
      okLabel={phrase('Change')}
      okDisabled={!item || !to}
      keepOpen
      onOk={() => change()}
      cancelLabel={phrase('Done')}
      onCancel={onClose}
      ids={DIALOG_BUTTONS}
      testId={DIALOG_TEST_ID}
    >
      <div className="photo-dialog" data-command={command.id}>
        {item ? (
          <>
            <div className="photo-dialog-fields">
              <FieldRow label={phrase('Not in Dictionary:')}>
                <strong data-testid="photo-dialog-word">{item.word}</strong>
              </FieldRow>
              {shown ? <Place at={shown} layer={layers.nameOf(item.layer)} /> : null}
              <TextRow label={phrase('Change To:')} value={to} onChange={setTo} testId="photo-dialog-replace" />
              {item.suggestions.length ? (
                <FieldRow label={phrase('Suggestions:')}>
                  <span className="photo-dialog-buttons">
                    {item.suggestions.map((word) => (
                      <Button key={word} size="xs" pressed={word === to} onClick={() => setTo(word)} onDoubleClick={() => void change(word)} data-testid="photo-dialog-suggestion">
                        {word}
                      </Button>
                    ))}
                  </span>
                </FieldRow>
              ) : null}
            </div>
            <div className="photo-dialog-buttons">
              <Button size="xs" onClick={() => void ignore()} data-testid="photo-dialog-ignore">{phrase('Ignore')}</Button>
              <Button size="xs" onClick={() => void ignoreAll()} data-testid="photo-dialog-ignore-all">{phrase('Ignore All')}</Button>
              <Button size="xs" disabled={!to} onClick={() => void changeAll()} data-testid="photo-dialog-change-all">{phrase('Change All')}</Button>
              <Button size="xs" onClick={() => void add()} data-testid="photo-dialog-add-word">{t('option.addToDictionary')}</Button>
            </div>
          </>
        ) : null}
        <CheckRow
          label={phrase('Check All Layers')}
          checked={allLayers}
          onChange={(all) => {
            setAllLayers(all)
            void check(all)
          }}
          testId="photo-dialog-all-layers"
        />
        <div className="photo-dialog-hint" role="status" data-testid="photo-dialog-status">
          {!list ? '' : item ? t('dialog.wordsLeft', { count: left }) : phrase('Spell check complete.')}
        </div>
        {item ? null : <div className="photo-dialog-hint">{t('dialog.englishOnly')}</div>}
      </div>
    </PreviewDialog>
  )
}

type Found = { layer: number; start: number; end: number; text: string }
type FindState = { find: string; replace: string; caseSensitive: boolean; wholeWord: boolean; forward: boolean; allLayers: boolean }

let keptFind: FindState = { find: '', replace: '', caseSensitive: false, wholeWord: false, forward: true, allLayers: true }

export function FindTextDialog({ command, info, onClose }: Props) {
  const words = useKitEditor()
  const { t, phrase, run } = words
  const place = useDialogPlace()
  const layers = useLayerText(info)
  const [state, setState] = useState(keptFind)
  const [found, setFound] = useState<{ at: Excerpt; layer: number } | null>(null)
  const [status, setStatus] = useState('')
  const set = (next: Partial<FindState>) => {
    keptFind = { ...state, ...next }
    setState(keptFind)
    setStatus('')
    // Another search: what was found is not what Change would change.
    if (!('replace' in next)) setFound(null)
  }
  const go = async (action: 'find' | 'change' | 'changeFind' | 'changeAll') => {
    const said = await run(command.id, { ...state, action })
    if (!said) return
    const answer = JSON.parse(said) as { count?: number; layers?: number; found?: Found | null }
    if (action === 'changeAll') {
      setFound(null)
      setStatus(answer.count ? t('dialog.replaced', { count: answer.count, layers: answer.layers ?? 1 }) : t('dialog.notFound'))
      return
    }
    if (action === 'change') {
      setFound(null)
      setStatus(t('dialog.replacedOne'))
      return
    }
    const next = answer.found
    if (!next) {
      setFound(null)
      setStatus(t('dialog.notFound'))
      return
    }
    const text = await layers.text(next.layer)
    setFound({ layer: next.layer, at: excerpt(text, ...inCharacters(text, next.start, next.end)) })
    setStatus('')
    await layers.activate(next.layer)
  }
  const button = (action: 'change' | 'changeFind' | 'changeAll', label: string, enabled: boolean) => (
    <Button size="xs" disabled={!enabled} onClick={() => void go(action)} data-testid={`photo-dialog-${action}`}>
      {label}
    </Button>
  )
  return (
    <PreviewDialog
      position={place.position}
      onMove={place.onMove}
      title={dialogTitle(words, command.title)}
      okLabel={t('dialog.findNext')}
      okDisabled={!state.find}
      keepOpen
      onOk={() => go('find')}
      cancelLabel={phrase('Done')}
      onCancel={onClose}
      ids={DIALOG_BUTTONS}
      testId={DIALOG_TEST_ID}
    >
      <div className="photo-dialog" data-command={command.id}>
        <div className="photo-dialog-fields">
          <TextRow label={t('param.find')} value={state.find} onChange={(find) => set({ find })} testId="photo-dialog-find" />
          <TextRow label={phrase('Change To:')} value={state.replace} onChange={(replace) => set({ replace })} testId="photo-dialog-replace" />
        </div>
        <div className="photo-dialog-buttons">
          {button('change', phrase('Change'), found !== null)}
          {button('changeFind', t('option.changeFind'), found !== null)}
          {button('changeAll', phrase('Change All'), state.find !== '')}
        </div>
        {found ? <Place at={found.at} layer={layers.nameOf(found.layer)} /> : null}
        <div className="photo-dialog-hint" role="status" data-testid="photo-dialog-status">{status}</div>
        <CheckRow label={t('dialog.searchAllLayers')} checked={state.allLayers} onChange={(allLayers) => set({ allLayers })} testId="photo-dialog-all-layers" />
        <CheckRow label={t('param.caseSensitive')} checked={state.caseSensitive} onChange={(caseSensitive) => set({ caseSensitive })} testId="photo-dialog-case" />
        <CheckRow label={t('param.wholeWord')} checked={state.wholeWord} onChange={(wholeWord) => set({ wholeWord })} testId="photo-dialog-whole-word" />
        <CheckRow label={t('param.forward')} checked={state.forward} onChange={(forward) => set({ forward })} testId="photo-dialog-forward" />
      </div>
    </PreviewDialog>
  )
}

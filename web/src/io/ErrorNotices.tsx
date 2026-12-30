import { useLayoutEffect, useRef, useSyncExternalStore, type CSSProperties } from 'react'
import { Button, IconButton, TesseraIcons, type Strings } from '@kition/base/editor'
import { explainError } from './errors'

/**
 * The engine's errors as the person reads them: a notice with the
 * editor's own sentence (`errors.ts`), in the editor's language, or a general one for an error the
 * editor does not know; what the engine said is folded under Details, for a report. A known error
 * closes by itself after a while; an unknown one stays until closed, so its detail can be read.
 */

/** What the person can do about it, as a button of the notice, which closes with it. */
export type NoticeAction = { label: string; run: () => void }

export type Notice = { id: number; title: string; message: string; detail: string | null; stays: boolean; action?: NoticeAction; told?: boolean }

let notices: readonly Notice[] = []
let serial = 0
const listeners = new Set<() => void>()
const emit = () => {
  for (const listener of [...listeners]) listener()
}

/** How long a notice for a known error stays. */
const KNOWN_MS = 8000
/** At most this many notices show; older ones give way. */
const MOST = 3

export function dismissNotice(id: number) {
  notices = notices.filter((notice) => notice.id !== id)
  emit()
}

/** Shows `message` (and `detail`, folded) under `title`; one that `stays` waits to be closed. */
export function pushNotice(title: string, message: string, detail: string | null = null, stays = false): number {
  // The same error again (a refused step retried at once) is the notice already there.
  const same = notices.find((notice) => notice.title === title && notice.message === message && notice.detail === detail)
  if (same) return same.id
  serial += 1
  const id = serial
  notices = [...notices, { id, title, message, detail, stays }].slice(-MOST)
  emit()
  if (!stays) setTimeout(() => dismissNotice(id), KNOWN_MS)
  return id
}

/** Tells the person something that is no error (what a save leaves out): shows for `ms`, or until closed without it. */
export function tellNotice(title: string, message: string, { ms, action }: { ms?: number; action?: NoticeAction } = {}): number {
  serial += 1
  const id = serial
  notices = [...notices.filter((notice) => notice.title !== title), { id, title, message, detail: null, stays: ms === undefined, action, told: true }].slice(-MOST)
  emit()
  if (ms !== undefined) setTimeout(() => dismissNotice(id), ms)
  return id
}

/** Reports `error` under `title` in the editor's words (`t`): the `report` the editor state takes. */
export function reportError(t: Strings, title: string, error: unknown): number {
  const explained = explainError(error)
  return pushNotice(title || t('error.title'), t(explained.key), explained.detail, !explained.known)
}

const subscribe = (listener: () => void) => {
  listeners.add(listener)
  return () => listeners.delete(listener)
}

export function ErrorNotices({ t }: { t: Strings }) {
  const shown = useSyncExternalStore(subscribe, () => notices)
  const area = useRef<HTMLDivElement>(null)
  const newest = shown.at(-1)?.id
  // The area begins at its end (`app.css`): a new notice is in view wherever the person had scrolled to.
  useLayoutEffect(() => area.current?.scrollTo(0, 0), [newest])
  if (!shown.length) return null
  return (
    <div ref={area} className="photo-notices" role="region" aria-label={t('error.title')} style={{ '--photo-notices': shown.length } as CSSProperties}>
      <div className="photo-notices-list">
        {shown.map((notice) => (
          <div key={notice.id} className="photo-notice" data-told={notice.told || undefined} role="alert" data-testid={notice.told ? 'photo-notice' : 'photo-error'}>
            <div className="photo-notice-head">
              <strong className="photo-notice-title">{notice.title}</strong>
              <IconButton icon={TesseraIcons.XIcon} label={t('error.dismiss')} onClick={() => dismissNotice(notice.id)} data-testid={notice.told ? 'photo-notice-close' : 'photo-error-close'} />
            </div>
            <p className="photo-notice-message" data-testid={notice.told ? 'photo-notice-message' : 'photo-error-message'}>
              {notice.message}
            </p>
            {notice.action ? (
              <div className="photo-notice-actions">
                <Button size="sm" variant="secondary" data-testid="photo-notice-action" onClick={() => { dismissNotice(notice.id); notice.action?.run() }}>{notice.action.label}</Button>
              </div>
            ) : null}
            {notice.detail ? (
              <details className="photo-notice-detail" data-testid="photo-error-detail">
                <summary>{t('error.details')}</summary>
                <code>{notice.detail}</code>
              </details>
            ) : null}
          </div>
        ))}
      </div>
    </div>
  )
}

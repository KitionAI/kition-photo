/**
 * What a save leaves out, as the person reads it. The engine names, in the document's state, what
 * the reader could not take of the file (`unread`: the file is not saved over then) and what the
 * image holds that its PSD does not keep (`notKept`: the rest is saved); each has a sentence of the
 * editor's own (`unread.<kind>`, `notKept.<kind>` in `strings.ts`). Pure, so `node --test` checks it.
 */
export type Loss = { kind: string; name?: string; text: string }

type Strings = (key: string, values?: Record<string, string | number>) => string

/** The kinds of each the editor words itself. */
export const UNREAD_KINDS = ['layerPixels', 'layerMask', 'filterMask', 'filterMasks', 'blendMode', 'group', 'picture', 'channels', 'layers', 'colorMode', 'unknownMode'] as const
export const NOT_KEPT_KINDS = ['movie', 'adjustment', 'stackMode', 'editableFilter', 'warp', 'timeline', 'variables', 'colorMode', 'channels', 'paths'] as const

/** How long the notice shows: it is read before the first save. */
export const LOSS_NOTICE_MS = 30_000
/** At most this many are named. */
const NAMED = 5

/** The losses of one kind of telling as one sentence each, `t`'s, at most five of them. */
function sentences(t: Strings, group: 'unread' | 'notKept', losses: readonly Loss[]): string {
  const said = losses.slice(0, NAMED).map((loss) => {
    const key = `${group}.${loss.kind}`
    const text = t(key, { name: loss.name ?? '' })
    return text === key ? loss.text : text
  })
  if (losses.length > NAMED) said.push(t('loss.more', { count: losses.length - NAMED }))
  return said.join(' ')
}

/** The notice for a file that was not read whole, or `null` for one that was. */
export function unreadNotice(t: Strings, losses: readonly Loss[] | undefined): { title: string; message: string } | null {
  if (!losses?.length) return null
  return { title: t('loss.unreadTitle'), message: `${sentences(t, 'unread', losses)} ${t('loss.unreadWhatNow')}` }
}

/** The notice of a PSD that leaves `losses` out of the image, or `null` for one that leaves nothing out. */
export function notKeptNotice(t: Strings, losses: readonly Loss[] | undefined): { title: string; message: string } | null {
  if (!losses?.length) return null
  return { title: t('loss.notKeptTitle'), message: `${sentences(t, 'notKept', losses)} ${t('loss.notKeptWhatNow')}` }
}

/**
 * Tells what a PSD does not keep, once each: `next` answers the notice when the image has come to
 * hold something the person was not told of, else `null`.
 */
export class NotKeptNotice {
  private readonly told = new Set<string>()

  next(t: Strings, losses: readonly Loss[] | undefined): { title: string; message: string } | null {
    const fresh = (losses ?? []).filter((loss) => !this.told.has(`${loss.kind}:${loss.name ?? ''}`))
    if (!fresh.length) return null
    for (const loss of fresh) this.told.add(`${loss.kind}:${loss.name ?? ''}`)
    return notKeptNotice(t, losses)
  }
}

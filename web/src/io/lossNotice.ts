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
/** At most this many are named: of all that was not read, and of each kind a PSD does not keep. */
const NAMED = 5

/** The sentence `key` of `t` about `losses`, or the engine's own words where `t` has none. */
function sentence(t: Strings, key: string, losses: readonly Loss[]): string {
  const text = t(key, { name: losses.map((loss) => loss.name ?? '').join(t('loss.between')) })
  return text === key ? losses.map((loss) => loss.text).join('; ') : text
}

/** What was not read as one sentence each, at most five of them. */
function unreadSentences(t: Strings, losses: readonly Loss[]): string {
  const said = losses.slice(0, NAMED).map((loss) => sentence(t, `unread.${loss.kind}`, [loss]))
  if (losses.length > NAMED) said.push(t('loss.more', { count: losses.length - NAMED }))
  return said.join(' ')
}

/** Every kind of `losses` as one sentence, which names at most five of the kind, the `fresh` ones first, and counts the rest. */
function notKeptSentences(t: Strings, losses: readonly Loss[], fresh: ReadonlySet<Loss>): string {
  const kinds = new Map<string, Loss[]>()
  for (const loss of losses) {
    const kind = kinds.get(loss.kind)
    if (kind) kind.push(loss)
    else kinds.set(loss.kind, [loss])
  }
  return [...kinds].map(([kind, all]) => {
    const named = [...all.filter((loss) => fresh.has(loss)), ...all.filter((loss) => !fresh.has(loss))].slice(0, NAMED)
    const said = sentence(t, `notKept.${kind}`, named)
    return all.length > NAMED ? `${said} ${t('loss.moreAlike', { count: all.length - NAMED })}` : said
  }).join(' ')
}

/** The notice for a file that was not read whole, or `null` for one that was. */
export function unreadNotice(t: Strings, losses: readonly Loss[] | undefined): { title: string; message: string } | null {
  if (!losses?.length) return null
  return { title: t('loss.unreadTitle'), message: `${unreadSentences(t, losses)} ${t('loss.unreadWhatNow')}` }
}

/** The notice of a PSD that leaves `losses` out of the image, or `null` for one that leaves nothing out. */
export function notKeptNotice(t: Strings, losses: readonly Loss[] | undefined, fresh: ReadonlySet<Loss> = new Set()): { title: string; message: string } | null {
  if (!losses?.length) return null
  return { title: t('loss.notKeptTitle'), message: `${notKeptSentences(t, losses, fresh)} ${t('loss.notKeptWhatNow')}` }
}

/**
 * Tells what a PSD does not keep, once each: `next` answers the notice when the image has come to
 * hold something the person was not told of, else `null`.
 */
export class NotKeptNotice {
  private readonly told = new Set<string>()

  next(t: Strings, losses: readonly Loss[] | undefined): { title: string; message: string } | null {
    const fresh = new Set((losses ?? []).filter((loss) => !this.told.has(`${loss.kind}:${loss.name ?? ''}`)))
    if (!fresh.size) return null
    for (const loss of fresh) this.told.add(`${loss.kind}:${loss.name ?? ''}`)
    return notKeptNotice(t, losses, fresh)
  }
}

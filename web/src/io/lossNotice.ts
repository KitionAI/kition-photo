/**
 * What a save leaves out, as the person reads it. The engine names, in the document's state, what
 * the reader could not take of the file (`unread`: the file is not saved over then) and what the
 * image holds that its PSD does not keep (`notKept`: the rest is saved); each has a sentence of the
 * editor's own (`unread.<kind>`, `notKept.<kind>` in `strings.ts`). Pure, so `node --test` checks it.
 */
export type Loss = { kind: string; name?: string; layer?: number | null; parts?: readonly string[]; text: string }

type Strings = (key: string, values?: Record<string, string | number>) => string

/** The kinds of each the editor words itself. */
export const UNREAD_KINDS = ['layerPixels', 'layerMask', 'filterMask', 'filterMasks', 'blendMode', 'group', 'picture', 'channels', 'layers', 'colorMode', 'unknownMode'] as const
export const NOT_KEPT_KINDS = ['movie', 'adjustment', 'stackMode', 'editableFilter', 'warp', 'effects', 'glowPattern', 'polygon', 'lastState', 'timeline', 'variables', 'colorMode', 'channels', 'paths'] as const

/** What a Kition Image does not keep either: effects that only the Last Document State has. */
const LAST_STATE = 'lastState'

/** Beside one of these it is not said that the rest is saved. */
const REST_UNSAID: ReadonlySet<string> = new Set(['effects', 'glowPattern', 'polygon', LAST_STATE])

/** Each of these is about one effect of a layer, the one of its `parts`. */
const OF_AN_EFFECT: ReadonlySet<string> = new Set(['effects', 'glowPattern', LAST_STATE])

/** How long the notice shows: it is read before the first save. */
export const LOSS_NOTICE_MS = 30_000
/** At most this many are named: of all that was not read, and of each kind a PSD does not keep, or of each effect. */
const NAMED = 5

/** The sentence `key` of `t` about `losses`, of the same `effect` if of one, or the engine's own words where `t` has none. */
function sentence(t: Strings, key: string, losses: readonly Loss[], effect = ''): string {
  const text = t(key, { name: losses.map((loss) => loss.name ?? '').join(t('loss.between')), effect })
  return text === key ? losses.map((loss) => loss.text).join('; ') : text
}

/** What was not read as one sentence each, at most five of them. */
function unreadSentences(t: Strings, losses: readonly Loss[]): string {
  const said = losses.slice(0, NAMED).map((loss) => sentence(t, `unread.${loss.kind}`, [loss]))
  if (losses.length > NAMED) said.push(t('loss.more', { count: losses.length - NAMED }))
  return said.join(' ')
}

/**
 * Every kind of `losses` as one sentence, or every effect of a kind, which names at most five of them, the `fresh`
 * ones first, and counts the rest.
 */
function notKeptSentences(t: Strings, losses: readonly Loss[], fresh: ReadonlySet<Loss>): string {
  const groups = new Map<string, { kind: string; effect: string; all: Loss[] }>()
  for (const loss of losses) {
    const effect = OF_AN_EFFECT.has(loss.kind) ? loss.parts?.[0] ?? '' : ''
    const key = `${loss.kind} ${effect}`
    const group = groups.get(key)
    if (group) group.all.push(loss)
    else groups.set(key, { kind: loss.kind, effect, all: [loss] })
  }
  return [...groups.values()].map(({ kind, effect, all }) => {
    const named = [...all.filter((loss) => fresh.has(loss)), ...all.filter((loss) => !fresh.has(loss))].slice(0, NAMED)
    const said = sentence(t, `notKept.${kind}`, named, effect && t(effect))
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
  // What a Kition Image keeps, then that it does, and then what it does not keep.
  const kept = losses.filter((loss) => loss.kind !== LAST_STATE)
  const whatNow = t(losses.some((loss) => REST_UNSAID.has(loss.kind)) ? 'loss.keptThese' : 'loss.notKeptWhatNow')
  const said = [...(kept.length ? [notKeptSentences(t, kept, fresh), whatNow] : []), notKeptSentences(t, losses.filter((loss) => loss.kind === LAST_STATE), fresh)]
  return { title: t('loss.notKeptTitle'), message: said.filter(Boolean).join(' ') }
}

/** What `loss` is of: its kind, the layer and what it is called, and each part of the layer that is lost. */
function lost({ kind, name, layer, parts }: Loss): string[] {
  return (parts?.length ? parts : ['']).map((part) => JSON.stringify([kind, layer ?? null, name ?? '', part]))
}

/**
 * Tells what a PSD does not keep, once each: `next` answers the notice when the image has come to
 * hold something the person was not told of, else `null`.
 */
export class NotKeptNotice {
  private readonly told = new Set<string>()

  next(t: Strings, losses: readonly Loss[] | undefined): { title: string; message: string } | null {
    const fresh = new Set((losses ?? []).filter((loss) => lost(loss).some((part) => !this.told.has(part))))
    if (!fresh.size) return null
    for (const loss of fresh) for (const part of lost(loss)) this.told.add(part)
    return notKeptNotice(t, losses, fresh)
  }
}

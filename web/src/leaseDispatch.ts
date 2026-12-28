import type { HostConnection, KitEngine, KitLeases, KitTool, LeaseOutcome } from '@kition/base/editor'
import { KitRpcError } from '@kition/base/protocol'
import { peerPrincipals, scopesFor, type Params, type PhotoScene, type ScopeAgent, type ScopeInfo } from './leaseScopes.ts'

/**
 * The leases a co-edited image's commands, drags and dialog previews hold (`leaseScopes.ts` names
 * them). A command takes every scope it needs, in sorted order, before it runs; a refusal of any
 * gives back the ones taken and runs nothing. A drag or a dialog takes them at its press or first
 * preview and keeps them until its release or Apply, which first confirms they are still this
 * session's (L2): a lease can expire while the connection is down and someone else take it, and
 * then the drag or the dialog is dropped and nothing is written. Every refusal tells the person
 * why: who holds it, that the others cannot be reached, or that the change names nothing to act on.
 *
 * The SDK comes in as [`LeaseKit`], so a unit test runs this against a fake host.
 */

export type Refusal = Extract<LeaseOutcome, { granted: false }> | { granted: false; reason: 'unscoped'; holder: null }

/** What of the SDK the leases use, and how a refusal is told. */
export type LeaseKit = {
  kitLeases: (host: HostConnection) => KitLeases
  /** Tells the person why an edit was not made; `lost` when a held lease was lost before it was written. */
  refused: (host: HostConnection, refusal: Refusal, lost: boolean) => void
}

/** The scopes held for an edit: given back by `release`; `confirm` before writing (L2). */
export type Hold = {
  release: () => Promise<void>
  /** Whether every scope is still this session's; when one is not, the person has been told. */
  confirm: () => Promise<boolean>
  scopes: readonly string[]
}

const NOTHING: Hold = { release: async () => {}, confirm: async () => true, scopes: [] }

export const sceneOf = async (doc: Pick<KitEngine, 'invoke'>): Promise<PhotoScene> => JSON.parse(await doc.invoke<string>('collaborationScene'))

/** The error a refused command throws, with the refusal in its data. */
export function refusalError(refusal: Refusal, command: string, scope?: string) {
  const message = refusal.reason === 'held' ? (refusal.holder?.name ?? 'Another editor') + ' is editing'
    : refusal.reason === 'unavailable' ? 'The other editors cannot be reached'
    : refusal.reason === 'unscoped' ? 'The change names nothing to act on'
    : 'The document is read-only'
  return new KitRpcError(-32000, message, { reason: refusal.reason, holder: refusal.holder, scope, command })
}

type Held = { count: number; ready: Promise<void>; lease: boolean }
const heldByHost = new WeakMap<HostConnection, Map<string, Held>>()

/** A thread is taken with the comment permission, which a person who may only comment has. */
const permissionFor = (scope: string) => (scope.startsWith('thread:') ? { permission: 'comment' as const } : undefined)

/** Confirms `scope` is still this session's; tells the person when it is not. */
async function reconfirm(kit: LeaseKit, host: HostConnection, scope: string): Promise<boolean> {
  const outcome = await kit.kitLeases(host).reconfirm(scope, permissionFor(scope))
  if (outcome.granted) return true
  kit.refused(host, outcome, true)
  return false
}

/**
 * Takes one scope for `command`, shared with an edit of this page that holds it already (a drag's
 * scope reused by the command its release runs): then it is confirmed first (L2).
 */
async function take(kit: LeaseKit, host: HostConnection, scope: string, command: string): Promise<() => Promise<void>> {
  let table = heldByHost.get(host)
  if (!table) heldByHost.set(host, table = new Map())
  let held = table.get(scope)
  if (held && held.count > 0) {
    held.count++
    const mine = held
    try {
      await mine.ready
      if (!(await reconfirm(kit, host, scope))) throw refusalError({ granted: false, reason: 'held', holder: kit.kitLeases(host).heldByOther(scope)?.holder ?? null }, command, scope)
    } catch (error) {
      await drop(kit, host, table, scope, mine)
      throw error
    }
    return () => drop(kit, host, table, scope, mine)
  }
  const leases = kit.kitLeases(host)
  const entry: Held = { count: 1, lease: false, ready: Promise.resolve() }
  entry.ready = (async () => {
    const known = leases.heldByOther(scope)
    const outcome: LeaseOutcome = known ? { granted: false, reason: 'held', holder: known.holder } : await leases.acquire(scope, permissionFor(scope))
    if (!outcome.granted) {
      kit.refused(host, outcome, false)
      throw refusalError(outcome, command, scope)
    }
    entry.lease = outcome.lease != null
  })()
  table.set(scope, entry)
  try {
    await entry.ready
  } catch (error) {
    if (table.get(scope) === entry) table.delete(scope)
    entry.count = 0
    throw error
  }
  return () => drop(kit, host, table, scope, entry)
}

async function drop(kit: LeaseKit, host: HostConnection, table: Map<string, Held>, scope: string, held: Held) {
  if (--held.count > 0) return
  if (table.get(scope) === held) table.delete(scope)
  if (held.lease) await kit.kitLeases(host).release(scope)
}

/** What a reservation asks of the open engine: the image's layers and lists, and for a comment command its threads. */
type LeaseEngine = Pick<KitEngine, 'invoke'> & Partial<Pick<KitEngine, 'execute'>>

/** The thread of the comment `id` names (`comment:…`), as `comment.list` tells it, which a person who may only comment reads too. */
async function threadsOf(doc: LeaseEngine, id: unknown): Promise<Record<string, string>> {
  if (!doc.execute || typeof id !== 'string' || !id.startsWith('comment:')) return {}
  const listed = JSON.parse(await doc.execute('comment.list', {})) as { threads?: { id: string; comments?: { id: string }[] }[] }
  return Object.fromEntries((listed.threads ?? []).flatMap((thread) => (thread.comments ?? []).map((comment) => [comment.id, thread.id])))
}

/**
 * Takes every scope `command` with `params` needs (none where the host coordinates no leases).
 * A writing command no scope can be named for is refused (L4).
 */
export async function reserve(kit: LeaseKit, host: HostConnection, doc: LeaseEngine, command: string, params: Params, info: ScopeInfo, agent?: ScopeAgent): Promise<Hold> {
  const leases = kit.kitLeases(host)
  if (!leases.available) return NOTHING
  // A comment command's scope is its thread: it reads nothing of the image (which a person who may
  // only comment cannot ask for).
  const scene = command.startsWith('comment.')
    ? { root: '', layers: [], lists: {}, threads: await threadsOf(doc, params.id), active: null, selected: [], frame: 0 }
    : await sceneOf(doc)
  const planned = scopesFor(scene, command, params, info, agent)
  if (planned === null) {
    const refusal: Refusal = { granted: false, reason: 'unscoped', holder: null }
    kit.refused(host, refusal, false)
    throw refusalError(refusal, command)
  }
  const scopes = new Set(planned)
  for (const scope of peerPrincipals(scene, scopes, leases.list().filter(lease => !lease.holder.self).map(lease => lease.scope))) scopes.add(scope)
  const sorted = [...scopes].sort()
  const releases: Array<() => Promise<void>> = []
  const release = async () => { for (const give of releases.splice(0).reverse()) await give() }
  try {
    for (const scope of sorted) releases.push(await take(kit, host, scope, command))
  } catch (error) {
    await release()
    throw error
  }
  return {
    release,
    scopes: sorted,
    confirm: async () => {
      for (const scope of sorted) if (!(await reconfirm(kit, host, scope))) return false
      return true
    },
  }
}

/** A series of previews shares one grant until Apply (which confirms it first), Cancel or unmount. */
export function editLeases(kit: LeaseKit, host: HostConnection, doc: Pick<KitEngine, 'invoke'>, info: () => ScopeInfo) {
  const retained = new Map<string, Hold>()
  let closed = false
  return {
    async hold(command: string, params: Params) {
      if (!kit.kitLeases(host).available) return
      const key = JSON.stringify([command, params.layer, params.layers, params.target, params.channel, params.index])
      if (retained.has(key)) return
      const hold = await reserve(kit, host, doc, command, params, info())
      if (closed) { await hold.release(); throw new Error('The edit ended') }
      retained.set(key, hold)
    },
    /** Before Apply: whether every scope the previews hold is still this session's. */
    async confirm() {
      for (const hold of retained.values()) if (!(await hold.confirm())) return false
      return true
    },
    async close() {
      closed = true
      for (const hold of retained.values()) await hold.release()
      retained.clear()
    },
  }
}

/** A command runner under leases: every writing command takes its scopes while it runs. */
export function leasedExecute<T>(kit: LeaseKit, host: HostConnection, doc: LeaseEngine, writes: (command: string) => Promise<boolean>, info: () => ScopeInfo, execute: (command: string, params: Params, agent?: ScopeAgent) => Promise<T>) {
  return async (command: string, params: Params = {}, agent?: ScopeAgent): Promise<T> => {
    if (!(await writes(command)) || params.peek === true) return execute(command, params, agent)
    const hold = await reserve(kit, host, doc, command, params, info(), agent)
    try { return await execute(command, params, agent) } finally { await hold.release() }
  }
}

/** What a caller of `execute` states after a command and its parameters. */
type Rest = Parameters<KitEngine['execute']> extends [unknown, unknown?, ...infer R] ? R : never

/**
 * Puts the open engine's `execute` under the leases: the SDK session's commands and its live agent
 * both run through it. What a caller states after the parameters (whose step it is, an agent's
 * state, that a host's step is in the form the kit's tools list) reaches the engine as it came.
 * On a page that may only comment (`commentsOnly`), nothing but comment commands writes or is leased.
 * Returns what takes the leases off again.
 */
export function leasedEngine(kit: LeaseKit, host: HostConnection, doc: Pick<KitEngine, 'execute' | 'commands' | 'invoke'>, info: () => ScopeInfo, commentsOnly = false): () => void {
  const execute = doc.execute.bind(doc)
  const mutations = doc.commands().then(commands => new Set(commands.filter(c => c.mutates).map(c => c.id)))
  doc.execute = async (command, params = {}, ...rest: Rest) => {
    const run = leasedExecute<string>(kit, host, doc, async id => (!commentsOnly || id.startsWith('comment.')) && (await mutations).has(id), info, (id, p) => execute(id, p, ...rest))
    return run(command, params, rest[1])
  }
  return () => { doc.execute = execute }
}

/**
 * Waits for all grants before beginning even a preview; pointer events arriving meanwhile keep
 * their order, and cancelling while the host replies never starts the tool. The release first
 * confirms the grants (L2): when one was lost, the gesture is cancelled (its preview dropped) and
 * nothing is written.
 */
export function leasedGesture(kit: LeaseKit, tool: KitTool, host: HostConnection, doc: Pick<KitEngine, 'invoke'> | null, info: () => ScopeInfo, action: (p: Parameters<KitTool['begin']>[0]) => Promise<[string, Params] | null>): KitTool {
  if (!doc || !kit.kitLeases(host).available) return tool
  return { ...tool, begin(pointer, context) {
    let cancelled = false
    let gesture: ReturnType<KitTool['begin']>
    let hold: Hold | undefined
    let queue = action(pointer).then(async command => {
      if (cancelled) return
      if (command) hold = await reserve(kit, host, doc, command[0], command[1], info())
      if (cancelled) { await hold?.release(); return }
      gesture = tool.begin(pointer, context)
      if (!gesture) await hold?.release()
    }).catch(() => context.overlay.clear())
    return {
      move: (p, ctx) => { queue = queue.then(() => gesture?.move?.(p, ctx)) },
      end: (p, ctx) => {
        void queue.then(async () => {
          if (hold && gesture && !(await hold.confirm())) return gesture.cancel?.(ctx)
          return gesture?.end?.(p, ctx)
        }).finally(() => gesture && hold?.release())
      },
      cancel: ctx => { cancelled = true; void queue.then(() => gesture?.cancel?.(ctx)).finally(() => gesture && hold?.release()) },
    }
  } }
}

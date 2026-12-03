import { useLayoutEffect } from 'react'
import { kitLeases, withObjectLease, type HostConnection, type KitEngine, type KitTool } from '@kition/sdk/editor'
import { KitRpcError } from '@kition/sdk/protocol'
import type { PhotoInfo } from './photo'

type Params = Record<string, unknown>
type Layer = { local: number; id: string; parent: string; group: boolean; text: string | null; mask: string | null; frames: string[]; styles: string[]; link: number | null }
type Resource = { id: string; name?: string; key?: string; number?: number; surface?: string; position?: [number, number] }
export type PhotoScene = { root: string; layers: Layer[]; lists: Record<string, Resource[]>; active: number | null; selected: number[]; frame: number }
export const sceneOf = async (doc: KitEngine): Promise<PhotoScene> => JSON.parse(await doc.invoke<string>('collaborationScene'))
const order = (id: string, field: string) => 'order:' + id + ':' + field
const layerScope = (id: string) => 'layer:' + id
const surface = (id: string) => 'surface:' + id
const object = (id: string) => 'object:' + id

/** Acquire the members too, so an equality-only host arbitrates simultaneous group/member
 * requests. A refusal before the final grant unwinds every earlier grant without an edit. */
function members(scene: PhotoScene, layer: Layer): string[] {
  const scopes = [layerScope(layer.id), ...layer.styles.map(object), ...layer.frames.map(surface)]
  if (layer.mask) scopes.push(surface(layer.mask))
  if (layer.group) {
    scopes.push(order(layer.id, 'layers'))
    for (const child of scene.layers.filter(node => node.parent === layer.id)) scopes.push(...members(scene, child))
  }
  return scopes
}

type Agent = Parameters<KitEngine['execute']>[3]
function scopesFor(scene: PhotoScene, command: string, p: Params, info: PhotoInfo | null, agent?: Agent): string[] {
  const saved = agent?.state.state ? JSON.parse(agent.state.state) : null
  const supplied = [p.layer, p.layers, p.addTo, p.from, p.to, agent?.set?.on, agent?.set?.part?.layer].flat(2).filter(v => v != null)
  const active = saved?.active ?? scene.active
  const selected = saved?.selection ?? scene.selected
  const ids = supplied.length ? supplied : selected.length ? selected : [active]
  let layers = scene.layers.filter(l => ids.includes(l.local) || ids.includes(l.id) || ids.includes(String(l.local)))
  const primary = scene.layers.find(l => l.local === active)
  // Characters typed into a type layer merge through its text field: no lease. Its frame, styles,
  // kerning and name stay leased by the layer (`range` alone only narrows `kerning`).
  const only = (...keys: string[]) => Object.keys(p).every(k => keys.includes(k))
  const onlyText = (command === 'text.edit' && ('text' in p || 'replace' in p) && only('text', 'replace', 'range', 'coalesce', 'layer'))
    || (command === 'text.insertText' && only('layer', 'text', 'at', 'range', 'label'))
    || (command === 'text.pasteLoremIpsum' && p.new !== true && only('layer', 'at', 'new'))
    || (command === 'edit.checkSpelling' && ['change', 'changeAll'].includes(p.action as string))
    || (command === 'note.set' && only('index', 'text', 'coalesce'))
  if (onlyText || p.target === 'quickMask') return []
  if (command.startsWith('timeline.') || ['layerComp.apply', 'layerComp.restoreLastDocumentState','channel.merge','channel.split'].includes(command)) return ['*']
  if (/^(image\.(?!adjustments\.)|canvas\.|file\.(?!place)|action\.|history\.|edit\.(undo|redo))/.test(command)) return ['*']

  const list = command.startsWith('channel.') || command === 'select.saveSelection' ? 'channels'
    : command.startsWith('note.') ? 'notes' : command.startsWith('path.') && !['path.fill','path.stroke'].includes(command) ? 'paths'
    : command.startsWith('comp.') || command.startsWith('layerComp.') ? 'comps' : command.startsWith('pattern.') ? 'patterns' : null
  if (list) {
    const entries = scene.lists[list]
    if (/\.(new|add|create)/i.test(command) && list !== 'channels') return []
    const ref = p.channel ?? p.index ?? p.note ?? p.path ?? p.comp ?? p.pattern ?? p.id ?? (list === 'channels' && info?.channels?.target.kind === 'alpha' ? info.channels.target.index : undefined)
    const row = entries.find(r => r.id === ref || r.name === ref || r.number === ref || r.key === ref) ?? entries[Number(ref)]
    const affected = row ? [row] : entries
    const scopes = affected.flatMap(r => r.surface ? [object(r.id),surface(r.surface)] : [object(r.id)])
    if (/delete|move|reorder|new|duplicate|saveSelection/i.test(command)) scopes.push(order(scene.root, list))
    return scopes
  }
  if (command === 'path.fill' || command === 'path.stroke') return primary ? [layerScope(primary.id)] : []
  const frameOrder = /duplicateFrame|deleteFrame|insertBlankFrame|newFrame|addFrame|moveFrame/i.test(command)
  if (frameOrder) return layers.flatMap(l => [order(l.id, 'frames'), ...l.frames.map(surface)])
  const create = /^(text\.add|layer\.new[.A-Z]|shape\.(add|presets.place)|file\.place)/.test(command) && p.addTo == null
  const structural = create || /^(layer\.(arrange|moveTo|groupLayers|ungroup|delete$|duplicate|merge|flatten|newGroup)|arrange\.(group|ungroup|bringForward|bringToFront|sendBackward|sendToBack|reverse))/.test(command)
  if (structural) {
    const containers = new Set((layers.length ? layers : primary ? [primary] : []).map(l => l.parent))
    if (!containers.size) containers.add(scene.root)
    const dest = scene.layers.find(l => l.local === p.target)
    if (dest) containers.add(p.position === 'into' ? dest.id : dest.parent)
    const scopes: string[] = []
    for (const id of containers) {
      scopes.push(order(id, 'layers'))
      for (const child of scene.layers.filter(l => l.parent === id)) scopes.push(...members(scene, child))
    }
    return scopes
  }
  const pixel = /^(paint\.|filter\.|image\.adjustments\.|edit\.(fill|clear|cut|paste|stroke))/.test(command)
  if (pixel && p.target == null && info?.channels?.quickMask) return []
  const target = p.target as {channel?: number} | undefined
  const channel = target?.channel ?? (pixel && p.target == null && info?.channels?.target.kind === 'alpha' ? info.channels.target.index : undefined)
  if (channel != null && scene.lists.channels[channel]?.surface) return [surface(scene.lists.channels[channel].surface!)]
  if (pixel && !supplied.length && primary) layers = [primary]
  if (/translate|transform|nudge/i.test(command)) {
    const links = new Set(layers.map(l => l.link).filter(n => n != null))
    layers = scene.layers.filter(l => layers.includes(l) || links.has(l.link!))
  }
  return layers.flatMap(l => {
    if (p.target === 'mask' || /layerMask\.(density|feather|invert|enabled|linked)|setMask/i.test(command)) return l.mask ? [surface(l.mask)] : [layerScope(l.id)]
    if (pixel && l.frames.length) return [surface(l.frames[Math.min(scene.frame, l.frames.length - 1)])]
    if (command.startsWith('layer.layerMask.') && l.mask) return [layerScope(l.id), surface(l.mask)]
    if (command.startsWith('layer.videoLayers.')) return [layerScope(l.id), ...l.frames.map(surface)]
    return l.group ? members(scene, l) : [layerScope(l.id)]
  })
}

type Release = () => Promise<void>
type Held = { count: number; ready: Promise<void>; close: () => void; finished: Promise<void> }
const heldByHost = new WeakMap<HostConnection, Map<string, Held>>()

async function take(host: HostConnection, scope: string, command: string): Promise<Release> {
  let table = heldByHost.get(host)
  if (!table) heldByHost.set(host, table = new Map())
  let held = table.get(scope)
  if (!held) {
    let enter!: () => void, close!: () => void
    const entered = new Promise<void>(r => { enter = r })
    const done = new Promise<void>(r => { close = r })
    const finished = withObjectLease(host, scope, async () => { enter(); await done }).then(result => {
      if (!result.granted) throw new KitRpcError(-32000, (result.holder?.name ?? 'Another editor') + ' is editing', { reason: result.reason, holder: result.holder, scope, command })
    })
    held = { count: 0, ready: Promise.race([entered, finished]), close, finished }
    table.set(scope, held)
  }
  if (held.count < 0) {
    await held.finished
    return take(host, scope, command)
  }
  const mine = held
  mine.count++
  try { await mine.ready } catch (error) { if (table.get(scope) === mine) table.delete(scope); throw error }
  return async () => {
    if (--mine.count) return
    mine.count = -1
    mine.close()
    try { await mine.finished } finally { if (table.get(scope) === mine) table.delete(scope) }
  }
}

export async function reserve(host: HostConnection, doc: KitEngine, command: string, params: Params, info: PhotoInfo | null, agent?: Agent) {
  if (!kitLeases(host).available) return async () => {}
  const scene = await sceneOf(doc)
  const scopes = new Set(scopesFor(scene, command, params, info, agent))
  // A peer's group/order may be represented by its single principal scope.
  for (const lease of kitLeases(host).list()) {
    if (lease.holder.self) continue
    const node = scene.layers.find(l => layerScope(l.id) === lease.scope && l.group)
    const container = [scene.root, ...scene.layers.filter(l => l.group).map(l => l.id)].find(id => order(id, 'layers') === lease.scope)
    const children = node ? members(scene, node) : container ? scene.layers.filter(l => l.parent === container).flatMap(l => members(scene, l)) : []
    if (children.some(s => scopes.has(s))) scopes.add(lease.scope)
  }
  const releases: Release[] = []
  const release = async () => { for (const drop of releases.splice(0).reverse()) await drop() }
  try {
    for (const scope of [...scopes].sort()) releases.push(await take(host, scope, command))
    return release
  } catch (error) { await release(); throw error }
}

/** A series of previews can share the same grant until Apply, Cancel or unmount. */
export function editLeases(host: HostConnection, doc: KitEngine, info: () => PhotoInfo | null) {
  const retained = new Map<string, Release>()
  let closed = false
  return {
    async hold(command: string, params: Params) {
      if (!kitLeases(host).available) return
      const key = JSON.stringify([command, params.layer, params.layers, params.target, params.channel, params.index])
      if (retained.has(key)) return
      const release = await reserve(host, doc, command, params, info())
      if (closed) { await release(); throw new Error('The edit ended') }
      retained.set(key, release)
    },
    async close() {
      closed = true
      for (const release of retained.values()) await release()
      retained.clear()
    },
  }
}

/** Both the SDK session's commands and its live agent use the open engine's execute port. */
export function usePhotoCommandLeases(host: HostConnection, doc: KitEngine | null, info: React.RefObject<PhotoInfo | null>) {
  useLayoutEffect(() => {
    if (!doc || host.readOnly || !kitLeases(host).available) return
    const execute = doc.execute.bind(doc)
    const mutations = doc.commands().then(commands => new Set(commands.filter(c => c.mutates).map(c => c.id)))
    doc.execute = async (command, params = {}, origin, agent) => {
      if (!(await mutations).has(command) || params.peek === true) return execute(command, params, origin, agent)
      const drop = await reserve(host, doc, command, params, info.current, agent)
      try { return await execute(command, params, origin, agent) } finally { await drop() }
    }
    return () => { doc.execute = execute }
  }, [doc, host, info])
}

/** Wait for all grants before beginning even a preview. Pointer events arriving meanwhile keep
 * their order. Cancelling while the host replies never starts the tool. */
export function leasedGesture(tool: KitTool, host: HostConnection, doc: KitEngine | null, info: () => PhotoInfo | null, action: (p: Parameters<KitTool['begin']>[0]) => Promise<[string, Params] | null>): KitTool {
  if (!doc || !kitLeases(host).available) return tool
  return { ...tool, begin(pointer, context) {
    let cancelled = false
    let gesture: ReturnType<KitTool['begin']>
    let release: Release | undefined
    let queue = action(pointer).then(async command => {
      if (cancelled) return
      if (command) release = await reserve(host, doc, command[0], command[1], info())
      if (cancelled) { await release?.(); return }
      gesture = tool.begin(pointer, context)
      if (!gesture) await release?.()
    }).catch(() => context.overlay.clear())
    return {
      move: (p, ctx) => { queue = queue.then(() => gesture?.move?.(p, ctx)) },
      end: (p, ctx) => { void queue.then(() => gesture?.end?.(p, ctx)).finally(() => gesture && release?.()) },
      cancel: ctx => { cancelled = true; void queue.then(() => gesture?.cancel?.(ctx)).finally(() => gesture && release?.()) },
    }
  } }
}

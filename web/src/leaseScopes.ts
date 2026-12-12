/**
 * Which leases a writing command takes while the document is co-edited (Kition platform rule M21;
 * `kit.json` `collaboration.leases`). The host compares scopes by equality only, so the hierarchy is
 * the editor's: a lease on a group asks for every member too.
 *
 * - `layer:<id>`: a layer's own fields; `surface:<id>`: a mask's, channel's or video frame's pixels;
 *   `object:<id>`: an effect, a note, a comp, a path, a pattern, a channel.
 * - `order:<container>:layers` / `order:<layer>:frames`: which layers a container holds and in what
 *   order (a new layer, a deleted one, a move); the layers' contents are not in it.
 * - `state:<image>:<part>`: one part of the image's document state (`Image.docState`, one register
 *   per part: slices, text styles, the work path, measurement, …) and `state:<image>:guides`.
 * - `*`: the whole image (canvas, mode, history, timeline).
 *
 * Every writing command takes at least one scope, or is one that needs none ([`scopesFor`] answers
 * `[]`: characters typed into a type layer, the quick mask, a new note, comp, path or pattern, the
 * application's presets). A writing command for which no scope can be named (no layer to act on) is
 * refused ([`scopesFor`] answers `null`), never run without a lease (L4).
 *
 * No SDK import here: the scene comes in as data, so the rules run in a unit test.
 */

export type Params = Record<string, unknown>
export type SceneLayer = { local: number; id: string; parent: string; group: boolean; text: string | null; mask: string | null; frames: string[]; styles: string[]; link: number | null }
export type SceneResource = { id: string; name?: string; key?: string; number?: number; surface?: string; position?: [number, number] }
export type PhotoScene = { root: string; layers: SceneLayer[]; lists: Record<string, SceneResource[]>; active: number | null; selected: number[]; frame: number }
/** What of the editor's state the rules read: the channel a pixel command paints. */
export type ScopeInfo = { channels?: { quickMask?: unknown; target: { kind: string; index?: number } } | null } | null
/** An agent's call: its saved editor state names the active and selected layers it acts on. */
export type ScopeAgent = { state: { state?: string | null }; set?: { on?: unknown; part?: { layer?: unknown } | null } | null }

export const order = (id: string, field: string) => 'order:' + id + ':' + field
export const layerScope = (id: string) => 'layer:' + id
export const surface = (id: string) => 'surface:' + id
export const object = (id: string) => 'object:' + id
export const state = (root: string, part: string) => 'state:' + root + ':' + part

/** A layer and what it holds: its effects, frames, mask and, for a group, every member. */
export function members(scene: PhotoScene, layer: SceneLayer): string[] {
  const scopes = [layerScope(layer.id), ...layer.styles.map(object), ...layer.frames.map(surface)]
  if (layer.mask) scopes.push(surface(layer.mask))
  if (layer.group) {
    scopes.push(order(layer.id, 'layers'))
    for (const child of scene.layers.filter(node => node.parent === layer.id)) scopes.push(...members(scene, child))
  }
  return scopes
}

/** Families that change the application's presets (brushes, swatches, tool presets), never the image. */
const APPLICATION = /^(brush\.|swatch\.|tool\.presets\.|file\.presets\.|edit\.presets\.)/

/** The part of `Image.docState` a command writes, beyond the layers it acts on. */
function statePart(command: string, p: Params): string | null {
  if (command === 'layer.layerStyle.globalLight') return 'globalLight'
  if (command.startsWith('count.')) return 'measurement'
  if (command.startsWith('slice.') || command === 'view.clearSlices' || command === 'view.lockSlices' || command === 'layer.newLayerBasedSlice') return 'slices'
  if (/^text\.(characterStyle|paragraphStyle)\.(new|duplicate|delete|rename|set|redefine)$/.test(command) || /^text\.(save|load)DefaultTypeStyles$/.test(command)) return 'textStyles'
  if (command.startsWith('path.clippingPath.')) return 'clippingPath'
  if (['select.toWorkPath', 'text.convertToWorkPath'].includes(command)) return 'workPath'
  if (command.startsWith('path.') && !['path.fill', 'path.stroke', 'path.toSelection'].includes(command) && (p.path == null || p.path === 'work')) return 'workPath'
  if (/^view\.(newGuide|moveGuide|deleteGuide|clearGuides|newGuideLayout|newGuidesFromShape|clearCanvasGuides|clearSelectedArtboardGuides)$/.test(command) || command === 'slice.fromGuides') return 'guides'
  return null
}

/** Comment commands on a thread: they hold `thread:<id>`. */
const THREAD_COMMANDS = new Set(['comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'])

/** The scope of a comment thread (kit.json `collaboration.leases` `thread:{objectId}`). */
export const thread = (id: string) => `thread:${id}`

/** Commands that insert a new layer at the active one (into it, when it is a group). */
const INSERTS = /^(text\.add|layer\.new(?!\.(groupFromLayers|artboardFromGroup|artboardFromLayers|frameFromLayers|layerFromBackground)$|LayerBasedSlice$)[.A-Z]|layer\.stampVisible$|shape\.(add|presets\.place)$|file\.(placeEmbedded|placeLinked|import\.videoFramesToLayers)$|gradient\.(fill\.add|presets\.apply)$|pattern\.presets\.apply$|layer\.videoLayers\.new|edit\.paste)/

/**
 * The scopes `command` takes with `params` in `scene`: `[]` when it needs none, `null` when it
 * writes but no scope can be named for it (refused, L4).
 */
export function scopesFor(scene: PhotoScene, command: string, p: Params, info: ScopeInfo, agent?: ScopeAgent): string[] | null {
  const saved = agent?.state.state ? JSON.parse(agent.state.state) : null
  // An agent's step names layers by their typed ids (`layer:<n>`, the number the editor's
  // commands take) in `ids` or `id`, and where a new or moved layer goes in `parent`/`before`.
  const typedId = typeof p.id === 'string' && LAYER_ID.test(p.id) ? p.id : null
  const supplied = [p.layer, p.layers, p.addTo, p.from, p.to, p.ids, typedId, agent?.set?.on, agent?.set?.part?.layer].flat(2).filter(v => v != null).map(sceneLocal)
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
  if (onlyText || p.target === 'quickMask' || APPLICATION.test(command)) return []
  // A thread's commands hold the thread (taken with the comment permission), never the image; a
  // new thread is new: no lease.
  // An agent names a thread `thread:<id>`; a comment it edits (`comment:<id>`) names no thread
  // the scene knows, so that edit takes none.
  if (command.startsWith('comment.')) {
    if (!THREAD_COMMANDS.has(command) || typeof p.id !== 'string' || p.id.startsWith('comment:')) return []
    return [thread(p.id.startsWith('thread:') ? p.id.slice('thread:'.length) : p.id)]
  }
  if (command.startsWith('timeline.') || ['layerComp.apply', 'layerComp.previous', 'layerComp.next', 'layerComp.restoreLastDocumentState', 'channel.merge', 'channel.split'].includes(command)) return ['*']
  if (/^(image\.(?!adjustments\.)|canvas\.|file\.(?!place|import\.videoFramesToLayers)|action\.|history\.|edit\.(undo|redo|assignProfile|convertToProfile)$)/.test(command)) return ['*']

  const part = statePart(command, p)
  const withPart = (scopes: string[] | null) => (part ? [...(scopes ?? []), state(scene.root, part)] : scopes)

  const list = command.startsWith('channel.') || command === 'select.saveSelection' ? 'channels'
    : command.startsWith('path.') && !['path.fill', 'path.stroke', 'path.toSelection', 'path.clippingPath.set', 'path.clippingPath.clear'].includes(command) ? 'paths'
    : command.startsWith('comp.') || command.startsWith('layerComp.') ? 'comps' : command.startsWith('pattern.') && command !== 'pattern.presets.apply' ? 'patterns' : null
  if (list) {
    const entries = scene.lists[list] ?? []
    if (/\.(new|add|create|import)/i.test(command) && list !== 'channels') return withPart([])
    const ref = p.channel ?? p.index ?? p.path ?? p.comp ?? p.pattern ?? p.id ?? (list === 'channels' && info?.channels?.target.kind === 'alpha' ? info.channels.target.index : undefined)
    // The work path is not in the list: a path command without `path` acts on it.
    if (list === 'paths' && (ref == null || ref === 'work')) return withPart([])
    const row = entries.find(r => r.id === ref || r.name === ref || r.number === ref || r.key === ref) ?? entries[Number(ref)]
    const affected = row ? [row] : entries
    const scopes = affected.flatMap(r => r.surface ? [object(r.id), surface(r.surface)] : [object(r.id)])
    if (/delete|move|reorder|new|duplicate|saveSelection/i.test(command)) scopes.push(order(scene.root, list))
    // An empty list has nothing to act on: refused, not run unleased.
    return withPart(nonEmpty(scopes))
  }
  if (part === 'guides' || part === 'clippingPath' || (part && /^(count\.|slice\.|view\.|text\.(characterStyle|paragraphStyle)\.(new|duplicate|delete|rename|set|redefine)$|text\.(save|load)DefaultTypeStyles$|layer\.layerStyle\.globalLight$|select\.toWorkPath$)/.test(command))) {
    return [state(scene.root, part)]
  }
  if (command === 'path.fill' || command === 'path.stroke') return primary ? [layerScope(primary.id)] : null
  const frameOrder = /duplicateFrame|deleteFrame|insertBlankFrame|newFrame|addFrame|moveFrame/i.test(command)
  if (frameOrder) return nonEmpty(layers.flatMap(l => [order(l.id, 'frames'), ...l.frames.map(surface)]))

  const acted = layers.length ? layers : primary ? [primary] : []
  // An agent's new layer goes into `parent`, or beside `before`, or to the top of the image: that
  // container's order. An agent's move takes the layers moved, the orders they leave and the one
  // they enter.
  if (command === 'layer.add' || command === 'layer.move') {
    const named = (v: unknown) => scene.layers.find(l => l.local === sceneLocal(v))
    const into = p.parent != null ? named(p.parent)?.id : p.before != null ? named(p.before)?.parent : scene.root
    if (into == null) return null
    const dest = order(into, 'layers')
    if (command === 'layer.add') return withPart([dest])
    return nonEmpty([...new Set([...layers.flatMap(l => [layerScope(l.id), order(l.parent, 'layers')]), dest])])
  }
  // A new layer goes into the active layer's container (into the active group itself): it takes
  // only that container's order, so people painting its other layers go on (L5).
  if (INSERTS.test(command) && p.addTo == null) {
    const at = primary
    const containers = new Set(at ? [at.parent, ...(at.group ? [at.id] : [])] : [scene.root])
    const scopes = [...containers].map(id => order(id, 'layers'))
    // Cutting to a new layer also clears the pixels it takes from the active layer.
    if (command === 'layer.new.layerViaCut' && at) scopes.push(layerScope(at.id))
    return withPart(scopes)
  }
  // Removing a layer takes it and all it holds, and its container's order.
  if (command === 'layer.delete' || command === 'layer.delete.hiddenLayers') {
    if (command === 'layer.delete.hiddenLayers') return containerMembers(scene, new Set(scene.layers.map(l => l.parent)))
    return nonEmpty(acted.flatMap(l => [order(l.parent, 'layers'), ...members(scene, l)]))
  }
  // A copy is a new layer next to its original: the container's order.
  if (command === 'layer.duplicate' || command === 'layer.new.layerViaCopy') return nonEmpty([...new Set(acted.map(l => order(l.parent, 'layers')))])
  // A move in the stack: the layers moved and the orders they leave and enter.
  if (/^(layer\.(arrange|moveTo)|arrange\.(bringForward|bringToFront|sendBackward|sendToBack|reverse))/.test(command)) {
    const scopes = acted.flatMap(l => [layerScope(l.id), order(l.parent, 'layers')])
    const dest = scene.layers.find(l => l.local === p.target)
    if (dest) scopes.push(order(p.position === 'into' ? dest.id : dest.parent, 'layers'))
    return nonEmpty(scopes)
  }
  // Grouping moves the layers into a new group in their container.
  if (/^(layer\.(groupLayers|new\.(groupFromLayers|artboardFromGroup|artboardFromLayers|frameFromLayers)$)|arrange\.group)/.test(command)) return nonEmpty(acted.flatMap(l => [layerScope(l.id), order(l.parent, 'layers')]))
  // Ungrouping moves a group's members out and removes it.
  if (/^(layer\.ungroupLayers|layer\.ungroup|arrange\.ungroup)/.test(command)) {
    return nonEmpty(acted.flatMap(l => [layerScope(l.id), order(l.parent, 'layers'), ...(l.group ? [order(l.id, 'layers'), ...scene.layers.filter(c => c.parent === l.id).map(c => layerScope(c.id))] : [])]))
  }
  // Merging and flattening rewrite and remove several layers of their container: all of it.
  if (/^(layer\.(merge|flatten|stampDown)|arrange\.merge)/.test(command)) {
    return containerMembers(scene, new Set(acted.length ? acted.map(l => l.parent) : [scene.root]))
  }

  const pixel = /^(paint\.|filter\.|image\.adjustments\.|edit\.(fill|clear|cut|stroke|delete|fade|smartFill|deleteAndFillSelection))/.test(command)
  if (pixel && p.target == null && info?.channels?.quickMask) return []
  const target = p.target as { channel?: number } | undefined
  const channel = target?.channel ?? (pixel && p.target == null && info?.channels?.target.kind === 'alpha' ? info.channels.target.index : undefined)
  if (channel != null && scene.lists.channels?.[channel]?.surface) return [surface(scene.lists.channels[channel].surface!)]
  if (pixel && !supplied.length && primary) layers = [primary]
  if (/translate|transform|nudge/i.test(command)) {
    const links = new Set(layers.map(l => l.link).filter(n => n != null))
    layers = scene.layers.filter(l => layers.includes(l) || links.has(l.link!))
  }
  return withPart(nonEmpty(layers.flatMap(l => {
    if (p.target === 'mask' || /layerMask\.(density|feather|invert|enabled|linked)|setMask/i.test(command)) return l.mask ? [surface(l.mask)] : [layerScope(l.id)]
    if (pixel && l.frames.length) return [surface(l.frames[Math.min(scene.frame, l.frames.length - 1)])]
    if (command.startsWith('layer.layerMask.') && l.mask) return [layerScope(l.id), surface(l.mask)]
    if (command.startsWith('layer.videoLayers.')) return [layerScope(l.id), ...l.frames.map(surface)]
    return l.group ? members(scene, l) : [layerScope(l.id)]
  })))
}

/** A layer's typed id as an agent writes it. */
const LAYER_ID = /^layer:\d+$/

/** The scene's number of a layer an agent names by its typed id; any other value as it is. */
function sceneLocal(v: unknown): unknown {
  return typeof v === 'string' && LAYER_ID.test(v) ? Number(v.slice('layer:'.length)) : v
}

function nonEmpty(scopes: string[]): string[] | null {
  return scopes.length ? scopes : null
}

/** Every container's order and every member of its layers. */
function containerMembers(scene: PhotoScene, containers: Set<string>): string[] {
  const scopes: string[] = []
  for (const id of containers) {
    scopes.push(order(id, 'layers'))
    for (const child of scene.layers.filter(l => l.parent === id)) scopes.push(...members(scene, child))
  }
  return scopes
}

/**
 * The scopes of other sessions' leases that stand for some of `scopes`: a lease on a group stands
 * for its members (a session asks for them in order and may hold only the group's so far), so a
 * request for a member is refused by the host with who holds the group.
 */
export function peerPrincipals(scene: PhotoScene, scopes: ReadonlySet<string>, peers: readonly string[]): string[] {
  const out: string[] = []
  for (const scope of peers) {
    const node = scene.layers.find(l => layerScope(l.id) === scope && l.group)
    if (node && members(scene, node).some(s => scopes.has(s))) out.push(scope)
  }
  return out
}

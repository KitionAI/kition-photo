// Leases of a co-edited image (leaseScopes.ts, leaseDispatch.ts): which scopes a command takes,
// that a writing command naming nothing is refused (L4), that a new or deleted layer leaves its
// siblings alone (L5), that a drag's release and a dialog's Apply confirm their leases first (L2),
// and that every refusal is told, `unavailable` included.
import test from 'node:test'
import assert from 'node:assert/strict'
import { editLeases, leasedEngine, leasedGesture, reserve } from './leaseDispatch.ts'
import { scopesFor } from './leaseScopes.ts'

const layer = (local, id, parent = 'image', extra = {}) => ({ local, id, parent, group: false, text: null, mask: null, frames: [], styles: [], link: null, ...extra })
const scene = (layers, active = layers[0]?.local ?? null) => ({ root: 'image', layers, lists: { channels: [], comps: [], paths: [], patterns: [] }, active, selected: [], frame: 0 })
const three = scene([layer(1, 'L1'), layer(2, 'L2'), layer(3, 'L3')], 2)

const me = { principalId: 'p2', name: 'Bob', self: true }
const alice = { principalId: 'p1', name: 'Alice', self: false }

/** A host's leases as `kitLeases` answers them, scripted: `refuse` maps a scope to a refusal. */
function host({ refuse = {}, available = true, others = [] } = {}) {
  const held = new Set()
  const calls = []
  const told = []
  const permissions = []
  const leases = {
    available,
    list: () => [...others, ...[...held].map(scope => ({ scope, holder: me }))],
    subscribe: () => () => undefined,
    heldByOther: scope => others.find(lease => lease.scope === scope || lease.scope === '*') ?? null,
    acquire: async (scope, options) => {
      calls.push(['acquire', scope])
      if (options?.permission) permissions.push([scope, options.permission])
      if (refuse[scope]) return refuse[scope]
      held.add(scope)
      return { granted: true, lease: { scope, holder: me } }
    },
    reconfirm: async (scope, options) => {
      calls.push(['reconfirm', scope])
      if (held.has(scope)) return { granted: true, lease: { scope, holder: me } }
      return refuse[scope] ?? leases.acquire(scope, options)
    },
    release: async scope => { calls.push(['release', scope]); held.delete(scope) },
  }
  const connection = {}
  const kit = { kitLeases: () => leases, refused: (_host, refusal, lost) => told.push([refusal.reason, refusal.holder?.name ?? null, lost]) }
  return { connection, kit, calls, told, held, leases, permissions }
}

const engine = (s) => ({ invoke: async name => { assert.equal(name, 'collaborationScene'); return JSON.stringify(s) } })

test('a part of the document state is its own scope', () => {
  assert.deepEqual(scopesFor(three, 'count.add', { x: 1, y: 2 }, null), ['state:image:measurement'])
  assert.deepEqual(scopesFor(three, 'text.characterStyle.new', { name: 'Body' }, null), ['state:image:textStyles'])
  assert.deepEqual(scopesFor(three, 'slice.new', {}, null), ['state:image:slices'])
  assert.deepEqual(scopesFor(three, 'view.newGuide', { position: 10 }, null), ['state:image:guides'])
  assert.deepEqual(scopesFor(three, 'layer.layerStyle.globalLight', { angle: 30 }, null), ['state:image:globalLight'])
  assert.deepEqual(scopesFor(three, 'path.clippingPath.set', { path: 0 }, null), ['state:image:clippingPath'])
  assert.deepEqual(scopesFor(three, 'layer.newLayerBasedSlice', {}, null), ['layer:L2', 'state:image:slices'])
})

test("an agent's step names layers and threads by typed ids: its leases are the same layers' and threads'", () => {
  const grouped = scene([layer(1, 'L1'), layer(2, 'G', 'image', { group: true }), layer(3, 'L3', 'G')], 1)
  assert.deepEqual(scopesFor(three, 'layer.set', { ids: ['layer:3'], opacity: 0.5 }, null), ['layer:L3'])
  assert.deepEqual(scopesFor(three, 'layer.setStyle', { id: 'layer:1', effects: [] }, null), ['layer:L1'])
  assert.deepEqual(scopesFor(grouped, 'layer.add', { kind: 'raster', parent: 'layer:2' }, null), ['order:G:layers'])
  assert.deepEqual(scopesFor(grouped, 'layer.add', { kind: 'raster', before: 'layer:3' }, null), ['order:G:layers'])
  assert.deepEqual(scopesFor(grouped, 'layer.add', { kind: 'raster' }, null), ['order:image:layers'])
  assert.deepEqual(scopesFor(grouped, 'layer.move', { ids: ['layer:1'], parent: 'layer:2' }, null), ['layer:L1', 'order:image:layers', 'order:G:layers'])
  assert.deepEqual(scopesFor(three, 'comment.reply', { id: 'thread:T1', body: 'Seen' }, null), ['thread:T1'])
  assert.deepEqual(scopesFor(three, 'comment.resolve', { id: 'thread:T1' }, null), ['thread:T1'])
})

test('a new layer takes only its container\'s order, a deleted one itself and that order (L5)', () => {
  assert.deepEqual(scopesFor(three, 'layer.new.layer', {}, null), ['order:image:layers'])
  assert.deepEqual(scopesFor(three, 'layer.delete', {}, null), ['order:image:layers', 'layer:L2'])
  assert.deepEqual(scopesFor(three, 'layer.duplicate', {}, null), ['order:image:layers'])
  assert.deepEqual(scopesFor(three, 'arrange.bringForward', {}, null), ['layer:L2', 'order:image:layers'])
  // Into the active group: the group's own order too.
  const grouped = scene([layer(1, 'G', 'image', { group: true }), layer(2, 'C', 'G')], 1)
  assert.deepEqual(scopesFor(grouped, 'layer.new.layer', {}, null), ['order:image:layers', 'order:G:layers'])
  // Merging rewrites the container: all of it.
  assert.deepEqual(scopesFor(three, 'layer.mergeDown', {}, null), ['order:image:layers', 'layer:L1', 'layer:L2', 'layer:L3'])
})

test("a comment thread's commands hold the thread and nothing of the image; a new thread holds nothing", () => {
  const three = scene([layer(1, 'L1'), layer(2, 'L2')], 2)
  for (const command of ['comment.reply', 'comment.resolve', 'comment.move', 'comment.delete']) {
    assert.deepEqual(scopesFor(three, command, { id: 'thread:T1', body: 'x' }, null), ['thread:T1'], command)
  }
  // A comment is held by its thread, which the engine names; one that no thread has is not written.
  const commented = { ...three, threads: { 'comment:C1': 'thread:T1' } }
  for (const command of ['comment.edit', 'comment.delete']) {
    assert.deepEqual(scopesFor(commented, command, { id: 'comment:C1', body: 'x' }, null), ['thread:T1'], command)
    assert.equal(scopesFor(commented, command, { id: 'comment:C2', body: 'x' }, null), null, command)
    assert.equal(scopesFor(three, command, { id: 'comment:C1', body: 'x' }, null), null, command)
  }
  assert.deepEqual(scopesFor(three, 'comment.add', { body: 'x', anchor: { point: { x: 1, y: 2 } } }, null), [])
})

test('a thread is taken with the comment permission, which a person who may only comment has', async () => {
  const h = host()
  const hold = await reserve(h.kit, h.connection, engine(three), 'comment.reply', { id: 'thread:T1', body: 'x' }, null)
  assert.deepEqual(hold.scopes, ['thread:T1'])
  assert.deepEqual(h.permissions, [['thread:T1', 'comment']])
  // One that expired is asked for again with it.
  h.held.clear()
  assert.equal(await hold.confirm(), true)
  assert.deepEqual(h.permissions.splice(1), [['thread:T1', 'comment']])
  await hold.release()
  // An edit of the image asks for no such permission.
  const edit = await reserve(h.kit, h.connection, engine(three), 'layer.setProps', { layer: 2, opacity: 0.5 }, null)
  assert.deepEqual(h.permissions, [['thread:T1', 'comment']])
  await edit.release()
})

test('a comment named by its own id takes the lease of its thread, on a page that may only comment too', async () => {
  const h = host()
  const ran = []
  const listed = JSON.stringify({ threads: [{ id: 'thread:T1', comments: [{ id: 'comment:C1' }] }] })
  const doc = {
    invoke: async () => assert.fail('a person who may only comment cannot ask for the image'),
    commands: async () => [{ id: 'comment.edit', mutates: true }, { id: 'layer.setProps', mutates: true }, { id: 'comment.list', mutates: false }],
    execute: async (command, params) => { ran.push([command, params, [...h.held]]); return command === 'comment.list' ? listed : '{}' },
  }
  const off = leasedEngine(h.kit, h.connection, doc, () => null, true)
  await doc.execute('comment.edit', { id: 'comment:C1', body: 'x' })
  assert.deepEqual(ran.at(-1), ['comment.edit', { id: 'comment:C1', body: 'x' }, ['thread:T1']])
  assert.deepEqual(h.permissions, [['thread:T1', 'comment']])
  assert.equal(h.held.size, 0)
  // One that no thread has is not written.
  await assert.rejects(doc.execute('comment.edit', { id: 'comment:C2', body: 'x' }))
  assert.equal(ran.at(-1)[0], 'comment.list')
  // Nothing else is leased there.
  await doc.execute('layer.setProps', { opacity: 1 })
  assert.deepEqual(ran.at(-1), ['layer.setProps', { opacity: 1 }, []])
  off()
})

test('a writing command naming nothing is refused, one that needs nothing takes nothing (L4)', async () => {
  const empty = scene([], null)
  assert.equal(scopesFor(empty, 'layer.setProps', { opacity: 0.5 }, null), null)
  assert.equal(scopesFor(empty, 'filter.blur.gaussianBlur', { radius: 2 }, null), null)
  assert.deepEqual(scopesFor(empty, 'comment.add', { body: 'x', anchor: { point: { x: 1, y: 2 } } }, null), [])
  assert.deepEqual(scopesFor(empty, 'swatch.add', {}, null), [])
  assert.deepEqual(scopesFor(empty, 'text.edit', { layer: 4, text: 'x' }, null), [])
  const h = host()
  await assert.rejects(reserve(h.kit, h.connection, engine(empty), 'layer.setProps', { opacity: 0.5 }, null), /names nothing/)
  assert.deepEqual(h.told, [['unscoped', null, false]])
  assert.deepEqual(h.calls, [], 'nothing asked, nothing written')
})

test('a refusal of one scope gives back the others and is told, `unavailable` included', async () => {
  const h = host({ refuse: { 'layer:L3': { granted: false, reason: 'unavailable', holder: null } } })
  await assert.rejects(reserve(h.kit, h.connection, engine(three), 'layer.mergeDown', {}, null), /cannot be reached/)
  assert.deepEqual(h.told, [['unavailable', null, false]])
  assert.deepEqual([...h.held], [], 'every scope taken was given back')
  const held = host({ refuse: { 'layer:L2': { granted: false, reason: 'held', holder: alice } } })
  await assert.rejects(reserve(held.kit, held.connection, engine(three), 'layer.setProps', { opacity: 0.5 }, null), /Alice is editing/)
  assert.deepEqual(held.told, [['held', 'Alice', false]])
})

test('a command reusing a scope a drag holds confirms it first (L2)', async () => {
  const h = host()
  const drag = await reserve(h.kit, h.connection, engine(three), 'layer.translate', {}, null)
  const command = await reserve(h.kit, h.connection, engine(three), 'layer.translate', { dx: 1 }, null)
  assert.ok(h.calls.some(([kind, scope]) => kind === 'reconfirm' && scope === 'layer:L2'))
  await command.release()
  assert.ok(h.held.has('layer:L2'), 'the drag still holds it')
  // The lease expired meanwhile and Alice holds it now: the next command is refused, and told.
  h.held.delete('layer:L2')
  h.leases.reconfirm = async () => ({ granted: false, reason: 'held', holder: alice })
  await assert.rejects(reserve(h.kit, h.connection, engine(three), 'layer.translate', { dx: 1 }, null))
  assert.deepEqual(h.told.at(-1), ['held', 'Alice', true])
  await drag.release()
})

test('what a caller states after the parameters reaches the engine under leases', async () => {
  const h = host()
  const ran = []
  const doc = {
    ...engine(three),
    commands: async () => [{ id: 'layer.setProps', mutates: true }, { id: 'layer.list', mutates: false }],
    execute: async (...call) => { ran.push([call, [...h.held]]); return '{}' },
  }
  const off = leasedEngine(h.kit, h.connection, doc, () => null)
  const system = { kind: 'system', principal: 'kdm', label: 'emailsync' }
  const agent = { state: { state: null }, set: null }
  // A host's step in the form the tools list: without its fifth argument the engine read the typed
  // id as the editor's own form.
  const step = { ids: ['layer:3'], opacity: 0.5 }
  await doc.execute('layer.setProps', step, system, undefined, true)
  await doc.execute('layer.setProps', step, system, agent)
  await doc.execute('layer.list', {}, system, undefined, true)
  await doc.execute('layer.list')
  assert.deepEqual(ran, [
    [['layer.setProps', step, system, undefined, true], ['layer:L3']],
    [['layer.setProps', step, system, agent], ['layer:L3']],
    [['layer.list', {}, system, undefined, true], []],
    [['layer.list', {}], []],
  ])
  assert.equal(h.held.size, 0, 'each step gave its lease back')
  off()
  await doc.execute('layer.setProps', { opacity: 1 })
  assert.deepEqual(ran.at(-1), [['layer.setProps', { opacity: 1 }], []], 'off: no lease')
})

test('a drag whose lease was lost is cancelled at its release, nothing written (L2)', async () => {
  const h = host()
  const events = []
  const tool = { begin: () => ({ move: () => events.push('move'), end: () => events.push('end'), cancel: () => events.push('cancel') }) }
  const context = { overlay: { clear: () => events.push('clear') } }
  const guarded = leasedGesture(h.kit, tool, h.connection, engine(three), () => null, async () => ['layer.translate', {}])
  const gesture = guarded.begin({}, context)
  gesture.move({}, context)
  await new Promise(resolve => setTimeout(resolve, 0))
  assert.ok(h.held.has('layer:L2'))
  h.held.delete('layer:L2')
  h.leases.reconfirm = async () => ({ granted: false, reason: 'unavailable', holder: null })
  gesture.end({}, context)
  await new Promise(resolve => setTimeout(resolve, 0))
  await new Promise(resolve => setTimeout(resolve, 0))
  assert.deepEqual(events, ['move', 'cancel'], 'the release never reached the tool')
  assert.deepEqual(h.told, [['unavailable', null, true]])

  const kept = host()
  const done = []
  const second = leasedGesture(kept.kit, { begin: () => ({ end: () => done.push('end'), cancel: () => done.push('cancel') }) }, kept.connection, engine(three), () => null, async () => ['layer.translate', {}])
  const press = second.begin({}, context)
  await new Promise(resolve => setTimeout(resolve, 0))
  press.end({}, context)
  await new Promise(resolve => setTimeout(resolve, 0))
  await new Promise(resolve => setTimeout(resolve, 0))
  assert.deepEqual(done, ['end'], 'still held: the release writes')
  assert.equal(kept.held.size, 0, 'and gives the lease back')
})

test('a dialog\'s previews hold their leases until Apply, which confirms them (L2)', async () => {
  const h = host()
  const edit = editLeases(h.kit, h.connection, engine(three), () => null)
  await edit.hold('filter.blur.gaussianBlur', { radius: 2 })
  await edit.hold('filter.blur.gaussianBlur', { radius: 3 })
  assert.equal(h.calls.filter(([kind]) => kind === 'acquire').length, 1, 'one grant for the series of previews')
  assert.equal(await edit.confirm(), true)
  h.held.delete('layer:L2')
  h.leases.reconfirm = async () => ({ granted: false, reason: 'held', holder: alice })
  assert.equal(await edit.confirm(), false)
  assert.deepEqual(h.told, [['held', 'Alice', true]])
  await edit.close()
})

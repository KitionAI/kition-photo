import { test } from 'node:test'
import assert from 'node:assert/strict'
import { groupOpen, groupTaken, gradientGroups, nameTaken, parseGradients, patternGroups, presetLabel, rebuildSteps, toggleGroup, validPresetView } from './library.ts'

const ramp = (name) => ({ name, stops: [[0, 'foreground'], [1, 'background']], opacityStops: [] })

test("a library's groups take the key their commands name a preset by", () => {
  assert.deepEqual(gradientGroups({ groups: [{ name: 'Basics', presets: [ramp('A')] }], current: null }), [{ name: 'Basics', items: [{ key: 'A', name: 'A' }] }])
  assert.deepEqual(patternGroups({ groups: [{ name: 'Mine', patterns: [{ id: 'p1', name: 'Dots', width: 8, height: 8 }] }], current: 'p1' }), [{ name: 'Mine', items: [{ key: 'p1', name: 'Dots' }] }])
  assert.deepEqual([gradientGroups(null), patternGroups(null)], [[], []])
})

test('the first group is open and the others closed until one is pressed', () => {
  const view = { size: 40, toggled: [] }
  assert.deepEqual([groupOpen(view, 0, 'Basics'), groupOpen(view, 1, 'Blues')], [true, false])
  const both = toggleGroup(toggleGroup(view, 'Basics'), 'Blues')
  assert.deepEqual([groupOpen(both, 0, 'Basics'), groupOpen(both, 1, 'Blues')], [false, true])
  assert.deepEqual(toggleGroup(both, 'Basics').toggled, ['Blues'])
})

test('a stored view keeps the pictures within their sizes and drops what is not one', () => {
  assert.deepEqual(validPresetView({ size: 500, toggled: ['Blues', 3] }), { size: 96, toggled: ['Blues'] })
  assert.deepEqual(validPresetView({ size: 1, toggled: [] }), { size: 24, toggled: [] })
  for (const raw of [null, 'x', {}, { size: '40', toggled: [] }, { size: 40 }]) assert.equal(validPresetView(raw), undefined)
})

test('a name is taken by another preset or group, never by its own', () => {
  const groups = gradientGroups({ groups: [{ name: 'Basics', presets: [ramp('A'), ramp('B')] }, { name: 'Blues', presets: [] }], current: null })
  assert.deepEqual([nameTaken(groups, 'A', 'B'), nameTaken(groups, 'A', 'A'), nameTaken(groups, 'A', 'C')], [true, false, false])
  assert.deepEqual([groupTaken(groups, 'Basics', 'Blues'), groupTaken(groups, 'Basics', 'Basics')], [true, false])
})

test('a numbered built-in name is shown translated with its number', () => {
  const zh = (english) => ({ Blue: '蓝色', Bricks: '砖块' })[english] ?? english
  assert.deepEqual(['Blue 01', 'Bricks', 'Mine 7', 'Black, White'].map((name) => presetLabel(name, zh)), ['蓝色 01', '砖块', 'Mine 7', 'Black, White'])
})

test('a stored gradient library is read back whole or not at all', () => {
  const groups = [{ name: 'Basics', presets: [ramp('A')] }, { name: 'Empty', presets: [] }]
  assert.deepEqual(parseGradients(JSON.stringify(groups)), groups)
  for (const raw of ['', '{}', '[{"name":"x"}]', '[{"name":"x","presets":[{"name":"a","stops":[],"opacityStops":[]}]}]']) assert.equal(parseGradients(raw), null, raw)
})

test('one library becomes another: what they begin with alike stays, the rest is made again in order', () => {
  const basics = { name: 'Basics', presets: [ramp('A')] }
  const blues = { name: 'Blues', presets: [ramp('B')] }
  const mine = { name: 'Mine', presets: [ramp('C')] }
  assert.deepEqual(rebuildSteps([basics, blues], [basics, blues]), [])
  assert.deepEqual(rebuildSteps([basics, blues], [basics, mine]), [
    ['gradient.presets.edit', { action: 'deleteGroup', group: 'Blues' }],
    ['gradient.presets.edit', { action: 'newGroup', name: 'Mine' }],
    ['gradient.presets.new', { group: 'Mine', ...ramp('C') }],
  ])
  assert.deepEqual(rebuildSteps([basics], []), [['gradient.presets.edit', { action: 'deleteGroup', group: 'Basics' }]])
})

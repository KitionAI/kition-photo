import type { EngineGradient } from '../gradient/gradient.ts'

/**
 * The preset libraries the Gradients and Patterns panels show, as `gradient.presets.list` and
 * `pattern.presets.list` read them, and what the panels do with them. Pure, so `node --test`
 * checks it.
 */

export type GradientPreset = { name: string } & Pick<EngineGradient, 'stops' | 'opacityStops'>
export type GradientGroup = { name: string; presets: GradientPreset[] }
export type GradientLibrary = { groups: GradientGroup[]; current: Partial<GradientPreset> | null }

export type PatternPreset = { id: string; name: string; width: number; height: number }
export type PatternLibrary = { groups: { name: string; patterns: PatternPreset[] }[]; current: string | null }

/** A library as the panel draws it: every preset by the key its commands take. */
export type PresetItem = { key: string; name: string }
export type PresetGroup = { name: string; items: PresetItem[] }

export const gradientGroups = (library: GradientLibrary | null): PresetGroup[] =>
  (library?.groups ?? []).map((group) => ({ name: group.name, items: group.presets.map(({ name }) => ({ key: name, name })) }))

export const patternGroups = (library: PatternLibrary | null): PresetGroup[] =>
  (library?.groups ?? []).map((group) => ({ name: group.name, items: group.patterns.map(({ id, name }) => ({ key: id, name })) }))

/** A preset's name as it is shown: a built-in one in the person's language, its number (`Blue 01`) kept. */
export function presetLabel(name: string, phrase: (english: string) => string): string {
  const numbered = /^(.+) (\d\d)$/.exec(name)
  return numbered ? `${phrase(numbered[1])} ${numbered[2]}` : phrase(name)
}

/** The smallest a preset is drawn (CSS px): at that size the panel is a list with names. */
export const PRESET_SIZE = { min: 24, max: 96, initial: 40 }
export const isList = (size: number) => size <= PRESET_SIZE.min

/** How one preset panel is set: how large its pictures are, and the groups opened or closed by hand. */
export type PresetView = { size: number; toggled: string[] }
export const DEFAULT_PRESET_VIEW: PresetView = { size: PRESET_SIZE.initial, toggled: [] }

export function validPresetView(raw: unknown): PresetView | undefined {
  if (!raw || typeof raw !== 'object') return undefined
  const { size, toggled } = raw as Partial<PresetView>
  if (typeof size !== 'number' || !Number.isFinite(size) || !Array.isArray(toggled)) return undefined
  return { size: Math.round(Math.min(PRESET_SIZE.max, Math.max(PRESET_SIZE.min, size))), toggled: toggled.filter((name): name is string => typeof name === 'string') }
}

/** Whether the `index`-th group is open: the first one until it is closed by hand, the others once opened. */
export const groupOpen = (view: PresetView, index: number, name: string) => (index === 0) !== view.toggled.includes(name)

export const toggleGroup = (view: PresetView, name: string): PresetView => ({
  ...view,
  toggled: view.toggled.includes(name) ? view.toggled.filter((other) => other !== name) : [...view.toggled, name],
})

/** Whether another preset than `key` is called `name` already (a preset is named once in its library). */
export const nameTaken = (groups: readonly PresetGroup[], key: string, name: string) => groups.some((group) => group.items.some((item) => item.key !== key && item.name === name))
export const groupTaken = (groups: readonly PresetGroup[], from: string, name: string) => groups.some((group) => group.name !== from && group.name === name)

/** A stored gradient library (its groups, as JSON), or null when it is not one. */
export function parseGradients(raw: string): GradientGroup[] | null {
  try {
    const groups: unknown = JSON.parse(raw)
    if (!Array.isArray(groups)) return null
    const whole = groups.every(
      (group) =>
        typeof group?.name === 'string' &&
        Array.isArray(group.presets) &&
        group.presets.every((preset: Partial<GradientPreset> | null) => typeof preset?.name === 'string' && Array.isArray(preset.stops) && preset.stops.length >= 2 && Array.isArray(preset.opacityStops)),
    )
    return whole ? (groups as GradientGroup[]) : null
  } catch {
    return null
  }
}

type Step = [command: string, params: Record<string, unknown>]

/**
 * The commands that turn the library `from` into `to`: the groups they begin with alike stay, the
 * rest are deleted and made again in `to`'s order.
 */
export function rebuildSteps(from: readonly GradientGroup[], to: readonly GradientGroup[]): Step[] {
  let same = 0
  while (same < from.length && same < to.length && JSON.stringify(from[same]) === JSON.stringify(to[same])) same += 1
  return [
    ...from.slice(same).map((group): Step => ['gradient.presets.edit', { action: 'deleteGroup', group: group.name }]),
    ...to.slice(same).flatMap((group): Step[] => [
      ['gradient.presets.edit', { action: 'newGroup', name: group.name }],
      ...group.presets.map((preset): Step => ['gradient.presets.new', { name: preset.name, group: group.name, stops: preset.stops, opacityStops: preset.opacityStops }]),
    ]),
  ]
}

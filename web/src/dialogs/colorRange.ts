import { storedRatio } from '../percent.ts'

/**
 * Select › Color Range's values and what they ask the engine for (`select.colorRange`). Pure, so
 * `node --test` checks it.
 */

/** What can be selected: colours sampled from the picture, a hue family, a part of the tonal scale, or what the proof setup cannot print. */
export const COLOR_RANGES = [
  ['sampledColors', 'Sampled Colors'],
  ['reds', 'Reds'],
  ['yellows', 'Yellows'],
  ['greens', 'Greens'],
  ['cyans', 'Cyans'],
  ['blues', 'Blues'],
  ['magentas', 'Magentas'],
  ['highlights', 'Highlights'],
  ['midtones', 'Midtones'],
  ['shadows', 'Shadows'],
  ['outOfGamut', 'Out Of Gamut'],
] as const
export type ColorRangeSelect = (typeof COLOR_RANGES)[number][0]

/** The three eyedroppers: take one colour, add to the sample, take away from it. */
export type Dropper = 'sample' | 'add' | 'subtract'
/** A sampled point (document pixels), in the order they were picked. */
export type Sample = { at: [number, number]; subtract: boolean }

export type ColorRange = {
  select: ColorRangeSelect
  /** How far a colour may be from the sampled ones (0 to 200). */
  fuzziness: number
  /** The falloff at the ends of a tonal range, in percent of the scale. */
  toneFuzziness: number
  localized: boolean
  /** How far from a sample a colour is still taken, in percent of the picture's longer side. */
  range: number
  shadowsLevel: number
  highlightsLevel: number
  midtones: [number, number]
  invert: boolean
  samples: readonly Sample[]
}

export const colorRangeInitial = (): ColorRange => ({
  select: 'sampledColors',
  fuzziness: 40,
  toneFuzziness: 20,
  localized: false,
  range: 100,
  shadowsLevel: 65,
  highlightsLevel: 190,
  midtones: [105, 150],
  invert: false,
  samples: [],
})

export const isTonal = (select: ColorRangeSelect) => select === 'highlights' || select === 'midtones' || select === 'shadows'

/** `select.colorRange`'s parameters: only what the chosen Select uses. Without a sample the engine takes the foreground colour. */
export function colorRangeParams(state: ColorRange): Record<string, unknown> {
  const params: Record<string, unknown> = { select: state.select, invert: state.invert }
  if (state.select === 'sampledColors') {
    params.fuzziness = state.fuzziness
    const points = state.samples.filter((sample) => !sample.subtract).map((sample) => sample.at)
    const subtractPoints = state.samples.filter((sample) => sample.subtract).map((sample) => sample.at)
    if (points.length) params.points = points
    if (subtractPoints.length) {
      params.subtractPoints = subtractPoints
      params.order = state.samples.map((sample) => (sample.subtract ? 'subtract' : 'add'))
    }
    // Clusters are around the picked points: until there is one it is the plain range of colours.
    if (state.localized && points.length) Object.assign(params, { localized: true, range: state.range })
  } else if (isTonal(state.select)) {
    params.fuzziness = storedRatio(state.toneFuzziness)
    const [low, high] = state.midtones
    params.tonalRange = state.select === 'shadows' ? state.shadowsLevel : state.select === 'highlights' ? state.highlightsLevel : [Math.min(low, high), Math.max(low, high)]
  }
  return params
}

/** The eyedropper a press uses: Shift adds and Alt subtracts, whichever is chosen. */
export const dropperOf = (chosen: Dropper, keys: { shiftKey: boolean; altKey: boolean }): Dropper => (keys.shiftKey ? 'add' : keys.altKey ? 'subtract' : chosen)

/** The values after a pick at `at`: the plain eyedropper starts the sample again. */
export function withSample(state: ColorRange, at: [number, number], dropper: Dropper): ColorRange {
  const sample: Sample = { at, subtract: dropper === 'subtract' }
  return { ...state, samples: dropper === 'sample' ? [sample] : [...state.samples, sample] }
}

/** How the selection shows on the canvas while the dialog is open, besides its marching ants. */
export const MATTES = [
  ['none', 'None'],
  ['grayscale', 'Grayscale'],
  ['blackMatte', 'Black Matte'],
  ['whiteMatte', 'White Matte'],
  ['quickMask', 'Quick Mask'],
] as const
export type Matte = (typeof MATTES)[number][0]

/** What covers a point selected by `coverage` (0 to 255), as [red, green, blue, alpha]: the unselected part is covered, in grayscale all of it. */
export function mattePixel(matte: Matte, coverage: number): [number, number, number, number] {
  const rest = 255 - coverage
  if (matte === 'grayscale') return [coverage, coverage, coverage, 255]
  if (matte === 'blackMatte') return [0, 0, 0, rest]
  if (matte === 'whiteMatte') return [255, 255, 255, rest]
  if (matte === 'quickMask') return [255, 0, 0, Math.round(rest / 2)]
  return [0, 0, 0, 0]
}

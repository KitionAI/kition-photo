/**
 * Amounts as a person sees and types them, and as the engine stores them.
 *
 * The rule: the engine stores, takes and reads every amount that is a share of a whole (an
 * opacity, a layer effect's spread, choke, noise, range, scale and depth, a gradient's opacity
 * stops) as a ratio, 1 is 100%; a signed adjustment amount is -1 to 1. A person sees and types
 * percentages. The editor turns one into the other here, at its fields, and nowhere else.
 */

/** The percentage a field shows for a stored ratio (to two decimals, so 0.333 shows 33.3). */
export function shownPercent(ratio: number): number {
  return Math.round(ratio * 10000) / 100
}

/** The stored ratio for a percentage a person typed. */
export function storedRatio(percent: number): number {
  return Math.round(percent * 100) / 10000
}

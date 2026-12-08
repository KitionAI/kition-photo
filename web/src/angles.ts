/**
 * Angles as a person sees and types them, and as the engine stores them.
 *
 * The rule: the engine stores, takes and reads every angle in degrees turning from x+ toward y+
 * (clockwise on the screen, whose y axis points down). A light's direction, a gradient's or a
 * pattern's angle, a filter's direction and a brush tip's angle are shown and typed the customary
 * way, counter-clockwise positive, so the default drop shadow's light reads 120°. The editor turns
 * one into the other here, at its fields, and nowhere else. A free transform's and a crop's
 * rotation are shown clockwise, as stored, and do not pass through here.
 */

/** The angle a field shows for a stored angle (and the stored angle for one a person typed: the same map both ways). */
export function shownAngle(stored: number): number {
  return stored === 0 ? 0 : -stored
}

/** The stored angle for an angle a person typed. */
export const storedAngle = shownAngle

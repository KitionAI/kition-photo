/**
 * Colours between the editor and the engine. The editor's fields hold `#rrggbb`; the engine takes
 * and reads only the shared `kdm.Color` object (`{"rgb": "#RRGGBB"}`, `alpha` when translucent,
 * `rgbFloat`, `gray`, `cmyk`, `lab`). Every colour a command takes goes through `toEngine`, every
 * colour a readout gives through `hexOf`.
 */

export type EngineColor = { rgb?: string; rgbFloat?: number[]; gray?: number; cmyk?: number[]; lab?: number[]; alpha?: number; [other: string]: unknown }

/** The colour object a command takes for `#rrggbb` (or `#rrggbbaa`). */
export function toEngine(hex: string): EngineColor {
  const value = /^#?([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(hex.trim())
  if (!value) return { rgb: '#000000' }
  const rgb = `#${value[1].toUpperCase()}`
  return value[2] ? { rgb, alpha: Math.round((parseInt(value[2], 16) / 255) * 10000) / 10000 } : { rgb }
}

const byte = (channel: number) => Math.round(Math.min(1, Math.max(0, channel)) * 255).toString(16).padStart(2, '0')

/** sRGB 0 to 1 of a CIE L*a*b* (D50) colour, for showing it (the engine's colour management is exact; this is near). */
function labToRgb([l, a, b]: number[]): number[] {
  const f = (t: number) => (t > 6 / 29 ? t ** 3 : 3 * (6 / 29) ** 2 * (t - 4 / 29))
  const fy = (l + 16) / 116
  const [x, y, z] = [0.96422 * f(fy + a / 500), f(fy), 0.82521 * f(fy - b / 200)]
  const linear = [3.1338561 * x - 1.6168667 * y - 0.4906146 * z, -0.9787684 * x + 1.9161415 * y + 0.033454 * z, 0.0719453 * x - 0.2289914 * y + 1.4052427 * z]
  return linear.map((v) => (v <= 0.0031308 ? 12.92 * v : 1.055 * Math.max(0, v) ** (1 / 2.4) - 0.055))
}

/** `#rrggbb` for a colour a readout gives (its RGB; another model's nearest), or null for anything else. */
export function hexOf(value: unknown): string | null {
  if (!value || typeof value !== 'object') return null
  const color = value as EngineColor
  if (typeof color.rgb === 'string' && /^#[0-9a-f]{6}$/i.test(color.rgb)) return color.rgb.toLowerCase()
  if (Array.isArray(color.rgbFloat) && color.rgbFloat.length === 3) return `#${color.rgbFloat.map((channel) => byte(Number(channel))).join('')}`
  if (typeof color.gray === 'number') return `#${byte(color.gray).repeat(3)}`
  if (Array.isArray(color.cmyk) && color.cmyk.length === 4) {
    const [c, m, y, k] = color.cmyk.map(Number)
    return `#${[c, m, y].map((ink) => byte((1 - ink) * (1 - k))).join('')}`
  }
  if (Array.isArray(color.lab) && color.lab.length === 3) return `#${labToRgb(color.lab.map(Number)).map(byte).join('')}`
  return null
}

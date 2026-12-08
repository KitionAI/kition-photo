/**
 * Colours between the editor and the engine. The editor's fields hold `#rrggbb`; the engine takes
 * and reads only the shared `kdm.Color` object (`{"rgb": "#RRGGBB"}`, `alpha` when translucent,
 * `rgbFloat`, `gray`, `cmyk`, `lab`). Every colour a command takes goes through `toEngine`, every
 * colour a readout gives through `hexOf`.
 */

export type EngineColor = { rgb?: string; rgbFloat?: number[]; gray?: number; alpha?: number; [other: string]: unknown }

/** The colour object a command takes for `#rrggbb` (or `#rrggbbaa`). */
export function toEngine(hex: string): EngineColor {
  const value = /^#?([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(hex.trim())
  if (!value) return { rgb: '#000000' }
  const rgb = `#${value[1].toUpperCase()}`
  return value[2] ? { rgb, alpha: Math.round((parseInt(value[2], 16) / 255) * 10000) / 10000 } : { rgb }
}

const byte = (channel: number) => Math.round(Math.min(1, Math.max(0, channel)) * 255).toString(16).padStart(2, '0')

/** `#rrggbb` for a colour a readout gives (its RGB; another model's nearest), or null for anything else. */
export function hexOf(value: unknown): string | null {
  if (!value || typeof value !== 'object') return null
  const color = value as EngineColor
  if (typeof color.rgb === 'string' && /^#[0-9a-f]{6}$/i.test(color.rgb)) return color.rgb.toLowerCase()
  if (Array.isArray(color.rgbFloat) && color.rgbFloat.length === 3) return `#${color.rgbFloat.map((channel) => byte(Number(channel))).join('')}`
  if (typeof color.gray === 'number') return `#${byte(color.gray).repeat(3)}`
  return null
}

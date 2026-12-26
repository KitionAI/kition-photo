import type { PhotoInfo, PhotoLayer } from './photo'

/**
 * Layer names in the person's language. The engine names a layer it makes in English ("Color Fill
 * 1"), as an agent's layers are; the editor passes the command the name in the person's language
 * instead. The Background keeps its stored name, which other programs know it by, and is only
 * shown translated.
 */

type Phrase = (english: string) => string

/** Each kind of adjustment, by the word its button and its new layer have. */
export const ADJUSTMENT_NAMES = {
  brightnessContrast: 'Brightness/Contrast',
  levels: 'Levels',
  curves: 'Curves',
  exposure: 'Exposure',
  vibrance: 'Vibrance',
  hueSaturation: 'Hue/Saturation',
  colorBalance: 'Color Balance',
  blackWhite: 'Black & White',
  photoFilter: 'Photo Filter',
  channelMixer: 'Channel Mixer',
  invert: 'Invert',
  posterize: 'Posterize',
  threshold: 'Threshold',
  gradientMap: 'Gradient Map',
  selectiveColor: 'Selective Color',
  colorLookup: 'Color Lookup',
} as const

/** What the engine calls a shape of each `kind` `shape.add` takes. */
const SHAPE_NAMES: Readonly<Record<string, string>> = {
  rectangle: 'Rectangle',
  roundedRectangle: 'Rounded Rectangle',
  ellipse: 'Ellipse',
  polygon: 'Polygon',
  star: 'Star',
  line: 'Line',
  path: 'Shape',
}

/** The word the engine numbers for the layer each command makes. */
const NEW_LAYER_NAMES: Readonly<Record<string, string>> = {
  'layer.new.layer': 'Layer',
  'layer.new.layerViaCut': 'Layer',
  'layer.stampVisible': 'Layer',
  'edit.paste': 'Layer',
  'edit.pasteSpecial.pasteInPlace': 'Layer',
  'edit.pasteSpecial.pasteInto': 'Layer',
  'edit.pasteSpecial.pasteOutside': 'Layer',
  'layer.new.group': 'Group',
  'layer.new.groupFromLayers': 'Group',
  'layer.groupLayers': 'Group',
  'layer.newFillLayer.solidColor': 'Color Fill',
  'layer.newFillLayer.gradient': 'Gradient Fill',
  'gradient.fill.add': 'Gradient Fill',
  'gradient.presets.apply': 'Gradient Fill',
  'layer.newFillLayer.pattern': 'Pattern Fill',
  'pattern.presets.apply': 'Pattern Fill',
  ...Object.fromEntries(Object.entries(ADJUSTMENT_NAMES).map(([kind, name]) => [`layer.newAdjustmentLayer.${kind}`, name])),
}

/** What a copy of a layer is called. */
const COPY_NAME = '{name} copy'

const COPIES = new Set(['layer.duplicate', 'layer.new.layerViaCopy'])

const literally = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, String.raw`\$&`)

/** The one layer `command` copies; null for several, which the engine names each after its own. */
function copied(params: Readonly<Record<string, unknown>>, info: PhotoInfo): PhotoLayer | null {
  if (params.layer == null && info.layers.filter((layer) => layer.selected).length > 1) return null
  return info.layers.find((layer) => layer.id === (params.layer ?? info.activeLayer)) ?? null
}

/** Names the layers a person's commands make. `info` is the document as the engine last told it. */
export class LayerNames {
  /** Names given to commands still running, which `info` does not have yet. */
  private readonly given = new Set<string>()
  private readonly phrase: Phrase

  constructor(phrase: Phrase) {
    this.phrase = phrase
  }

  /** Whether `command` makes a layer the editor may name; the others need no `info`. */
  names(command: string): boolean {
    return command in NEW_LAYER_NAMES || command === 'shape.add' || COPIES.has(command)
  }

  /**
   * The name to pass `command` for the layer it makes, held until [`release`]; null where the
   * engine names it: a name is given already, or the word has no translation.
   */
  take(command: string, params: Readonly<Record<string, unknown>>, info: PhotoInfo): string | null {
    if (params.name != null) return null
    const name = COPIES.has(command) && !(command === 'layer.new.layerViaCopy' && info.hasSelection) ? this.copyName(params, info) : this.numbered(command, params, info)
    if (name !== null) this.given.add(name)
    return name
  }

  release(name: string): void {
    this.given.delete(name)
  }

  private numbered(command: string, params: Readonly<Record<string, unknown>>, info: PhotoInfo): string | null {
    const english = command === 'shape.add' ? SHAPE_NAMES[String(params.kind)] : (NEW_LAYER_NAMES[command] ?? 'Layer')
    if (english === undefined) return null
    const word = this.phrase(english)
    return word === english ? null : this.free((n) => `${word} ${n}`, info)
  }

  /** "Layer 1 copy", then "Layer 1 copy 2", in the person's words; a copy of a copy is numbered from the first one's name. */
  private copyName(params: Readonly<Record<string, unknown>>, info: PhotoInfo): string | null {
    const copy = this.phrase(COPY_NAME)
    const layer = copied(params, info)
    if (copy === COPY_NAME || !layer) return null
    const shown = shownName(layer, this.phrase)
    const root = [COPY_NAME, copy].reduce((name, pattern) => {
      const [before, after] = pattern.split('{name}').map(literally)
      return new RegExp(`^${before}(.+)${after}(?: \\d+)?$`, 's').exec(name)?.[1] ?? name
    }, shown)
    const first = copy.replace('{name}', () => root)
    return this.free((n) => (n === 1 ? first : `${first} ${n}`), info)
  }

  private free(name: (n: number) => string, info: PhotoInfo): string {
    const taken = new Set([...this.given, ...info.layers.map((layer) => layer.name)])
    let n = 1
    while (taken.has(name(n))) n += 1
    return name(n)
  }
}

/** The Background made an ordinary layer, and the one layer of an opened image with transparency: the engine's name for them. */
const LAYER_ZERO = 'Layer 0'

/** A layer's name as the editor shows it: the names every image has are in the person's language, the stored ones unchanged. */
export function shownName(layer: Pick<PhotoLayer, 'name' | 'background'>, phrase: Phrase): string {
  if (layer.background) return phrase('Background')
  return layer.name === LAYER_ZERO ? `${phrase('Layer')} 0` : layer.name
}

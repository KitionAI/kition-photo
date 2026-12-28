import type { KitEngineInfo, RasterRect } from '@kition/base/editor'
import { EFFECT_LABELS, isEffectKind } from './dialogs/layerStyle.ts'
import { hexOf } from './engineColor.ts'
import type { Loss } from './io/lossNotice.ts'

/** The command that gives a solid colour fill layer another colour. */
export const SOLID_COLOR = 'layer.fill.setSolidColor'

/** A layer's locks (Layers panel Lock buttons). */
export type PhotoLocks = { transparentPixels: boolean; pixels: boolean; position: boolean; artboard: boolean; all: boolean }

/** One of a layer's effects (layer styles), as the Layers panel lists them under it. */
export type PhotoEffect = { kind: string; key: string; enabled: boolean }

/**
 * A layer as the editor lists it, top of the stack first and each group right above its contents;
 * `background` is the document's Background layer (the bottom pixel layer named Background, its
 * position and transparency locked), `folded` that a group above it is closed (the Layers panel
 * leaves it out).
 */
export type PhotoLayer = {
  id: number | undefined
  name: string
  kind: string
  visible: boolean
  opacity?: number
  fill?: number
  blend?: string
  selected: boolean
  depth: number
  background: boolean
  locks: PhotoLocks
  clipped: boolean
  hasMask: boolean
  /** Whether the layer mask applies, and whether it moves with the layer (meaningless without a mask). */
  maskEnabled: boolean
  maskLinked: boolean
  /** The layer mask's Density (0 to 100 %) and Feather (px), Properties › Masks; 100 and 0 without a mask. */
  maskDensity: number
  maskFeather: number
  linked: boolean
  /** A group's disclosure; undefined for other layers. */
  expanded?: boolean
  folded: boolean
  effects: { enabled: boolean; items: PhotoEffect[] } | null
  /** The layer's content bounds [x, y, width, height] in document pixels (smart guides snap to them), when the engine gives them. */
  bounds?: [number, number, number, number] | null
  /** An adjustment layer's kind (`levels`, `hueSaturation`…) and settings as `layer.setAdjustment` takes them; null for other layers. */
  adjustment: { kind: string; params: Record<string, unknown>; lookup: string | null } | null
  /** Whether the layer is an artboard (a group with a canvas of its own). */
  artboard: boolean
  /** A type layer's font family (its first run's), for the Type tool's served fonts; undefined for other layers. */
  font?: string
  /** A solid colour fill layer's colour; null for every other layer. */
  fillColor: string | null
}

/** A channel as the Channels panel lists it. */
export type PhotoChannels = {
  composite: string
  colors: { name: string; hidden: boolean }[]
  alpha: { index: number; name: string; hidden: boolean; spot?: unknown }[]
  /** The layer mask shown on the canvas (Alt-click); left out when none is. */
  layerMaskView?: { layer: number; mode: string }
  /** Left out outside Quick Mask mode. */
  quickMask?: { hidden: boolean }
  /** What pixel commands edit: the composite, one color channel, or an alpha channel. */
  target: { kind: 'composite' | 'color' | 'alpha'; index?: number }
  compositeVisible: boolean
}

/** What the editor reads from the engine's `inspect()`. */
export type PhotoInfo = {
  width: number
  height: number
  mode: string
  depth: number
  layers: PhotoLayer[]
  activeLayer: number | null
  /** The active layer's content bounds, for the Move tool. */
  activeBounds: RasterRect | null
  hasSelection: boolean
  /** The selection's bounds as [x, y, width, height], or null without one (the Info panel's W and H). */
  selectionBounds: readonly [number, number, number, number] | null
  channels: PhotoChannels | null
  /** Layers whose effects rows the Layers panel folds. */
  effectsCollapsed: readonly number[]
  /** The document's name and resolution (pixels per inch). */
  name: string
  resolution: number
  /** The History panel's states: those Undo steps back through, the current one last, at `historyIndex`; then those Redo steps through, the next first. */
  history: readonly string[]
  historyIndex: number
  historyRedo: readonly string[]
  /** The painting symmetry: an axis mode with its centre and turn, or `path`; null when off. */
  symmetry: PhotoSymmetry | null
  /** What the reader could not take of the image's file, which is not saved over then (`io/lossNotice.ts`). */
  unread: readonly Loss[]
  /** What the image holds that its PSD does not keep. */
  notKept: readonly Loss[]
}

export type PhotoSymmetry = { mode: string; center?: [number, number]; rotation?: number }

type InspectedLayer = {
  id?: number
  name?: string
  kind?: string
  hidden?: boolean
  opacity?: number
  fillOpacity?: number
  blend?: string
  selected?: boolean
  clipped?: boolean
  hasMask?: boolean
  maskEnabled?: boolean | null
  maskLinked?: boolean | null
  maskDensity?: number | null
  maskFeather?: number | null
  linkGroup?: number | null
  expanded?: boolean
  /** The layer's non-transparent area in document pixels; left out when it draws nothing. */
  area?: PhotoArea
  locks?: Partial<PhotoLocks>
  effects?: { hidden?: boolean; items?: { kind?: string; hidden?: boolean }[] }
  /** What a fill layer fills with: a colour object, a gradient, or a pattern. */
  fillContent?: unknown
  adjustment?: { kind?: string; name?: string } | null
  adjustmentKind?: string
  adjustmentParams?: Record<string, unknown>
  artboard?: unknown
  text?: { fontFamily?: string }
  children?: InspectedLayer[]
}

const NO_LOCKS: PhotoLocks = { transparentPixels: false, pixels: false, position: false, artboard: false, all: false }

function find(layers: readonly InspectedLayer[] | undefined, id: number | null | undefined): InspectedLayer | null {
  for (const layer of layers ?? []) {
    if (layer.id === id) return layer
    const inner = find(layer.children, id)
    if (inner) return inner
  }
  return null
}

/** An adjustment layer's kind and settings; one kept as imported (upstream `Unsupported`) is `unsupported`. */
function adjustmentOf(layer: InspectedLayer): NonNullable<PhotoLayer['adjustment']> {
  const serialized = typeof layer.adjustment === 'object' ? layer.adjustment : null
  return {
    kind: serialized?.kind === 'unsupported' ? 'unsupported' : (layer.adjustmentKind ?? ''),
    params: layer.adjustmentParams ?? {},
    lookup: serialized?.kind === 'colorLookup' ? (serialized.name ?? null) : null,
  }
}

/** A layer's kind as the engine names it (`raster`, `text`…), with the label the editor shows and tests by. */
const LAYER_KIND_LABELS: Readonly<Record<string, string>> = {
  raster: 'Pixel',
  group: 'Group',
  adjustment: 'Adjustment',
  fill: 'Fill',
  text: 'Type',
  shape: 'Shape',
  smart: 'Object',
}

function flatten(layers: readonly InspectedLayer[] | undefined, depth: number, folded: boolean, out: PhotoLayer[]) {
  for (const [index, layer] of (layers ?? []).entries()) {
    const locks = { ...NO_LOCKS, ...layer.locks }
    // The engine's and upstream's rule (`is_background`): the bottom pixel layer named Background, its position and transparency locked.
    const background = depth === 0 && index === (layers?.length ?? 0) - 1 && layer.kind === 'raster' && layer.name === 'Background' && locks.position && locks.transparentPixels
    const items = (layer.effects?.items ?? []).map((item) => ({ kind: isEffectKind(item.kind) ? EFFECT_LABELS[item.kind] : (item.kind ?? ''), key: item.kind ?? '', enabled: !(item.hidden ?? false) }))
    out.push({
      id: layer.id,
      name: layer.name ?? '',
      kind: LAYER_KIND_LABELS[layer.kind ?? ''] ?? layer.kind ?? '',
      visible: !(layer.hidden ?? false),
      opacity: layer.opacity,
      fill: layer.fillOpacity,
      blend: layer.blend,
      selected: layer.selected ?? false,
      depth,
      background,
      locks,
      clipped: layer.clipped ?? false,
      hasMask: layer.hasMask ?? false,
      maskEnabled: layer.maskEnabled ?? true,
      maskLinked: layer.maskLinked ?? true,
      maskDensity: Math.round((layer.maskDensity ?? 1) * 1000) / 10,
      maskFeather: layer.maskFeather ?? 0,
      linked: layer.linkGroup != null,
      expanded: layer.kind === 'group' ? (layer.expanded ?? true) : undefined,
      folded,
      effects: items.length ? { enabled: !(layer.effects?.hidden ?? false), items } : null,
      bounds: tuple(layer.area),
      adjustment: layer.adjustmentKind ? adjustmentOf(layer) : null,
      artboard: layer.artboard != null,
      font: layer.text?.fontFamily,
      fillColor: layer.kind === 'fill' ? hexOf(layer.fillContent) : null,
    })
    flatten(layer.children, depth + 1, folded || layer.expanded === false, out)
  }
}

/** A rectangle the engine reads out (a layer's or the selection's area), in document pixels. */
export type PhotoArea = { x: number; y: number; width: number; height: number }

/** An area as the editor's `[x, y, width, height]`, or null when it is left out. */
function tuple(area: PhotoArea | null | undefined): [number, number, number, number] | null {
  return area ? [area.x, area.y, area.width, area.height] : null
}

export function describe(info: KitEngineInfo): PhotoInfo {
  const inspected = info.inspected as {
    name?: string
    mode?: string
    bitDepth?: number
    resolution?: number
    activeLayer?: number | null
    layers?: InspectedLayer[]
    hasSelection?: boolean
    selectionArea?: PhotoArea
    channels?: PhotoChannels | null
    effectsCollapsed?: number[]
    history?: string[]
    historyIndex?: number
    historyRedo?: string[]
    symmetry?: PhotoSymmetry | null
    unread?: Loss[]
    notKept?: Loss[]
  }
  const layers: PhotoLayer[] = []
  flatten(inspected.layers, 0, false, layers)
  const bounds = tuple(find(inspected.layers, inspected.activeLayer)?.area)
  return {
    width: info.width,
    height: info.height,
    mode: inspected.mode ?? '',
    depth: inspected.bitDepth ?? 8,
    layers,
    activeLayer: inspected.activeLayer ?? null,
    activeBounds: bounds && bounds[2] > 0 && bounds[3] > 0 ? { x0: bounds[0], y0: bounds[1], x1: bounds[0] + bounds[2], y1: bounds[1] + bounds[3] } : null,
    hasSelection: inspected.hasSelection === true,
    selectionBounds: tuple(inspected.selectionArea),
    channels: inspected.channels ?? null,
    effectsCollapsed: inspected.effectsCollapsed ?? [],
    name: inspected.name ?? '',
    resolution: inspected.resolution ?? 72,
    history: inspected.history ?? [],
    historyIndex: inspected.historyIndex ?? Math.max(0, (inspected.history?.length ?? 1) - 1),
    historyRedo: inspected.historyRedo ?? [],
    symmetry: inspected.symmetry ?? null,
    unread: inspected.unread ?? [],
    notKept: inspected.notKept ?? [],
  }
}

/** How far past the picture's edge the view scrolls, in screen pixels. */
export const SCROLL_MARGIN = 96

/**
 * Where scrolling stops, in document pixels, for a view `shown` screen pixels large at `zoom`:
 * along each axis, a picture longer than the view (with `SCROLL_MARGIN` screen pixels of canvas
 * at each end) keeps the view inside it, and a shorter one stays whole inside the view, where it
 * may be moved. So the view never shows more empty canvas than it must.
 */
export function picturePanBounds(width: number, height: number, shown: { zoom: number; width: number; height: number } | null): RasterRect | null {
  if (!shown || !(shown.zoom > 0) || !(width > 0) || !(height > 0)) return null
  const margin = SCROLL_MARGIN / shown.zoom
  const axis = (length: number, extent: number) => {
    // Shorter than the view: the view's start runs from where the picture's far margin meets the
    // view's far edge to where its near margin meets the near edge.
    if (extent > length + margin * 2) return [length + margin - extent, extent - margin]
    return [-margin, length + margin]
  }
  const [x0, x1] = axis(width, shown.width / shown.zoom)
  const [y0, y1] = axis(height, shown.height / shown.zoom)
  return { x0, y0, x1, y1 }
}

/** The picture and `SCROLL_MARGIN` screen pixels of canvas around it, in document pixels at `zoom`: what the scrollbars measure. */
export function pictureArea(width: number, height: number, zoom: number): RasterRect | null {
  if (!(zoom > 0) || !(width > 0) || !(height > 0)) return null
  const margin = SCROLL_MARGIN / zoom
  return { x0: -margin, y0: -margin, x1: width + margin, y1: height + margin }
}

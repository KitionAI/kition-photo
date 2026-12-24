// Icons straight from Tessera Icons: plain-Node tests (`test:parity`) import this catalog, and
// kit-editor's entry does not load under plain Node.
import {
  BrushIcon as Brush,
  CircleIcon as Circle,
  CircleDashedIcon as CircleDashed,
  Columns2Icon as Columns2,
  Rows2Icon as Rows2,
  ScanEyeIcon as ScanEye,
  SplineIcon as Spline,
  CropIcon as Crop,
  DropletIcon as Droplet,
  EraserIcon as Eraser,
  FlameIcon as Flame,
  HandIcon as Hand,
  HexagonIcon as Hexagon,
  LassoIcon as Lasso,
  MessageSquareIcon as MessageSquare,
  MoveIcon as Move,
  PaintBucketIcon as PaintBucket,
  PenToolIcon as PenTool,
  PencilIcon as Pencil,
  PipetteIcon as Pipette,
  PointerIcon as Pointer,
  RectangleHorizontalIcon as RectangleHorizontal,
  RulerIcon as Ruler,
  ShapesIcon as Shapes,
  SlashIcon as Slash,
  SliceIcon as Slice,
  SquareDashedIcon as SquareDashed,
  SquareDashedMousePointerIcon as SquareDashedMousePointer,
  SquareMousePointerIcon as SquareMousePointer,
  StampIcon as Stamp,
  TriangleIcon as Triangle,
  TypeIcon as Type,
  WandSparklesIcon as WandSparkles,
  ZoomInIcon as ZoomIn,
  type IconComponent,
} from '@kition/tessera/icons/react'
import {
  BackgroundEraserToolIcon,
  ColorReplacementToolIcon,
  CountToolIcon,
  DirectSelectionToolIcon,
  DodgeToolIcon,
  GradientToolIcon,
  HealingToolIcon,
  HistoryBrushToolIcon,
  MagicEraserToolIcon,
  MagneticLassoToolIcon,
  MixerBrushToolIcon,
  PatchToolIcon,
  PathSelectionToolIcon,
  PatternStampToolIcon,
  PolygonLassoToolIcon,
  QuickSelectionToolIcon,
  SharpenToolIcon,
  SmartMoveToolIcon,
  SpongeToolIcon,
  SpotHealingToolIcon,
  VerticalTypeToolIcon,
} from './icons.ts'

/** The `command` of a tool that only moves the view (Hand, Zoom) and runs no engine command. */
export const VIEW = 'view'

/**
 * A tool on Photo's rail, as upstream's `TOOL_SECTIONS` places it: `section` (between hairlines),
 * `slot` within the section, and `group`, the rail-wide slot its flyout shares. `key` is upstream's
 * letter (none for Blur's slot), `label` upstream's own English label (drawn through `phrase()`,
 * upstream's translations), and `command` the engine command it drives (or `VIEW`). `brush` tools
 * take the brush size from the options bar.
 */
export type PhotoTool = {
  id: PhotoToolId
  section: number
  slot: number
  group: number
  key: string | null
  label: string
  icon: IconComponent
  command: string
  brush?: boolean
}

type Entry = readonly [id: string, key: string | null, icon: IconComponent, command: string, brush?: 'brush']

/**
 * Upstream's sections of slots of tools, in its order. Every tool has an icon no other tool has, so
 * the tools of one flyout (the healing tools, the type tools) and look-alikes across the rail (the
 * Polygonal Lasso and the Polygon tool, Sharpen and the Triangle tool) can be told apart.
 */
const SECTIONS = [
  [[['Move', 'V', Move, 'layer.translate']]],
  [
    [
      ['RectMarquee', 'M', SquareDashed, 'select.rect'],
      ['EllipseMarquee', 'M', CircleDashed, 'select.rect'],
    ],
    [
      ['Lasso', 'L', Lasso, 'select.lasso'],
      ['PolygonLasso', 'L', PolygonLassoToolIcon, 'select.lasso'],
      ['MagneticLasso', 'L', MagneticLassoToolIcon, 'select.magneticLasso'],
    ],
    [
      ['ObjectSelection', 'W', SquareDashedMousePointer, 'select.object'],
      ['QuickSelection', 'W', QuickSelectionToolIcon, 'select.quick', 'brush'],
      ['MagicWand', 'W', WandSparkles, 'select.magicWand'],
    ],
    [
      ['Crop', 'C', Crop, 'image.crop'],
      ['Slice', 'C', Slice, 'slice.new'],
      ['SliceSelect', 'C', SquareMousePointer, 'slice.set'],
    ],
    [
      ['Eyedropper', 'I', Pipette, 'file.sampleColor'],
      ['Ruler', 'I', Ruler, 'image.analysis.rulerTool'],
      ['Note', 'I', MessageSquare, 'comment.add'],
      ['Count', 'I', CountToolIcon, 'count.add'],
    ],
  ],
  [
    [
      ['SpotHealing', 'J', SpotHealingToolIcon, 'paint.spotHealing', 'brush'],
      ['Healing', 'J', HealingToolIcon, 'paint.healingBrush', 'brush'],
      ['Patch', 'J', PatchToolIcon, 'paint.patch'],
      ['SmartMove', 'J', SmartMoveToolIcon, 'paint.smartMove'],
    ],
    [
      ['Brush', 'B', Brush, 'paint.stroke', 'brush'],
      ['Pencil', 'B', Pencil, 'paint.pencil', 'brush'],
      ['MixerBrush', 'B', MixerBrushToolIcon, 'paint.mixerBrush', 'brush'],
    ],
    [['CloneStamp', 'S', Stamp, 'paint.cloneStamp', 'brush']],
    [['HistoryBrush', 'Y', HistoryBrushToolIcon, 'paint.historyBrush', 'brush']],
    [
      ['Eraser', 'E', Eraser, 'paint.stroke', 'brush'],
      ['BackgroundEraser', 'E', BackgroundEraserToolIcon, 'paint.backgroundEraser', 'brush'],
      ['MagicEraser', 'E', MagicEraserToolIcon, 'paint.magicEraser'],
    ],
    [
      ['Gradient', 'G', GradientToolIcon, 'paint.gradient'],
      ['PaintBucket', 'G', PaintBucket, 'paint.bucket'],
    ],
    [
      ['Blur', null, Droplet, 'paint.blur', 'brush'],
      ['Sharpen', null, SharpenToolIcon, 'paint.sharpen', 'brush'],
      ['Smudge', null, Pointer, 'paint.smudge', 'brush'],
    ],
    [
      ['Dodge', 'O', DodgeToolIcon, 'paint.dodge', 'brush'],
      ['Burn', 'O', Flame, 'paint.burn', 'brush'],
      ['Sponge', 'O', SpongeToolIcon, 'paint.sponge', 'brush'],
    ],
  ],
  [
    [['Pen', 'P', PenTool, 'path.set']],
    [
      ['Type', 'T', Type, 'text.add'],
      ['VerticalType', 'T', VerticalTypeToolIcon, 'text.add'],
    ],
    [
      ['PathSelection', 'A', PathSelectionToolIcon, 'path.transform'],
      ['DirectSelection', 'A', DirectSelectionToolIcon, 'path.moveAnchors'],
    ],
    [
      ['Rectangle', 'U', RectangleHorizontal, 'shape.add'],
      ['EllipseShape', 'U', Circle, 'shape.add'],
      ['Triangle', 'U', Triangle, 'shape.add'],
      ['Polygon', 'U', Hexagon, 'shape.add'],
      ['Line', 'U', Slash, 'shape.add'],
      ['CustomShape', 'U', Shapes, 'shape.presets.place'],
    ],
  ],
  [[['Hand', 'H', Hand, VIEW]], [['Zoom', 'Z', ZoomIn, VIEW]]],
] as const satisfies readonly (readonly (readonly Entry[])[])[]

/** Upstream's tools' ids. */
export type UpstreamToolId = (typeof SECTIONS)[number][number][number][0]

/**
 * The tools Kition Photo adds to upstream's rail, the engine's commands
 * being there: each goes into the slot of the tool it follows, after it.
 * They have no letter of their own: the letters cycle through upstream's tools as before.
 */
const ADDED = [
  ['SingleRowMarquee', 'EllipseMarquee', Rows2, 'select.rect'],
  ['SingleColumnMarquee', 'SingleRowMarquee', Columns2, 'select.rect'],
  ['RedEye', 'SmartMove', ScanEye, 'paint.redEye'],
  ['ColorReplacement', 'Pencil', ColorReplacementToolIcon, 'paint.colorReplacement', 'brush'],
  ['PatternStamp', 'CloneStamp', PatternStampToolIcon, 'paint.patternStamp', 'brush'],
  ['ConvertPoint', 'Pen', Spline, 'path.convertPoint'],
] as const satisfies readonly (readonly [string, string, IconComponent, string, ...('brush' | undefined)[]])[]

export type AddedToolId = (typeof ADDED)[number][0]
export type PhotoToolId = UpstreamToolId | AddedToolId

/** Upstream's labels (`Tool::label`), and the usual names for the tools added. */
const LABELS: Record<PhotoToolId, string> = {
  SingleRowMarquee: 'Single Row Marquee Tool',
  SingleColumnMarquee: 'Single Column Marquee Tool',
  RedEye: 'Red Eye Tool',
  ColorReplacement: 'Color Replacement Tool',
  PatternStamp: 'Pattern Stamp Tool',
  ConvertPoint: 'Convert Point Tool',
  Move: 'Move Tool',
  RectMarquee: 'Rectangular Marquee Tool',
  EllipseMarquee: 'Elliptical Marquee Tool',
  Lasso: 'Lasso Tool',
  PolygonLasso: 'Polygonal Lasso Tool',
  MagneticLasso: 'Magnetic Lasso Tool',
  ObjectSelection: 'Object Selection Tool',
  QuickSelection: 'Quick Selection Tool',
  MagicWand: 'Magic Wand Tool',
  Crop: 'Crop Tool',
  Slice: 'Slice Tool',
  SliceSelect: 'Slice Select Tool',
  Eyedropper: 'Eyedropper Tool',
  Ruler: 'Ruler Tool',
  Note: 'Note Tool',
  Count: 'Count Tool',
  SpotHealing: 'Spot Healing Brush Tool',
  Healing: 'Healing Brush Tool',
  Patch: 'Patch Tool',
  SmartMove: 'Smart Move Tool',
  Brush: 'Brush Tool',
  Pencil: 'Pencil Tool',
  MixerBrush: 'Mixer Brush Tool',
  CloneStamp: 'Clone Stamp Tool',
  HistoryBrush: 'History Brush Tool',
  Eraser: 'Eraser Tool',
  BackgroundEraser: 'Background Eraser Tool',
  MagicEraser: 'Magic Eraser Tool',
  Gradient: 'Gradient Tool',
  PaintBucket: 'Paint Bucket Tool',
  Blur: 'Blur Tool',
  Sharpen: 'Sharpen Tool',
  Smudge: 'Smudge Tool',
  Dodge: 'Dodge Tool',
  Burn: 'Burn Tool',
  Sponge: 'Sponge Tool',
  Pen: 'Pen Tool',
  Type: 'Horizontal Type Tool',
  VerticalType: 'Vertical Type Tool',
  PathSelection: 'Path Selection Tool',
  DirectSelection: 'Direct Selection Tool',
  Rectangle: 'Rectangle Tool',
  EllipseShape: 'Ellipse Tool',
  Triangle: 'Triangle Tool',
  Polygon: 'Polygon Tool',
  Line: 'Line Tool',
  CustomShape: 'Custom Shape Tool',
  Hand: 'Hand Tool',
  Zoom: 'Zoom Tool',
}

/** Upstream's 49 tools, in its order. */
export const PHOTO_TOOLS: readonly PhotoTool[] = (SECTIONS as readonly (readonly (readonly Entry[])[])[]).flatMap((slots, section) =>
  slots.flatMap((tools, slot) =>
    tools.map(([name, key, icon, command, brush]) => {
      const id = name as PhotoToolId
      return { id, section, slot, group: section * 10 + slot, key, label: LABELS[id], icon, command, brush: brush === 'brush' }
    }),
  ),
)

/** Upstream's tools with the added ones in their slots: the rail, its flyouts and the declared tools. */
export const RAIL_TOOLS: readonly PhotoTool[] = (() => {
  const out = [...PHOTO_TOOLS]
  for (const [id, after, icon, command, brush] of ADDED as readonly (readonly [string, string, IconComponent, string, ('brush' | undefined)?])[]) {
    const index = out.findIndex((tool) => tool.id === after)
    const anchor = out[index]
    out.splice(index + 1, 0, { id: id as PhotoToolId, section: anchor.section, slot: anchor.slot, group: anchor.group, key: null, label: LABELS[id as PhotoToolId], icon, command, brush: brush === 'brush' })
  }
  return out
})()

export function toolFor(id: string) {
  return RAIL_TOOLS.find((tool) => tool.id === id)
}

/** Whether `key` (lower case) is a tool's letter. */
export function isToolKey(key: string) {
  return PHOTO_TOOLS.some((tool) => tool.key?.toLowerCase() === key)
}

/**
 * The tool a letter key chooses, or null, as upstream (`shortcuts.rs`): from another slot, the
 * slot's first tool; in the active tool's slot, the slot's next tool. By default Shift makes no
 * difference; with Preferences › Tools › Use Shift Key for Tool Switch (`shiftSwitch`), only Shift
 * and the key cycles and the key alone keeps the active tool. A tool `allowed` refuses is passed over.
 */
export function toolForKey(key: string, shift: boolean, shiftSwitch: boolean, current: string, allowed: (id: string) => boolean) {
  const slot = PHOTO_TOOLS.filter((tool) => tool.key?.toLowerCase() === key)
  const index = slot.findIndex((tool) => tool.id === current)
  if (index < 0) return slot.find((tool) => allowed(tool.id))?.id ?? null
  if (shiftSwitch && !shift) return current
  for (let step = 1; step < slot.length; step += 1) {
    const next = slot[(index + step) % slot.length].id
    if (allowed(next)) return next
  }
  return null
}

import type { ComponentType, KeyboardEvent } from 'react'
import { BarSeparator, KitElement, useKitEditor } from '@kition/base/editor'
import { toolFor, type PhotoToolId } from '../tools/catalog'
import type { BarProps } from './bar'
import { BackgroundEraserBar, BrushBar, MagicEraserBar, MixerBar, PencilBar, RetouchBar } from './brushBars'
import { LassoBar, MagicWandBar, MarqueeBar, ObjectSelectionBar, QuickSelectionBar } from './selectionBars'
import { BarProvider } from './fields'
import { ColorReplacementBar, ConvertPointBar, PatternStampBar, RedEyeBar } from './addedBars'
import { TransformBar } from './TransformBar'
import { BucketBar, CropBar, EyedropperBar, GradientBar, MeasureBar, MoveBar, PathSelectionBar, PenBar, ShapeBar, TypeBar, ViewBar } from './otherBars'

type Bar = ComponentType

/** Each tool's bar: one per arm of upstream's `options_bar`. */
const BARS: Record<PhotoToolId, Bar> = {
  Move: MoveBar,
  RectMarquee: MarqueeBar,
  EllipseMarquee: MarqueeBar,
  Lasso: LassoBar,
  PolygonLasso: LassoBar,
  MagneticLasso: LassoBar,
  ObjectSelection: ObjectSelectionBar,
  QuickSelection: QuickSelectionBar,
  MagicWand: MagicWandBar,
  Crop: CropBar,
  Slice: MeasureBar,
  SliceSelect: MeasureBar,
  Eyedropper: EyedropperBar,
  Ruler: MeasureBar,
  Note: MeasureBar,
  Count: MeasureBar,
  SpotHealing: RetouchBar,
  Healing: RetouchBar,
  Patch: RetouchBar,
  SmartMove: RetouchBar,
  Brush: BrushBar,
  Pencil: PencilBar,
  MixerBrush: MixerBar,
  CloneStamp: RetouchBar,
  HistoryBrush: RetouchBar,
  Eraser: BrushBar,
  BackgroundEraser: BackgroundEraserBar,
  MagicEraser: MagicEraserBar,
  Gradient: GradientBar,
  PaintBucket: BucketBar,
  Blur: RetouchBar,
  Sharpen: RetouchBar,
  Smudge: RetouchBar,
  Dodge: RetouchBar,
  Burn: RetouchBar,
  Sponge: RetouchBar,
  Pen: PenBar,
  Type: TypeBar,
  VerticalType: TypeBar,
  PathSelection: PathSelectionBar,
  DirectSelection: PathSelectionBar,
  Rectangle: ShapeBar,
  EllipseShape: ShapeBar,
  Triangle: ShapeBar,
  Polygon: ShapeBar,
  Line: ShapeBar,
  CustomShape: ShapeBar,
  Hand: ViewBar,
  Zoom: ViewBar,
  // The tools added to the rail.
  SingleRowMarquee: LassoBar,
  SingleColumnMarquee: LassoBar,
  RedEye: RedEyeBar,
  ColorReplacement: ColorReplacementBar,
  PatternStamp: PatternStampBar,
  ConvertPoint: ConvertPointBar,
}

/** The options bar (Kit UI `control:options`): the active tool, then its options as upstream draws them (Free Transform's while its box is open). */
export function OptionsBar(props: BarProps) {
  const { phrase } = useKitEditor()
  const tool = toolFor(props.tool)
  const Bar = BARS[props.tool]
  if (props.transform) {
    const transform = props.transform
    // A field's Enter applies it and gives the keyboard back to the canvas, so the next Enter commits
    // the box; Escape reverts a field being typed in, and with nothing to revert cancels the box.
    // The field's own handler has run first (it takes the value, or reverts).
    const fieldKeys = (event: KeyboardEvent<HTMLDivElement>) => {
      if (!(event.target instanceof HTMLInputElement) || event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey) return
      if (event.key === 'Enter') transform.release()
      else if (event.key === 'Escape') {
        // The field marks an Escape that put its text back.
        const reverted = event.defaultPrevented
        event.preventDefault()
        if (!reverted) transform.cancel()
        transform.release()
      }
    }
    return (
      <KitElement id="control:options">
        <div className="photo-options" data-testid="photo-options-bar" data-transform="" onKeyDown={fieldKeys}>
          <strong className="photo-options-tool" data-testid="photo-options-tool" data-tool="FreeTransform">
            {phrase(transform.outline ? 'Transform Selection' : 'Free Transform')}
          </strong>
          <BarSeparator />
          <TransformBar transform={props.transform} />
        </div>
      </KitElement>
    )
  }
  return (
    <KitElement id="control:options">
      <div className="photo-options" data-testid="photo-options-bar">
        <strong className="photo-options-tool" data-testid="photo-options-tool" data-tool={props.tool}>
          {tool ? <tool.icon size={16} aria-hidden="true" /> : null}
          {tool ? phrase(tool.label) : props.tool}
        </strong>
        <BarSeparator />
        <BarProvider value={props}>
          <Bar />
        </BarProvider>
      </div>
    </KitElement>
  )
}

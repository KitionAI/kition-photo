import { useState, type KeyboardEvent as ReactKeyboardEvent } from 'react'
import { type IconComponent } from '@kition/base/editor'
import { TesseraIcons } from '@kition/base/editor'
import { Button, Checkbox, Choice, IconButton, KitElement, NumberField, TextInput, useEngineQuery, useKitEditor } from '@kition/base/editor'
import { SwatchButton } from '@kition/tessera/ui'
import type { PhotoInfo, PhotoLayer } from '../photo'
import { shownName } from '../layerNames'
import { isHiddenCommand } from '../menus/hidden'
import { ADJUSTMENTS } from './AdjustmentsPanel'
import { AdjustmentSettings } from './AdjustmentSettings'
import { useGestures } from './gesture'
import { CharacterSection, ParagraphSection, TypeOptionsSection } from './TypeSections'
import { useTypeStyle, type TypeTarget } from './useTypeStyle'
import { ColorSwatch, EditingControls, Row, Section, useRemembered } from './PropsParts'
import { DEPTHS, MODES, QUICK_ACTIONS, boundsEdit, canvasResizeParams, kindLabel, type Box } from './properties'
import { useDialogs } from '../dialogs/DialogHost'
import { useGradientEditor } from '../gradient/GradientEditorHost'
import { cssGradient, fromEngine, toEngine } from '../gradient/gradient'
import { hexOf, toEngine as toEngineColor } from '../engineColor'
import { shownPercent, storedRatio } from '../percent'
import { shownAngle, storedAngle } from '../angles'
import { SOLID_COLOR } from '../photo'

const AlignCenterHorizontal = TesseraIcons.AlignCenterHorizontalIcon
const AlignCenterVertical = TesseraIcons.AlignCenterVerticalIcon
const AlignEndHorizontal = TesseraIcons.AlignEndHorizontalIcon
const AlignEndVertical = TesseraIcons.AlignEndVerticalIcon
const AlignStartHorizontal = TesseraIcons.AlignStartHorizontalIcon
const AlignStartVertical = TesseraIcons.AlignStartVerticalIcon
const AppWindow = TesseraIcons.AppWindowIcon
const File = TesseraIcons.FileIcon
const Folder = TesseraIcons.FolderIcon
const Image = TesseraIcons.ImageIcon
const Link = TesseraIcons.LinkIcon
const PaintBucket = TesseraIcons.PaintBucketIcon
const Pentagon = TesseraIcons.PentagonIcon
const RectangleHorizontal = TesseraIcons.RectangleHorizontalIcon
const RectangleVertical = TesseraIcons.RectangleVerticalIcon
const SlidersHorizontal = TesseraIcons.SlidersHorizontalIcon
const Type = TesseraIcons.TypeIcon
const Unlink = TesseraIcons.UnlinkIcon

/**
 * Upstream's docked Properties panel (`panels.rs` `properties_body`, `doc_props_ui.rs`,
 * `layer_props_ui.rs`, `props_layout.rs`, `adjustment_controls`), context-sensitive: the document
 * (canvas size, orientation, resolution, mode and depth) when no layer or the Background is
 * active; for a layer, upstream's order (`properties_body`, `layer_controls`): a header (kind
 * icon, name, kind), its X, Y, W, and H (read only), Opacity and Fill sliders, the kind's own
 * sections (a type layer's Character, Paragraph, and Type Options, a shape's appearance and live
 * shape), then Align and Distribute and Quick Actions (upstream's full theme's); for an adjustment layer, its settings, visibility, clipping, and a
 * reset. Every edit is an engine command through the editor's session (so the mask target aims
 * it); a field's drag is one history step.
 */

/** The kind icons (upstream `props_layout::kind_icon`). */
const KIND_ICONS: Record<string, IconComponent> = { Adjustment: SlidersHorizontal, Group: Folder, Fill: PaintBucket, Type, Shape: Pentagon, Object: AppWindow, Pixel: Image }

/** Align and Distribute's buttons (upstream's order and glyphs). */
const ALIGN: readonly (readonly [string, IconComponent])[] = [
  ['leftEdges', AlignStartVertical],
  ['horizontalCenters', AlignCenterVertical],
  ['rightEdges', AlignEndVertical],
  ['topEdges', AlignStartHorizontal],
  ['verticalCenters', AlignCenterHorizontal],
  ['bottomEdges', AlignEndHorizontal],
]

export type PropertiesProps = {
  info: PhotoInfo
  foreground: string
  background: string
  /** The type style's target for a type layer (the Type tool's options and the foreground; see `useTypeStyle`). */
  typeTarget: TypeTarget
}

export function PropertiesPanel(props: PropertiesProps) {
  const { info } = props
  const active = info.layers.find((layer) => layer.id === info.activeLayer)
  // The panel shows the document when no layer, or the Background, is active (upstream `shows_document`).
  return (
    <div className="photo-props" data-testid="photo-properties">
      {!active || active.id == null || active.background ? <DocumentSection info={info} /> : <LayerProperties key={active.id} layer={active} {...props} />}
    </div>
  )
}

/** Runs a command as its menu row does: a "…" row opens its dialog first (`dialogs/DialogHost.tsx`). */
function useInvoke() {
  return useDialogs().invoke
}

function DocumentSection({ info }: { info: PhotoInfo }) {
  const { run, phrase, t } = useKitEditor()
  const invoke = useInvoke()
  const [linked, setLinked] = useRemembered('canvas-link', false)
  const size = { width: info.width, height: info.height }
  const resize = (width: number | null, height: number | null) => {
    const params = canvasResizeParams(size, width, height, linked)
    if (params) void run('image.canvasSize', params)
  }
  const portrait = info.height > info.width
  const turn = () => void run('image.canvasSize', { width: info.height, height: info.width, origin: 'center' })
  return (
    <>
      <div className="photo-props-header">
        <File size={15} aria-hidden="true" />
        <span className="photo-props-name">{phrase('Document')}</span>
      </div>
      <Section id="canvas" title={phrase('Canvas')}>
        <Row>
          <NumberField label="W" value={info.width} min={1} max={300000} unit="px" onChange={(value, final) => final && resize(value, null)} testId="photo-props-canvas-width" />
          <IconButton icon={linked ? Link : Unlink} label={phrase('Link width and height')} pressed={linked} onClick={() => setLinked(!linked)} data-testid="photo-props-canvas-link" />
          <NumberField label="H" value={info.height} min={1} max={300000} unit="px" onChange={(value, final) => final && resize(null, value)} testId="photo-props-canvas-height" />
        </Row>
        <Row>
          {/* Canvas X and Y are greyed for documents without artboards. */}
          <NumberField label="X" value={0} min={0} max={0} unit="px" disabled onChange={() => undefined} />
          <span className="photo-props-gap" />
          <NumberField label="Y" value={0} min={0} max={0} unit="px" disabled onChange={() => undefined} />
        </Row>
        <Row>
          <IconButton icon={RectangleVertical} label={phrase('Portrait')} pressed={portrait} onClick={() => !portrait && info.width !== info.height && turn()} data-testid="photo-props-portrait" />
          <IconButton icon={RectangleHorizontal} label={phrase('Landscape')} pressed={!portrait} onClick={() => portrait && turn()} data-testid="photo-props-landscape" />
        </Row>
        <p className="photo-props-text">{phrase('Resolution: {dpi} pixels/inch').replace('{dpi}', String(Math.round(info.resolution * 100) / 100))}</p>
        <Choice
          label={phrase('Mode')}
          value={info.mode}
          choices={MODES.map(([mode, label]) => [mode, phrase(label)] as const)}
          onChange={(mode) => {
            const command = MODES.find(([value]) => value === mode)?.[2]
            if (command) invoke(command)
          }}
          testId="photo-props-mode"
        />
        <Choice
          label={t('properties.depth')}
          quiet
          value={String(info.depth)}
          choices={DEPTHS.map(([depth, label]) => [depth, phrase(label)] as const)}
          onChange={(depth) => {
            const command = DEPTHS.find(([value]) => value === depth)?.[2]
            if (command) invoke(command)
          }}
          testId="photo-props-depth"
        />
      </Section>
    </>
  )
}

function LayerProperties({ layer, info, foreground, background, typeTarget }: PropertiesProps & { layer: PhotoLayer }) {
  const { run, phrase, enabled, byId } = useKitEditor()
  const invoke = useInvoke()
  const id = layer.id!
  const KindIcon = KIND_ICONS[layer.kind] ?? Image
  const adjustmentLabel = layer.adjustment ? (ADJUSTMENTS.find(([kind]) => kind === layer.adjustment!.kind)?.[2] ?? null) : null
  const box: Box | null = info.activeBounds ? [info.activeBounds.x0, info.activeBounds.y0, info.activeBounds.x1, info.activeBounds.y1] : null
  const actions = (QUICK_ACTIONS[layer.kind] ?? []).filter(([, command]) => byId.has(command) && !isHiddenCommand(command) && enabled(command))
  return (
    <>
      <div className="photo-props-header" data-testid="photo-props-header">
        <KindIcon size={15} aria-hidden="true" />
        <span className="photo-props-name">{shownName(layer, phrase)}</span>
        <span className="photo-props-kind">{phrase(kindLabel(layer.kind, adjustmentLabel, layer.artboard))}</span>
      </div>
      {layer.adjustment ? (
        <KitElement id="control:properties.adjustment">
          <div className="photo-props-adjustment" data-testid="photo-props-adjustment">
            <EditingControls>
              <AdjustmentSettings key={id} layer={layer} foreground={foreground} background={background} />
              <Row>
                <Checkbox label={phrase('Adjustment visible')} checked={layer.visible} onChange={(visible) => void run('layer.setProps', { layer: id, hidden: !visible })} testId="photo-props-adjustment-visible" />
                <Checkbox label={phrase('Clip to layer below')} checked={layer.clipped} onChange={(clipped) => void run('layer.setProps', { layer: id, clipped })} testId="photo-props-adjustment-clip" />
              </Row>
              <Button onClick={() => void run('layer.setAdjustment', { layer: id })} data-testid="photo-props-adjustment-reset">
                {phrase('Reset to defaults')}
              </Button>
            </EditingControls>
          </div>
        </KitElement>
      ) : (
        <>
          {box ? <Bounds box={box} layer={id} locked={layer.locks.position || layer.locks.all} /> : null}
          <Blending layer={layer} />
          {layer.hasMask ? <MaskSection layer={layer} /> : null}
          {layer.kind === 'Type' ? <TypeProperties target={typeTarget} /> : null}
          {layer.kind === 'Shape' ? <ShapeSections layer={id} /> : null}
          {layer.fillColor ? <SolidFillSection layer={id} color={layer.fillColor} /> : null}
          {layer.kind === 'Fill' ? <GradientFillSection layer={id} foreground={foreground} background={background} /> : null}
          <Section id="align" title={phrase('Align and Distribute')}>
            <Row>
              {ALIGN.map(([kind, icon]) => {
                const command = `layer.align.${kind}`
                return <IconButton key={kind} icon={icon} label={phrase('Align {what}').replace('{what}', phrase(byId.get(command)?.title ?? kind))} disabled={!enabled(command)} onClick={() => void run(command, {})} data-testid={`photo-props-align-${kind}`} />
              })}
            </Row>
          </Section>
          {actions.length ? (
            <Section id="quickActions" title={phrase('Quick Actions')}>
              <div className="photo-props-actions">
                {actions.map(([label, command]) => (
                  <Button key={command} onClick={() => invoke(command)} data-testid={`photo-props-action-${command}`}>
                    {phrase(label)}
                  </Button>
                ))}
              </div>
            </Section>
          ) : null}
        </>
      )}
    </>
  )
}

/**
 * The content box's X, Y, W, and H (upstream `layer_controls`), each a value to click and type:
 * Enter or leaving the field runs what the Move tool or Free Transform
 * would (`layer.translate`, `edit.transform` from the top left corner), Escape keeps the value.
 */
function Bounds({ box, layer, locked }: { box: Box; layer: number; locked: boolean }) {
  const { run, t } = useKitEditor()
  const values: ['x' | 'y' | 'w' | 'h', string, number][] = [
    ['x', 'X', box[0]],
    ['y', 'Y', box[1]],
    ['w', 'W', box[2] - box[0]],
    ['h', 'H', box[3] - box[1]],
  ]
  const commit = (field: 'x' | 'y' | 'w' | 'h', value: number) => {
    const edit = boundsEdit(layer, box, field, value)
    if (edit) void run(edit.command, edit.params)
  }
  return (
    <KitElement id="control:properties.transform">
      <dl className="photo-props-bounds" data-testid="photo-props-bounds">
        {values.map(([field, name, value]) => (
          <div key={name} className="photo-props-bound">
            <dt>{name}</dt>
            <dd data-testid={`photo-props-bounds-${field}`}>
              <BoundValue value={value} label={t('properties.editBound', { name })} disabled={locked} onCommit={(next) => commit(field, next)} testId={`photo-props-bounds-${field}-edit`} />
            </dd>
          </div>
        ))}
      </dl>
    </KitElement>
  )
}

/** A number shown as text ("87 px"); a click turns it into a field, Enter or leaving commits, Escape keeps it. */
function BoundValue({ value, label, disabled, onCommit, testId }: { value: number; label: string; disabled: boolean; onCommit: (value: number) => void; testId: string }) {
  const [typing, setTyping] = useState<string | null>(null)
  if (typing == null)
    return (
      <Button variant="ghost" size="3xs" className="photo-props-bound-value tabular-nums" title={label} aria-label={label} disabled={disabled} onClick={() => setTyping(String(value))} data-testid={testId}>
        {`${value} px`}
      </Button>
    )
  const finish = (keep: boolean) => {
    const number = Number(typing)
    setTyping(null)
    if (keep && typing.trim() !== '' && Number.isFinite(number)) onCommit(number)
  }
  return (
    <TextInput
      size="3xs"
      inline
      className="photo-props-bound-input tabular-nums"
      type="number"
      autoFocus
      value={typing}
      aria-label={label}
      onChange={(event) => setTyping(event.target.value)}
      onBlur={() => finish(true)}
      onKeyDown={(event: ReactKeyboardEvent<HTMLInputElement>) => {
        if (event.key === 'Enter') finish(true)
        else if (event.key === 'Escape') {
          event.stopPropagation()
          finish(false)
        }
      }}
      data-testid={`${testId}-input`}
    />
  )
}

/**
 * Properties › Masks: the layer mask's Density and Feather (one history step a
 * drag, `layer.setProps`'s `maskDensity` and `maskFeather`), Invert, and buttons to load it as a selection, disable or
 * enable it and delete it.
 */
function MaskSection({ layer }: { layer: PhotoLayer }) {
  const { run, phrase, t } = useKitEditor()
  const gestures = useGestures(`mask-${layer.id}`)
  // Layer Properties carry the mask's density (0 to 1) and feather (px).
  const set = (key: 'density' | 'feather') => (value: number, final: boolean) =>
    void run('layer.setProps', { layer: layer.id, ...(key === 'density' ? { maskDensity: value / 100 } : { maskFeather: value }), coalesce: gestures.key(key, final) })
  return (
    <Section id="masks" title={phrase('Masks')}>
      <div className="photo-props-fields">
        <NumberField label={t('properties.maskDensity')} value={Math.round(layer.maskDensity)} min={0} max={100} unit="%" track onChange={set('density')} testId="photo-props-mask-density" />
        <NumberField label={t('properties.maskFeather')} value={Math.round(layer.maskFeather * 10) / 10} min={0} max={1000} step={0.1} unit="px" track onChange={set('feather')} testId="photo-props-mask-feather" />
      </div>
      <div className="photo-props-actions">
        <Button onClick={() => void run('select.loadSelection', { channel: 'mask', layer: layer.id })} data-testid="photo-props-mask-select">
          {t('properties.maskSelect')}
        </Button>
        <Button onClick={() => void run('image.adjustments.invert', { target: 'mask' })} data-testid="photo-props-mask-invert">
          {phrase('Invert')}
        </Button>
        <Button onClick={() => void run('layer.layerMask.enabled', { layer: layer.id })} data-testid="photo-props-mask-enabled">
          {t(layer.maskEnabled ? 'properties.maskDisable' : 'properties.maskEnable')}
        </Button>
        <Button onClick={() => void run('layer.layerMask.delete', {})} data-testid="photo-props-mask-delete">
          {t('properties.maskDelete')}
        </Button>
      </div>
    </Section>
  )
}

/** Opacity and Fill as slider rows (upstream `layer_controls`' `slider_row`s), each drag one history step. */
function Blending({ layer }: { layer: PhotoLayer }) {
  const { run, phrase } = useKitEditor()
  const gestures = useGestures(`layer-${layer.id}`)
  const set = (key: 'opacity' | 'fillOpacity') => (value: number, final: boolean) => void run('layer.setProps', { layer: layer.id, [key]: storedRatio(value), coalesce: gestures.key(key, final) })
  return (
    <div className="photo-props-fields">
      <EditingControls>
        <NumberField label={phrase('Opacity')} value={Math.round((layer.opacity ?? 1) * 100)} min={0} max={100} unit="%" track onChange={set('opacity')} testId="photo-props-opacity" uiId="control:properties.opacity" />
        <NumberField label={phrase('Fill')} value={Math.round((layer.fill ?? 1) * 100)} min={0} max={100} unit="%" track onChange={set('fillOpacity')} testId="photo-props-fill" uiId="control:properties.fill" />
      </EditingControls>
    </div>
  )
}

type ShapeInfo = {
  fill: unknown
  stroke: { width: number; paint: unknown; align: string } | null
  live: { kind: string; frame?: { x: number; y: number; width: number; height: number }; radii?: { topLeft: number; topRight: number; bottomRight: number; bottomLeft: number }; sides?: number; starRatio?: number; strokeWidth?: number } | null
}

/**
 * A shape's fill or stroke paint: a colour shows as its swatch; none, a gradient, or a pattern
 * shows as its name (choosing the paint type, upstream's fill type picker, comes in wave 2).
 */
function Paint({ paint, label, onChange, testId }: { paint: unknown; label: string; onChange: (color: string, final: boolean) => void; testId: string }) {
  const { phrase } = useKitEditor()
  const color = hexOf(paint)
  if (color) return <ColorSwatch label={label} value={color} onChange={onChange} testId={testId} />
  const kind = paint && typeof paint === 'object' ? ('gradient' in paint ? 'Gradient' : 'pattern' in paint ? 'Pattern' : null) : 'None'
  return (
    <span className="photo-props-paint" title={label} data-testid={testId} data-paint={kind ?? 'other'}>
      {kind ? phrase(kind) : '—'}
    </span>
  )
}

/** A shape's Appearance (fill, stroke colour, width, and alignment) and its live shape's own fields (upstream `vector_ui::shape_properties`), each change a `shape.edit`. */
function ShapeSections({ layer }: { layer: number }) {
  const { run, phrase } = useKitEditor()
  const gestures = useGestures(`shape-${layer}`)
  const shape = useEngineQuery<ShapeInfo>('shape.info', { layer }, layer)
  if (!shape) return null
  const edit = (params: Record<string, unknown>, field: string, final: boolean) => void run('shape.edit', { layer, ...params, coalesce: gestures.key(field, final) })
  const stroke = shape.stroke
  const live = shape.live
  const frame = live?.frame
  return (
    <>
      <Section id="appearance" title={phrase('Appearance')}>
        <Row>
          <span className="photo-props-label">{phrase('Fill')}</span>
          <Paint paint={shape.fill} label={phrase('Set shape fill type')} onChange={(color, final) => edit({ fill: toEngineColor(color) }, 'fill', final)} testId="photo-props-shape-fill" />
          <span className="photo-props-label">{phrase('Stroke')}</span>
          <Paint paint={stroke ? stroke.paint : null} label={phrase('Set shape stroke type')} onChange={(color, final) => edit({ stroke: { paint: toEngineColor(color), width: stroke?.width ?? 3 } }, 'stroke', final)} testId="photo-props-shape-stroke" />
        </Row>
        <Row>
          <NumberField
            label={phrase('Width')}
            value={stroke?.width ?? 0}
            min={0}
            max={288}
            step={0.1}
            unit="px"
            onChange={(width, final) => edit(width <= 0 ? { stroke: null } : { stroke: { width } }, 'stroke-width', final)}
            testId="photo-props-shape-strokeWidth"
          />
          {stroke ? (
            <Choice
              label={phrase('Stroke')}
              quiet
              value={stroke.align === 'inside' || stroke.align === 'outside' ? stroke.align : 'center'}
              choices={[
                ['inside', phrase('Inside')],
                ['center', phrase('Center')],
                ['outside', phrase('Outside')],
              ]}
              onChange={(align) => edit({ stroke: { align } }, 'stroke-align', true)}
              testId="photo-props-shape-strokeAlign"
            />
          ) : null}
        </Row>
      </Section>
      {live ? (
        <Section id="shape" title={phrase('Shape')}>
          {frame && live.kind !== 'line' ? (
            <Row>
              <NumberField label="W" value={Math.round(frame.width)} min={1} max={300000} unit="px" onChange={(width, final) => edit({ frame: { ...frame, width: Math.round(width) } }, 'wh', final)} testId="photo-props-shape-width" />
              <NumberField label="H" value={Math.round(frame.height)} min={1} max={300000} unit="px" onChange={(height, final) => edit({ frame: { ...frame, height: Math.round(height) } }, 'wh', final)} testId="photo-props-shape-height" />
            </Row>
          ) : null}
          {live.kind === 'rectangle' ? (
            <NumberField label={phrase('Corner radius')} value={live.radii?.topLeft ?? 0} min={0} max={100000} unit="px" onChange={(radii, final) => edit({ radii }, 'radius', final)} testId="photo-props-shape-radius" />
          ) : null}
          {live.kind === 'polygon' ? (
            <Row>
              <NumberField label={phrase('Sides')} value={live.sides ?? 5} min={3} max={100} onChange={(sides, final) => edit({ sides }, 'sides', final)} testId="photo-props-shape-sides" />
              <NumberField label={phrase('Star ratio')} value={Math.round((live.starRatio ?? 1) * 100)} min={1} max={100} unit="%" onChange={(ratio, final) => edit({ starRatio: ratio / 100 }, 'star', final)} testId="photo-props-shape-starRatio" />
            </Row>
          ) : null}
          {live.kind === 'line' ? (
            <NumberField label={phrase('Weight')} value={live.strokeWidth ?? 1} min={1} max={10000} unit="px" onChange={(strokeWidth, final) => edit({ strokeWidth }, 'weight', final)} testId="photo-props-shape-weight" />
          ) : null}
        </Section>
      ) : null}
    </>
  )
}

/** A solid colour fill layer's colour: its chip opens the Color Picker, and the layer follows it (one `layer.fill.setSolidColor` step). */
function SolidFillSection({ layer, color }: { layer: number; color: string }) {
  const { run, phrase, t } = useKitEditor()
  const gestures = useGestures(`solid-fill-${layer}`)
  return (
    <Section id="solidFill" title={phrase('Solid Color')}>
      <Row>
        <span className="photo-props-label">{t('dialog.color')}</span>
        <ColorSwatch label={t('dialog.color')} value={color} onChange={(next, final) => void run(SOLID_COLOR, { layer, color: toEngineColor(next), coalesce: gestures.key('color', final) })} testId="photo-props-solid-fill" />
      </Row>
    </Section>
  )
}

type GradientFill = { stops: [number, string][]; opacityStops: [number, number][]; midpoints: number[]; style: string; angle: number; scale: number; reverse: boolean }

/**
 * A gradient fill layer's gradient: its swatch opens the gradient
 * editor (midpoints kept), and its style, angle, scale and Reverse; each change one
 * `gradient.fill.set`. Nothing for a solid colour or pattern fill.
 */
function GradientFillSection({ layer, foreground, background }: { layer: number; foreground: string; background: string }) {
  const { run, phrase, t } = useKitEditor()
  const editGradient = useGradientEditor()
  const gestures = useGestures(`gradient-fill-${layer}`)
  const fill = useEngineQuery<GradientFill>('gradient.fill.get', { layer }, layer)
  if (!fill || !Array.isArray(fill.stops)) return null
  const draft = fromEngine(fill)
  const set = (params: Record<string, unknown>, field: string, final = true) => void run('gradient.fill.set', { layer, ...params, coalesce: gestures.key(field, final) })
  return (
    <Section id="gradientFill" title={phrase('Gradient Fill')}>
      <Row>
        <span className="photo-props-label">{phrase('Gradient')}</span>
        <SwatchButton
          color={null}
          paint={cssGradient(draft, foreground, background, fill.reverse)}
          className="photo-gradient-chip"
          title={t('gradient.edit')}
          aria-label={t('gradient.edit')}
          disabled={!editGradient}
          onClick={() => {
            if (!editGradient) return
            void editGradient({ title: t('gradient.title'), value: draft, midpoints: true }).then((chosen) => {
              if (!chosen) return
              const engine = toEngine(chosen)
              set({ stops: engine.stops, opacityStops: engine.opacityStops, midpoints: engine.midpoints ?? chosen.midpoints.map(() => 0.5) }, 'stops')
            })
          }}
          data-testid="photo-props-gradient-fill"
        />
        <Checkbox label={phrase('Reverse')} checked={fill.reverse} onChange={(reverse) => set({ reverse }, 'reverse')} testId="photo-props-gradient-reverse" />
      </Row>
      <Row>
        <Choice
          label={phrase('Style')}
          value={fill.style}
          choices={(['linear', 'radial', 'angle', 'reflected', 'diamond'] as const).map((style) => [style, phrase(`${style.charAt(0).toUpperCase()}${style.slice(1)}`)] as const)}
          onChange={(style) => set({ style }, 'style')}
          testId="photo-props-gradient-style"
        />
      </Row>
      <Row>
        <NumberField label={phrase('Angle')} value={Math.round(shownAngle(fill.angle) * 10) / 10} min={-180} max={180} step={0.1} unit="°" onChange={(angle, final) => set({ angle: storedAngle(angle) }, 'angle', final)} testId="photo-props-gradient-angle" />
        <NumberField label={phrase('Scale')} value={Math.round(shownPercent(fill.scale))} min={10} max={1000} unit="%" onChange={(scale, final) => set({ scale: storedRatio(scale) }, 'scale', final)} testId="photo-props-gradient-scale" />
      </Row>
    </Section>
  )
}

/** A type layer's sections (upstream's `type_properties`): Character, Paragraph, and Type Options, shared with the Character and Paragraph panels. */
function TypeProperties({ target }: { target: TypeTarget }) {
  const style = useTypeStyle(target)
  if (!style.layer) return null
  return (
    <>
      <CharacterSection style={style} testId="photo-props-type" />
      <ParagraphSection style={style} testId="photo-props-type" uiId="control:properties.paragraph" />
      <TypeOptionsSection style={style} testId="photo-props-type" />
    </>
  )
}

import { TesseraIcons } from '@kition/base/editor'
import { Checkbox, Choice as KitChoice, IconButton, MenuButton, MenuItem, MenuSeparator, NumberField, Segmented, useEngineQuery, useKitEditor, useUi } from '@kition/base/editor'
import { MenuGroup, SwatchButton } from '@kition/tessera/ui'
import { CROP_RATIOS, cropRatioKey, cropRatioSize, shapeStyle } from '../tools/options'
import { hexOf, toEngine } from '../engineColor'
import { NO_MEASURES, countsOf, type MeasureView } from '../measure/marks'
import { createLive, useLive } from '../panels/live'
import { PatternChoice } from './brushBars'
import { StraightenIcon } from '../tools/icons'
import { useFontChoices } from './typeLayer'
import { useDialogs } from '../dialogs/DialogHost'
import { usePresets } from '../presets/usePresets'
import { useTypeStyle } from '../panels/useTypeStyle'
import { antiAliasChoices } from '../panels/TypeSections'
import { ColorSwatch } from '../panels/PropsParts'
import { ColorWell } from '../color/ColorWell'
import { AngleGradientIcon, DiamondGradientIcon, LinearGradientIcon, RadialGradientIcon, ReflectedGradientIcon } from '../tools/icons'
import { useState, type CSSProperties } from 'react'
import { useGradientEditor } from '../gradient/GradientEditorHost'
import { bakeMidpoints, cssGradient, fromEngine, toEngine as engineGradient, type EngineGradient } from '../gradient/gradient'
import { draftOf } from '../gradient/onCanvas'
import { Act, BlendMode, Check, Choice, FillSampling, Hint, Icon, Icons, Num, Opt, Sep, Toggle, bare, fill, useBar } from './fields'


const AlignCenter = TesseraIcons.TextAlignCenterIcon
const AlignCenterHorizontal = TesseraIcons.AlignCenterHorizontalIcon
const AlignCenterVertical = TesseraIcons.AlignCenterVerticalIcon
const AlignEndHorizontal = TesseraIcons.AlignEndHorizontalIcon
const AlignStartHorizontal = TesseraIcons.AlignStartHorizontalIcon
const AlignEndVertical = TesseraIcons.AlignEndVerticalIcon
const AlignLeft = TesseraIcons.TextAlignStartIcon
const AlignRight = TesseraIcons.TextAlignEndIcon
const AlignStartVertical = TesseraIcons.AlignStartVerticalIcon
const ArrowLeftRight = TesseraIcons.ArrowLeftRightIcon
const Ban = TesseraIcons.BanIcon
const CheckIcon = TesseraIcons.CheckIcon
const Diamond = TesseraIcons.DiamondIcon
const Ellipsis = TesseraIcons.EllipsisIcon
const Eye = TesseraIcons.EyeIcon
const EyeOff = TesseraIcons.EyeOffIcon
const FolderPlus = TesseraIcons.FolderPlusIcon
const Grid3x3 = TesseraIcons.Grid3x3Icon
const Trash = TesseraIcons.TrashIcon
const TextCursor = TesseraIcons.TextCursorIcon


/**
 * The Gradient tool's swatch: the current gradient (the engine's, which both the live and the
 * classic gradient draw with), reversed with Reverse. A click opens the gradient editor on it;
 * OK makes the edited gradient the current one (`gradient.presets.select`). While a gradient fill
 * layer is selected the swatch is that layer's gradient, and OK changes the layer too.
 */
function GradientSwatch() {
  const { phrase, t, query, run } = useKitEditor()
  const { o, foreground, background, gradient } = useBar()
  const editGradient = useGradientEditor()
  const presets = usePresets()
  const current = useEngineQuery<{ current: EngineGradient }>('gradient.presets.list', undefined, presets.version)?.current
  const draft = gradient ? draftOf(gradient) : fromEngine(current ?? { stops: [[0, 'foreground'], [1, 'background']], opacityStops: [] })
  const title = editGradient ? t('gradient.edit') : phrase('The current gradient (pick one in Window › Gradients)')
  return (
    <SwatchButton
      color={null}
      paint={cssGradient(draft, foreground, background, o.reverse)}
      className="photo-gradient-swatch"
      title={title}
      aria-label={title}
      disabled={!editGradient}
      onClick={() => {
        if (!editGradient) return
        void editGradient({ title: t('gradient.title'), value: draft, midpoints: gradient != null }).then(async (chosen) => {
          if (!chosen) return
          const baked = bakeMidpoints(chosen, foreground, background)
          await query('gradient.presets.select', { stops: baked.stops, opacityStops: baked.opacityStops, applyToLayer: false })
          presets.changed()
          if (gradient) await run('gradient.fill.set', { layer: gradient.layer, midpoints: [], ...engineGradient(chosen) })
        })
      }}
      data-testid="photo-gradient-swatch"
    />
  )
}

export function GradientBar() {
  const { phrase, t } = useKitEditor()
  const { o, set } = useBar()
  return (
    <>
      <Opt field="gradientType" option="gradientClassic">
        <KitChoice
          label={phrase('Gradient')}
          quiet
          value={o.gradientClassic ? 'classic' : 'live'}
          choices={[
            ['live', phrase('Gradient')],
            ['classic', phrase('Classic gradient')],
          ]}
          onChange={(value) => set({ gradientClassic: value === 'classic' })}
          testId="photo-option-gradientType"
        />
      </Opt>
      <GradientSwatch />
      <Sep />
      <Icons
        k="gradientStyle"
        label={t('options.gradientStyle')}
        choices={[
          { value: 'linear', icon: LinearGradientIcon, label: phrase('Linear Gradient') },
          { value: 'radial', icon: RadialGradientIcon, label: phrase('Radial Gradient') },
          { value: 'angle', icon: AngleGradientIcon, label: phrase('Angle Gradient') },
          { value: 'reflected', icon: ReflectedGradientIcon, label: phrase('Reflected Gradient') },
          { value: 'diamond', icon: DiamondGradientIcon, label: phrase('Diamond Gradient') },
        ]}
      />
      <Sep />
      <BlendMode k="gradientMode" />
      <Num k="fillOpacity" label={phrase('Opacity')} unit="%" />
      <Check k="reverse" label={phrase('Reverse')} />
      <Check k="dither" label={phrase('Dither')} />
    </>
  )
}

export function BucketBar() {
  const { phrase } = useKitEditor()
  const { o } = useBar()
  return (
    <>
      <Choice
        k="fillSource"
        label={phrase('Fill')}
        choices={[
          ['foreground', phrase('Foreground')],
          ['pattern', phrase('Pattern')],
        ]}
      />
      {o.fillSource === 'pattern' ? <PatternChoice /> : null}
      <Num k="fillOpacity" label={phrase('Opacity')} unit="%" />
      <FillSampling allLayers={phrase('All Layers')} />
    </>
  )
}

export function CropBar() {
  const { phrase, session, t } = useKitEditor()
  const { o, set, crop } = useBar()
  const doc = session.doc
  // The preset's numbers, or the typed ones (upstream shows them in the ratio fields).
  const ratio = cropRatioSize(o.cropRatio, doc?.width ?? 0, doc?.height ?? 0)
  // One number typed with the other still empty: it waits in its field for the second.
  const [half, setHalf] = useState<readonly [number, number] | null>(null)
  const [width, height] = ratio ?? half ?? [0, 0]
  const setRatio = (w: number, h: number) => {
    const whole = w > 0 && h > 0
    setHalf(whole ? null : [w, h])
    set({ cropRatio: cropRatioKey(w, h) })
  }
  const preset = CROP_RATIOS.some(([key]) => key === o.cropRatio)
  const step = Number.isInteger(width) && Number.isInteger(height) ? 1 : 0.01
  return (
    <>
      <Choice k="cropRatio" label={phrase('Ratio')} quiet choices={[...CROP_RATIOS.map(([key, label]) => [key, phrase(label)] as const), ...(preset ? [] : ([[o.cropRatio, o.cropRatio.replace(':', ' : ')]] as const))]} />
      <Opt field="width">
        <NumberField label={bare(phrase('Width'))} value={width} min={0} max={99999} step={step} onChange={(next) => setRatio(next, height)} testId="photo-option-width" />
      </Opt>
      <Icon field="swapSize" icon={ArrowLeftRight} label={phrase('Swaps height and width')} onClick={() => setRatio(height, width)} />
      <Opt field="height">
        <NumberField label={bare(phrase('Height'))} value={height} min={0} max={99999} step={step} onChange={(next) => setRatio(width, next)} testId="photo-option-height" />
      </Opt>
      <Sep />
      <Act field="clear" label={phrase('Clear')} onClick={() => setRatio(0, 0)} />
      <Icon field="straighten" icon={StraightenIcon} label={phrase('Straighten the image by drawing a line on it')} pressed={crop.straightening} onClick={crop.straighten} />
      <Toggle k="cropOverlay" icon={Grid3x3} label={phrase('Set the overlay options for the Crop tool')} />
      <Choice
        k="cropGuide"
        label={t('options.cropGuide')}
        quiet
        disabled={!o.cropOverlay}
        choices={[
          ['thirds', phrase('Rule of Thirds')],
          ['grid', phrase('Grid')],
          ['diagonal', phrase('Diagonal')],
          ['goldenRatio', phrase('Golden Ratio')],
        ]}
      />
      <Check k="deleteCropped" label={phrase('Delete Cropped Pixels')} />
      <span className="photo-options-end">
        <Icon field="cancel" icon={Ban} label={phrase('Cancel current crop operation  (Esc)')} disabled={!crop.proposed} onClick={crop.cancel} />
        <Opt field="commit">
          <IconButton icon={CheckIcon} label={fill(phrase('Commit current crop operation  ({key})'), { key: 'Enter' })} disabled={!crop.proposed} onClick={crop.commit} data-testid="photo-crop-apply" />
        </Opt>
      </span>
    </>
  )
}

const ALIGN_EDGES = [
  ['layer.align.leftEdges', AlignStartVertical, 'Align left edges'],
  ['layer.align.horizontalCenters', AlignCenterVertical, 'Align horizontal centers'],
  ['layer.align.rightEdges', AlignEndVertical, 'Align right edges'],
  ['layer.align.topEdges', AlignStartHorizontal, 'Align top edges'],
  ['layer.align.verticalCenters', AlignCenterHorizontal, 'Align vertical centers'],
  ['layer.align.bottomEdges', AlignEndHorizontal, 'Align bottom edges'],
] as const

export function MoveBar() {
  const { phrase, run, enabled, byId } = useKitEditor()
  const commands = [...byId.values()]
  const section = (prefix: string) =>
    commands
      .filter((command) => command.id.startsWith(prefix))
      .map((command) => <MenuItem key={command.id} label={phrase(command.title)} disabled={!enabled(command.id)} onSelect={() => void run(command.id, {})} testId={`photo-option-${command.id}`} />)
  return (
    <>
      <Check k="autoSelect" label={phrase('Auto-Select:')} />
      <Choice
        k="autoSelectTarget"
        label={phrase('Auto-Select:')}
        quiet
        choices={[
          ['layer', phrase('Layer')],
          ['group', phrase('Group')],
        ]}
      />
      <Sep />
      <Check k="showTransform" label={phrase('Show Transform Controls')} />
      <Sep />
      <Opt field="align">
        <span className="photo-options-group" role="group" aria-label={phrase('Align')}>
          {ALIGN_EDGES.map(([command, icon, label]) => (
            <IconButton key={command} icon={icon} label={phrase(label)} disabled={!enabled(command)} onClick={() => void run(command, {})} data-testid={`photo-option-${command}`} />
          ))}
        </span>
      </Opt>
      <Opt field="alignDistribute">
        <MenuButton trigger={({ open, toggle }) => <IconButton icon={Ellipsis} label={phrase('Align and distribute')} pressed={open} onClick={toggle} data-testid="photo-option-alignDistribute" />}>
          <MenuGroup label={phrase('Align')}>{section('layer.align.')}</MenuGroup>
          <MenuSeparator />
          <MenuGroup label={phrase('Distribute')}>{section('layer.distribute.')}</MenuGroup>
        </MenuButton>
      </Opt>
      <Hint>{phrase('Drag to move the active layer')}</Hint>
    </>
  )
}

export function EyedropperBar() {
  const { phrase, t } = useKitEditor()
  return (
    <>
      <Choice k="sampleSize" label={t('options.sampleSize')} choices={[['point', t('options.pointSample')], ...(['3', '5', '11', '31', '51', '101'] as const).map((n) => [n, t('options.average', { n })] as const)]} />
      <Choice
        k="eyedropperSample"
        label={t('options.sample')}
        choices={[
          ['current', phrase('Current Layer')],
          ['currentAndBelow', phrase('Current & Below')],
          ['all', phrase('All Layers')],
          ['allNoAdjustments', t('options.allNoAdjustments')],
          ['currentAndBelowNoAdjustments', t('options.currentAndBelowNoAdjustments')],
        ]}
      />
      <Sep />
      <Hint>{fill(phrase('Click to sample the foreground colour  ·  {key}-click for background'), { key: 'Alt' })}</Hint>
    </>
  )
}

/**
 * The Type bar (upstream's `type_tool::options_bar`) through the editor's one type style
 * (`useTypeStyle`): with a type layer selected, that layer's style, each change applied to it
 * (a size drag one history step) and kept as the tool's; else, and while new text is typed (the
 * bar's changes are for it), the tool's options and the foreground colour.
 */
export function TypeBar() {
  const { phrase, t, host } = useKitEditor()
  const { tool, o, set, foreground, setForeground, layer, text } = useBar()
  const ui = useUi()
  const denied = host.readOnly || ui.state(`tool:${tool}`).denied
  // A pending draft still owns the bar: later options are for new text, never the old active layer.
  // Text edited on the canvas owns the bar: its selected range (or all its text) takes the changes.
  const style = useTypeStyle({ layer: text.layer ?? (layer?.kind === 'Type' && !text.editing ? layer.id : undefined), options: o, setOptions: set, foreground, setForeground })
  const { layer: target, values, apply } = style
  const { fonts: fontChoices, styles: styleChoices, loading: fontLoading } = useFontChoices(values.font, values.fontStyle)
  return (
    <>
      <Icon field="orientation" icon={TextCursor} label={phrase('Toggle text orientation')} disabled={!target} onClick={() => target && style.setOrientation(!target.vertical)} />
      <Opt field="font" option="font">
        {/* The field shows its family in its own face once the page has it. */}
        <span className="photo-font-choice" style={{ '--photo-font': JSON.stringify(values.font) } as CSSProperties}>
          <KitChoice label={phrase('Font')} quiet value={values.font} choices={fontChoices} onChange={style.setFont} testId="photo-option-font" />
        </span>
        {fontLoading ? (
          <span className="photo-font-loading" role="status" data-testid="photo-font-loading">
            {t('font.loading', { family: fontLoading })}
          </span>
        ) : null}
      </Opt>
      <Opt field="fontStyle" option="fontStyle">
        <KitChoice label={t('options.fontStyle')} quiet value={values.fontStyle} choices={styleChoices} onChange={(fontStyle) => apply({ fontStyle }, 'fontStyle')} testId="photo-option-fontStyle" />
      </Opt>
      <Opt field="fontSize" option="fontSize">
        <NumberField label={phrase('Size')} value={values.size} min={target ? 0.1 : 1} max={1296} step={target ? 0.1 : 1} unit="pt" onChange={(size, final) => apply({ size }, 'size', final)} testId="photo-option-fontSize" />
      </Opt>
      <Opt field="textAntiAlias" option="textAntiAlias">
        <KitChoice label={phrase('Anti-alias')} quiet value={style.antialias} choices={antiAliasChoices(phrase, style.antialias)} onChange={style.setAntialias} testId="photo-option-textAntiAlias" />
      </Opt>
      <Sep />
      <Opt field="textAlign" option="textAlign">
        <Segmented
          label={t('options.textAlign')}
          value={values.align}
          segments={[
            { value: 'left', icon: AlignLeft, label: phrase('Left align text') },
            { value: 'center', icon: AlignCenter, label: phrase('Center text') },
            { value: 'right', icon: AlignRight, label: phrase('Right align text') },
          ]}
          onChange={(align) => apply({ align }, 'align')}
          testId="photo-option-textAlign"
        />
      </Opt>
      <Sep />
      <Opt field="textColor">
        <ColorSwatch label={phrase('Set the text color')} value={values.color} onChange={style.setColor} testId="photo-option-textColor" />
      </Opt>
      {text.editing && !text.submitting ? (
        <span className="photo-options-end">
          <Icon field="cancel" icon={Ban} label={phrase('Cancel any current edits (Esc)')} keepFocus onClick={text.cancel} />
          <Icon field="commit" icon={CheckIcon} label={fill(phrase('Commit any current edits ({key})'), { key: t('type.commitKey') })} keepFocus disabled={denied} onClick={text.commit} />
        </span>
      ) : (
        <>
          <Sep />
          <Hint>{phrase('Click to add text')}</Hint>
        </>
      )}
    </>
  )
}

/**
 * The shape tools. New shapes fill with the foreground colour and stroke with the background
 * colour, as upstream; the chips beside Fill and Stroke set those two.
 */
export function ShapeBar() {
  const { phrase, t } = useKitEditor()
  const { tool, o, foreground, background, setForeground, setBackground } = useBar()
  const presets = useEngineQuery<{ groups: { name: string; shapes: { name: string }[] }[] }>('shape.presets.list')
  const shapes = presets?.groups.flatMap((group) => group.shapes.map((shape) => shape.name)) ?? []
  return (
    <>
      <Opt field="shapeMode">
        <KitChoice label={phrase('Shape')} quiet value="shape" choices={[['shape', phrase('Shape')]]} onChange={() => undefined} testId="photo-option-shapeMode" />
      </Opt>
      <Sep />
      <Check k="shapeFill" label={phrase('Fill')} />
      <Opt field="fillColor">
        <ColorWell value={foreground} label={t('options.fillColor')} disabled={!o.shapeFill} onChange={setForeground} testId="photo-option-fillColor" />
      </Opt>
      <Num k="strokeWidth" label={phrase('Stroke')} unit="px" />
      <Opt field="strokeColor">
        <ColorWell value={background} label={t('options.strokeColor')} disabled={o.strokeWidth <= 0} onChange={setBackground} testId="photo-option-strokeColor" />
      </Opt>
      {tool === 'Rectangle' ? (
        <>
          <Sep />
          <Num k="radius" label={phrase('Radius')} unit="px" />
        </>
      ) : null}
      {tool === 'Polygon' ? (
        <>
          <Sep />
          <Num k="sides" label={phrase('Sides')} />
        </>
      ) : null}
      {tool === 'Line' ? (
        <>
          <Sep />
          <Num k="weight" label={phrase('Weight')} unit="px" />
        </>
      ) : null}
      {tool === 'CustomShape' ? (
        <>
          <Sep />
          <Choice k="customShape" label={t('options.customShape')} choices={(shapes.includes(o.customShape) ? shapes : [o.customShape, ...shapes]).map((name) => [name, phrase(name)] as const)} />
        </>
      ) : null}
    </>
  )
}

export function PenBar() {
  const { phrase, t, run, query, enabled } = useKitEditor()
  const { o, foreground, background, workPath = false } = useBar()
  /** The work path as a shape layer, in the shape tools' colours. */
  const makeShape = async () => {
    const work = await query<{ path?: unknown }>('path.info', { name: 'work' })
    if (work?.path) await run('shape.add', { kind: 'path', path: work.path, ...shapeStyle({ ...o, shapeFill: true }, foreground, background) })
  }
  return (
    <>
      <Choice
        k="penMode"
        label={t('options.penMode')}
        quiet
        choices={[
          ['path', phrase('Path')],
          ['shape', phrase('Shape')],
        ]}
      />
      <Sep />
      <Act field="makeSelection" label={phrase('Selection')} title={phrase('Make Selection')} disabled={!workPath} onClick={() => void run('path.toSelection', { name: 'work' })} />
      <Act field="makeMask" label={phrase('Mask')} title={phrase('Create Vector Mask')} disabled={!workPath || !enabled('layer.vectorMask.fromPath')} onClick={() => void run('layer.vectorMask.fromPath', { name: 'work' })} />
      <Act field="makeShape" label={phrase('Shape')} title={t('path.makeShape')} disabled={!workPath} onClick={() => void makeShape()} />
      <Sep />
      <Hint>{phrase('Click: corner · Drag: smooth · Click first point: close · Backspace: undo a point · Enter or Esc: finish')}</Hint>
    </>
  )
}

export function PathSelectionBar() {
  const { phrase } = useKitEditor()
  const { tool } = useBar()
  if (tool === 'DirectSelection') return <Hint>{fill(phrase('Click: select anchor · Drag: move anchor, handle or segment · {shift}-click: add · {alt}-click: whole subpath'), { shift: 'Shift', alt: 'Alt' })}</Hint>
  return <Hint>{phrase("Drag to move the active shape's path or the Work Path")}</Hint>
}

/** Hand and Zoom: Fit Screen, Fill Screen and 100 % (Zoom adds Scrubby Zoom first, as upstream). */
export function ViewBar() {
  const { phrase } = useKitEditor()
  const { tool, view } = useBar()
  return (
    <>
      {tool === 'Zoom' ? (
        <>
          <Check k="scrubbyZoom" label={phrase('Scrubby Zoom')} />
          <Hint>{fill(phrase('Click to zoom in  ·  {key}-click to zoom out  ·  drag right/left to zoom in/out'), { key: 'Alt' })}</Hint>
        </>
      ) : (
        <Hint>{phrase('Drag to pan  ·  hold Space with any tool')}</Hint>
      )}
      <Act field="fitScreen" label={phrase('Fit Screen')} onClick={view.fit} />
      <Act field="fillScreen" label={phrase('Fill Screen')} onClick={view.fill} />
      <Act field="actualPixels" label="100%" onClick={view.actual} />
    </>
  )
}

const NO_SLICE = createLive<MeasureView>(NO_MEASURES)

/** Slice Select's bar: the chosen slice's place and size, live while it is dragged, what can be done with it, and whether the automatic slices show. */
function SliceSelectBar() {
  const { t, phrase, run } = useKitEditor()
  const { measures = NO_SLICE } = useBar()
  const dialogs = useDialogs()
  const view = useLive(measures)
  const chosen = view.slices.find((slice) => slice.number === view.chosen)
  const number = chosen?.number
  return (
    <>
      {chosen ? (
        <>
          <Readout tool="slice" name="X" value={String(chosen.frame.x)} />
          <Readout tool="slice" name="Y" value={String(chosen.frame.y)} />
          <Readout tool="slice" name="W" value={String(chosen.frame.width)} />
          <Readout tool="slice" name="H" value={String(chosen.frame.height)} />
          <Sep />
        </>
      ) : null}
      <Act field="sliceOptions" label={phrase('Slice Options…')} disabled={!chosen} onClick={() => dialogs.open('slice.set', { ...chosen?.texts, number })} />
      <Act field="slicePromote" label={phrase('Promote')} disabled={!chosen || chosen.origin === 'user'} onClick={() => void run('slice.promote', { number })} />
      <Act field="sliceDivide" label={phrase('Divide…')} disabled={!chosen} onClick={() => dialogs.open('slice.divide', { number })} />
      <Act field="sliceDelete" label={phrase('Delete')} disabled={!chosen || chosen.origin === 'auto'} onClick={() => void run('slice.delete', { number }).then((ran) => ran && measures.set({ ...measures.get(), chosen: null }))} />
      <Sep />
      <Opt field="hideAutoSlices">
        <Checkbox label={phrase('Hide Auto Slices')} checked={view.autoHidden} onChange={(autoHidden) => measures.set({ ...measures.get(), autoHidden })} testId="photo-option-hideAutoSlices" />
      </Opt>
      <Hint>{t('slice.hint')}</Hint>
    </>
  )
}

/** One of a measuring bar's numbers with its letter. */
function Readout({ tool, name, value }: { tool: 'ruler' | 'slice'; name: string; value: string }) {
  return (
    <span className="photo-readout" data-testid={`photo-${tool}-${name}`}>
      <span className="photo-options-label">{name}</span> {value}
    </span>
  )
}

type RulerInfo = { info?: { x: number; y: number; width: number; height: number; angle: number; l1: number; l2?: number } }

/** The Ruler's bar: where its line starts, how far it runs, its angle and its length. */
function RulerBar() {
  const { phrase, run, enabled } = useKitEditor()
  const info = useEngineQuery<RulerInfo>('image.analysis.rulerTool')?.info
  const value = (n: number | undefined) => (n === undefined ? '–' : String(Math.round(n * 100) / 100))
  const readout = (name: string, n: number | undefined, unit = '') => <Readout tool="ruler" name={name} value={`${value(n)}${n === undefined ? '' : unit}`} />
  return (
    <>
      {readout('X', info?.x)}
      {readout('Y', info?.y)}
      {readout('W', info?.width)}
      {readout('H', info?.height)}
      {readout('A', info?.angle, '°')}
      {readout('L1', info?.l1)}
      {info?.l2 === undefined ? null : readout('L2', info.l2)}
      <Sep />
      <Act field="straightenLayer" label={phrase('Straighten Layer')} disabled={!info || !enabled('image.analysis.straightenLayer')} onClick={() => void run('image.analysis.straightenLayer', {})} />
      <Act field="clear" label={phrase('Clear')} disabled={!info} onClick={() => void run('image.analysis.rulerTool', { clear: true })} />
    </>
  )
}

/** The Count tool's bar: how many marks there are, the group a click adds to and how it shows. */
function CountBar() {
  const { phrase, run, t } = useKitEditor()
  const answer = useEngineQuery<{ total: number; activeGroup: number }>('image.analysis.countTool')
  const groups = countsOf(answer)
  const active = Math.min(answer?.activeGroup ?? 0, Math.max(0, groups.length - 1))
  const group = groups[active]
  const change = (patch: Record<string, unknown>) => void run('count.setGroup', { group: active, ...patch })
  return (
    <>
      <span className="photo-readout" data-testid="photo-count-total">
        {fill(phrase('Count: {n}'), { n: String(answer?.total ?? 0) })}
      </span>
      <Sep />
      {group ? (
        <>
          <Opt field="countGroup">
            <KitChoice label={t('count.group')} quiet value={String(active)} choices={groups.map((item, index) => [String(index), item.name] as const)} onChange={(index) => void run('count.setGroup', { group: Number(index), active: true })} testId="photo-option-countGroup" />
          </Opt>
          <Icon field="countGroupShown" icon={group.hidden ? EyeOff : Eye} label={phrase('Toggle count group visibility')} onClick={() => change({ hidden: !group.hidden })} />
          <Opt field="countGroupColor">
            <ColorWell value={hexOf(toEngine(group.color)) ?? '#ff0000'} label={t('count.groupColor')} onChange={(color, final) => void (final && change({ color: toEngine(color) }))} testId="photo-option-countGroupColor" />
          </Opt>
          <Icon field="countGroupDelete" icon={Trash} label={phrase('Delete count group')} onClick={() => void run('count.deleteGroup', { group: active })} />
        </>
      ) : null}
      <Icon field="countGroupNew" icon={FolderPlus} label={phrase('Create a new count group')} onClick={() => void run('count.newGroup', {})} />
      {group ? (
        <>
          <Sep />
          <Opt field="markerSize">
            <NumberField label={phrase('Marker Size')} value={group.markerSize} min={1} max={10} step={1} onChange={(markerSize, final) => void (final && change({ markerSize: Math.round(markerSize) }))} testId="photo-option-markerSize" />
          </Opt>
          <Opt field="labelSize">
            <NumberField label={phrase('Label Size')} value={group.labelSize} min={8} max={72} step={1} onChange={(labelSize, final) => void (final && change({ labelSize: Math.round(labelSize) }))} testId="photo-option-labelSize" />
          </Opt>
        </>
      ) : null}
      <Sep />
      <Act field="clear" label={phrase('Clear')} disabled={!group?.points.length} onClick={() => void run('count.clear', {})} />
      <Hint>{t('count.hint')}</Hint>
    </>
  )
}

/** The Ruler, Count, Note, and Slice tools (upstream's `analysis_ui` and `slice_ui` bars). */
export function MeasureBar() {
  const { phrase, run, enabled, t } = useKitEditor()
  const { tool, o, set } = useBar()
  const button = (field: 'slicesFromGuides', label: string, command: string, params: Record<string, unknown> = {}) => (
    <Act field={field} label={label} disabled={!enabled(command)} onClick={() => void run(command, params)} />
  )
  switch (tool) {
    case 'Ruler':
      return <RulerBar />
    case 'Count':
      return <CountBar />
    case 'Note':
      // A click starts a comment thread; its note in a PSD shows this colour.
      return (
        <Opt field="noteColor" option="noteColor">
          <span className="photo-options-label">{phrase('Color:')}</span>
          <ColorWell value={o.noteColor} label={bare(phrase('Color:'))} onChange={(noteColor) => set({ noteColor })} testId="photo-option-noteColor" />
        </Opt>
      )
    case 'Slice':
      return (
        <>
          <Hint>{phrase('Style: Normal')}</Hint>
          <Sep />
          {button('slicesFromGuides', phrase('Slices From Guides'), 'slice.fromGuides')}
        </>
      )
    case 'SliceSelect':
      return <SliceSelectBar />
    default:
      return null
  }
}

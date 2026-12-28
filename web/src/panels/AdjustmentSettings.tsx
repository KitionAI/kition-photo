import { useEffect, useState } from 'react'
import { Button, Checkbox, Choice, Hint, NumberField, toast, useEngineQuery, useHostPick, useKitEditor } from '@kition/base/editor'
import { SwatchButton } from '@kition/tessera/ui'
import type { PhotoLayer } from '../photo'
import { hexOf, toEngine } from '../engineColor'
import { shownPercent, storedRatio } from '../percent'
import { useGestures } from './gesture'
import { ColorSwatch, Row } from './PropsParts'
import { CurvesEditor, LevelsEditor, type Histograms } from '../dialogs/ToneEditors'
import { fromEngineCurve, levelsFrom, RGB_CHANNELS, toEngineCurve, type RgbChannel } from '../dialogs/levels'
import { PHOTO_FILTERS } from '../photoFilters'
import { useGradientEditor } from '../gradient/GradientEditorHost'
import { bakeMidpoints, cssGradient, fromEngine } from '../gradient/gradient'

/**
 * An adjustment layer's settings in the Properties panel (upstream `adjust_editors::layer_editor`
 * and `adjust_ui`'s Selective Color and Color Lookup editors), as slider rows, drop-downs, and
 * check boxes: each change runs `layer.setAdjustment` with only what changed (the engine merges it
 * over the layer's settings), one history step per gesture. Levels and Curves use the editors of
 * their dialogs (`dialogs/ToneEditors.tsx`: the histogram, Levels' handles, the Curves graph), and
 * Gradient Map's gradient opens the gradient editor. The hue-range bar comes in a later version.
 * `AdjustmentFields` is the settings alone: the dialogs of Channel Mixer, Gradient Map and
 * Selective Color show the same ones (`dialogs/AdjustmentDialogs.tsx`).
 */

type Params = Record<string, unknown>
/** One change: what it sets, the field it came from, and whether the gesture ends with it. */
type Set = (patch: Params, field: string, final: boolean) => void

const num = (value: unknown, fallback: number) => (typeof value === 'number' && Number.isFinite(value) ? value : fallback)
const nums = (value: unknown, fallback: readonly number[]) => fallback.map((item, index) => num(Array.isArray(value) ? value[index] : undefined, item))
const obj = (value: unknown): Params => (value && typeof value === 'object' && !Array.isArray(value) ? (value as Params) : {})
const flag = (value: unknown, fallback: boolean) => (typeof value === 'boolean' ? value : fallback)

/** The hue ranges (upstream `RANGE_LABELS`), and Selective Color's, which adds the tones. */
const HUE_RANGES = [
  ['reds', 'Reds'],
  ['yellows', 'Yellows'],
  ['greens', 'Greens'],
  ['cyans', 'Cyans'],
  ['blues', 'Blues'],
  ['magentas', 'Magentas'],
] as const
const COLOR_RANGES = [...HUE_RANGES, ['whites', 'Whites'], ['neutrals', 'Neutrals'], ['blacks', 'Blacks']] as const

/** Black & White's default weights, ratios (`adjust_params::BW_DEFAULTS`). */
const BW_DEFAULTS = [0.4, 0.6, 0.4, 0.6, 0.2, 0.8]

type Stop = [number, string]

/** Gradient Map's presets (upstream `gradient_map`); Foreground to Background takes the editor's colours. */
function gradientPresets(foreground: string, background: string): (readonly [string, Stop[]])[] {
  return [
    ['Black, White', [[0, '#000000'], [1, '#ffffff']]],
    ['Foreground to Background', [[0, foreground], [1, background]]],
    ['Violet, Orange', [[0, '#290a59'], [1, '#ff7c00']]],
    ['Blue, Red, Yellow', [[0, '#0a00b2'], [0.5, '#ff0000'], [1, '#fffc00']]],
    ['Copper', [[0, '#97461a'], [0.4, '#fbd8c5'], [0.7, '#6c2e16'], [1, '#efdbcd']]],
  ]
}

/**
 * A numeric setting: a slider row (upstream's `slider_row`), or with `track={false}` a bare
 * scrubbable field (upstream's `value_field`, as Levels' numbers); a drag is one history step.
 */
function Field({ field, label, value, min, max, step = 1, unit, track = true, set, patch }: { field: string; label: string; value: number; min: number; max: number; step?: number; unit?: string; track?: boolean; set: Set; patch: (value: number) => Params }) {
  return <NumberField label={label} value={value} min={min} max={max} step={step} unit={unit} track={track} onChange={(next, final) => set(patch(next), field, final)} testId={`photo-adjustment-${field}`} />
}

/** A colour setting: one picker session is one history step. */
function Swatch({ field, label, value, disabled, set, patch }: { field: string; label: string; value: string; disabled?: boolean; set: Set; patch: (value: string) => Params }) {
  return <ColorSwatch label={label} value={value} disabled={disabled} onChange={(next, final) => set(patch(next), field, final)} testId={`photo-adjustment-${field}`} />
}

export function AdjustmentSettings({ layer, foreground, background }: { layer: PhotoLayer; foreground: string; background: string }) {
  const { run } = useKitEditor()
  const gestures = useGestures(`adjustment-${layer.id}`)
  /** Runs one change; a gesture's changes (and a picker's ending, `{}`) share its key. */
  const set: Set = (patch, field, final) => {
    const coalesce = gestures.key(field, final)
    if (Object.keys(patch).length) void run('layer.setAdjustment', { layer: layer.id, ...patch, coalesce })
  }
  return <AdjustmentFields kind={layer.adjustment?.kind ?? ''} params={layer.adjustment?.params ?? {}} lookup={layer.adjustment?.lookup ?? ''} set={set} foreground={foreground} background={background} />
}

/**
 * The settings of an adjustment of `kind` whose values are `params`; each change goes to `set`.
 * `live`: the gradient shows as it is edited (a dialog's preview, which leaves no history steps).
 */
export function AdjustmentFields({ kind, params: p, lookup = '', live = false, set, foreground, background }: { kind: string; params: Params; lookup?: string; live?: boolean; set: Set; foreground: string; background: string }) {
  const { phrase, t } = useKitEditor()
  const editGradient = useGradientEditor()
  const [range, setRange] = useState(0)
  const [tone, setTone] = useState('midtones')
  const [output, setOutput] = useState(0)
  const [selective, setSelective] = useState(0)
  const [channel, setChannel] = useState<RgbChannel>('rgb')
  const [useColor, setUseColor] = useState<boolean | null>(null)
  const histograms = useHistograms(kind === 'levels' || kind === 'curves')
  const check = (field: string, label: string, checked: boolean, patch: (on: boolean) => Params) => (
    <Checkbox label={label} checked={checked} onChange={(on) => set(patch(on), field, true)} testId={`photo-adjustment-${field}`} />
  )
  const field = (key: string, label: string, min: number, max: number, fallback: number, unit?: string, step?: number, track?: boolean) => (
    <Field key={key} field={key} label={label} value={num(p[key], fallback)} min={min} max={max} step={step} unit={unit} track={track} set={set} patch={(value) => ({ [key]: value })} />
  )
  /** A setting the engine keeps as a ratio, shown in percent (`percent.ts`); `min`, `max` in percent, `fallback` a ratio. */
  const ratioField = (key: string, label: string, min: number, max: number, fallback: number) => (
    <Field key={key} field={key} label={label} value={shownPercent(num(p[key], fallback))} min={min} max={max} unit="%" set={set} patch={(value) => ({ [key]: storedRatio(value) })} />
  )

  switch (kind) {
    case 'brightnessContrast': {
      const legacy = flag(p.legacy, false)
      const contrast = num(p.contrast, 0)
      return (
        <div className="photo-props-fields">
          {field('brightness', phrase('Brightness'), -150, 150, 0)}
          {field('contrast', phrase('Contrast'), legacy ? -100 : -50, 100, 0)}
          {check('legacy', phrase('Use Legacy'), legacy, (on) => (on ? { legacy: true } : { legacy: false, contrast: Math.max(-50, contrast) }))}
        </div>
      )
    }
    case 'levels':
      // Every channel goes with each change: the engine merges, so a channel set back to its identity must say so.
      return (
        <div className="photo-props-fields">
          <LevelsEditor levels={levelsFrom(p)} channel={channel} onChannel={setChannel} histograms={histograms} onChange={(next, final) => set({ ...next.rgb, red: next.red, green: next.green, blue: next.blue }, `levels-${channel}`, final)} testId="photo-adjustment" />
        </div>
      )
    case 'curves': {
      const curves = { rgb: fromEngineCurve(p.points), red: fromEngineCurve(p.red), green: fromEngineCurve(p.green), blue: fromEngineCurve(p.blue) }
      return (
        <div className="photo-props-fields">
          <CurvesEditor
            curves={curves}
            channel={channel}
            onChannel={setChannel}
            histograms={histograms}
            onChange={(next, final) => set({ points: toEngineCurve(next.rgb), red: toEngineCurve(next.red), green: toEngineCurve(next.green), blue: toEngineCurve(next.blue) }, `curves-${channel}`, final)}
            testId="photo-adjustment"
          />
        </div>
      )
    }
    case 'exposure':
      return (
        <div className="photo-props-fields">
          {field('exposure', phrase('Exposure'), -20, 20, 0, undefined, 0.01)}
          {field('offset', phrase('Offset'), -0.5, 0.5, 0, undefined, 0.0001)}
          {field('gamma', phrase('Gamma Correction'), 0.01, 9.99, 1, undefined, 0.01)}
        </div>
      )
    case 'vibrance':
      return (
        <div className="photo-props-fields">
          {ratioField('vibrance', phrase('Vibrance'), -100, 100, 0)}
          {ratioField('saturation', phrase('Saturation'), -100, 100, 0)}
        </div>
      )
    case 'hueSaturation': {
      const colorize = flag(p.colorize, false)
      const at = colorize ? 0 : range
      const key = at === 0 ? null : HUE_RANGES[at - 1][0]
      const values = key ? obj(p[key]) : p
      const sub = (name: string, ratio = false) => (shown: number) => {
        const value = ratio ? storedRatio(shown) : shown
        return key ? { [key]: { [name]: value } } : { [name]: value }
      }
      const hue = num(p.hue, 0)
      return (
        <div className="photo-props-fields">
          <Choice
            label={phrase('Master')}
            quiet
            value={String(at)}
            choices={[['0', phrase('Master')], ...HUE_RANGES.map(([, label], index) => [String(index + 1), phrase(label)] as const)]}
            disabled={colorize}
            onChange={(value) => setRange(Number(value))}
            testId="photo-adjustment-range"
          />
          <Field field={`${key ?? 'master'}-hue`} label={phrase('Hue')} value={num(values.hue, 0)} min={colorize ? 0 : -180} max={colorize ? 360 : 180} unit="°" set={set} patch={sub('hue')} />
          <Field field={`${key ?? 'master'}-saturation`} label={phrase('Saturation')} value={shownPercent(num(values.saturation, 0))} min={colorize ? 0 : -100} max={100} unit="%" set={set} patch={sub('saturation', true)} />
          <Field field={`${key ?? 'master'}-lightness`} label={phrase('Lightness')} value={shownPercent(num(values.lightness, 0))} min={-100} max={100} unit="%" set={set} patch={sub('lightness', true)} />
          {check('colorize', phrase('Colorize'), colorize, (on) =>
            on ? { colorize: true, hue: ((hue % 360) + 360) % 360, saturation: Math.max(0.25, num(p.saturation, 0.25)) } : { colorize: false, hue: hue > 180 ? hue - 360 : hue },
          )}
        </div>
      )
    }
    case 'colorBalance': {
      const values = nums(p[tone], [0, 0, 0])
      const axes = ['Cyan  ·  Red', 'Magenta  ·  Green', 'Yellow  ·  Blue']
      return (
        <div className="photo-props-fields">
          <Choice
            label={phrase('Tone:').replace(/[:：]\s*$/, '')}
            value={tone}
            choices={[
              ['shadows', phrase('Shadows')],
              ['midtones', phrase('Midtones')],
              ['highlights', phrase('Highlights')],
            ]}
            onChange={setTone}
            testId="photo-adjustment-tone"
          />
          {axes.map((label, index) => (
            <Field key={label} field={`${tone}-${index}`} label={phrase(label)} value={values[index]} min={-100} max={100} set={set} patch={(value) => ({ [tone]: values.map((item, at) => (at === index ? value : item)) })} />
          ))}
          {check('preserveLuminosity', phrase('Preserve Luminosity'), flag(p.preserveLuminosity, true), (on) => ({ preserveLuminosity: on }))}
        </div>
      )
    }
    case 'blackWhite': {
      const tint = flag(p.tint, false)
      return (
        <div className="photo-props-fields">
          {HUE_RANGES.map(([key, label], index) => ratioField(key, phrase(label), -200, 300, BW_DEFAULTS[index]))}
          <Row>
            {check('tint', phrase('Tint'), tint, (on) => ({ tint: on }))}
            <Swatch field="tintColor" label={phrase('Tint')} value={hexOf(p.tintColor) ?? '#e1d3b3'} disabled={!tint} set={set} patch={(value) => ({ tintColor: toEngine(value) })} />
            <Button onClick={() => set(Object.fromEntries(HUE_RANGES.map(([key], index) => [key, BW_DEFAULTS[index]])), 'default', true)} data-testid="photo-adjustment-default">
              {phrase('Default')}
            </Button>
          </Row>
        </div>
      )
    }
    case 'photoFilter': {
      const color = hexOf(p.color) ?? '#ec8a00'
      const preset = PHOTO_FILTERS.find(([, , value]) => value === color)?.[0] ?? null
      const byColor = useColor ?? preset == null
      return (
        <div className="photo-props-fields">
          <Row>
            <Choice
              label={phrase('Filter:').replace(/[:：]\s*$/, '')}
              value={byColor ? 'color' : (preset ?? 'custom')}
              choices={[...(preset ? [] : ([['custom', phrase('Custom')]] as const)), ...PHOTO_FILTERS.map(([id, label]) => [id, phrase(label)] as const), ['color', phrase('Color:').replace(/[:：]\s*$/, '')]]}
              onChange={(value) => {
                setUseColor(value === 'color')
                if (value !== 'color' && value !== 'custom') set({ filter: value }, 'filter', true)
              }}
              testId="photo-adjustment-filter"
            />
            <Swatch field="color" label={phrase('Color:').replace(/[:：]\s*$/, '')} value={color} disabled={!byColor} set={set} patch={(value) => ({ color: toEngine(value) })} />
          </Row>
          {ratioField('density', phrase('Density'), 0, 100, 0.25)}
          {check('preserveLuminosity', phrase('Preserve Luminosity'), flag(p.preserveLuminosity, true), (on) => ({ preserveLuminosity: on }))}
        </div>
      )
    }
    case 'channelMixer': {
      const mono = flag(p.monochrome, false)
      const out = mono ? 0 : Math.min(output, 2)
      const key = mono ? 'gray' : (['red', 'green', 'blue'] as const)[out]
      const identity = mono ? [0.4, 0.4, 0.2, 0] : [0, 1, 2].map((index) => (index === out ? 1 : 0)).concat(0)
      // The engine keeps each source as a ratio (1 is 100%); the fields show percent.
      const row = nums(p[key] ?? (mono ? p.red : undefined), identity).map(shownPercent)
      const patch = (index: number) => (value: number) => ({ [key]: row.map((item, at) => storedRatio(at === index ? value : item)) })
      const total = row[0] + row[1] + row[2]
      return (
        <div className="photo-props-fields">
          <Choice
            label={phrase('Output Channel:').replace(/[:：]\s*$/, '')}
            value={String(out)}
            choices={mono ? [['0', phrase('Gray')]] : [['0', phrase('Red')], ['1', phrase('Green')], ['2', phrase('Blue')]]}
            onChange={(value) => setOutput(Number(value))}
            testId="photo-adjustment-output"
          />
          {['Red', 'Green', 'Blue'].map((label, index) => (
            <Field key={label} field={`${key}-${index}`} label={phrase(label)} value={row[index]} min={-200} max={200} unit="%" set={set} patch={patch(index)} />
          ))}
          <Row>
            <span className="photo-props-label">{phrase('Total:')}</span>
            <span className="photo-props-value" data-warn={total > 100}>{`${total > 0 ? '+' : ''}${Math.round(total)}%`}</span>
          </Row>
          <Field field={`${key}-3`} label={phrase('Constant')} value={row[3]} min={-200} max={200} unit="%" set={set} patch={patch(3)} />
          {check('monochrome', phrase('Monochrome'), mono, (on) => ({ monochrome: on }))}
        </div>
      )
    }
    case 'invert':
      return <Hint>{phrase('Invert has no settings.')}</Hint>
    case 'posterize':
      return <div className="photo-props-fields">{field('levels', phrase('Levels'), 2, 255, 4)}</div>
    case 'threshold':
      return <div className="photo-props-fields">{field('level', phrase('Threshold Level'), 1, 255, 128)}</div>
    case 'gradientMap': {
      const reverse = flag(p.reverse, false)
      const presets = gradientPresets(foreground, background)
      const engineStops = (stops: readonly Stop[]) => stops.map(([at, color]): [number, ReturnType<typeof toEngine>] => [at, toEngine(color)])
      // The engine's stops are [location, colour object]; without any it maps black to white.
      const kept = Array.isArray(p.stops) && p.stops.length >= 2 ? (p.stops as ReturnType<typeof engineStops>) : engineStops(presets[0][1])
      const draft = fromEngine({ stops: kept, opacityStops: [[0, 1], [1, 1]] })
      const apply = (next: typeof draft) => set({ stops: bakeMidpoints(next, foreground, background).stops.map(([at, color]) => [at, typeof color === 'string' ? toEngine(color) : color]) }, 'stops', true)
      return (
        <div className="photo-props-fields">
          <Choice
            label={phrase('Preset:').replace(/[:：]\s*$/, '')}
            value="custom"
            choices={[['custom', phrase('Custom')], ...presets.map(([label], index) => [String(index), phrase(label)] as const)]}
            onChange={(value) => {
              const chosen = presets[Number(value)]
              if (chosen) set({ stops: engineStops(chosen[1]) }, 'preset', true)
            }}
            testId="photo-adjustment-preset"
          />
          <SwatchButton
            color={null}
            paint={cssGradient(draft, foreground, background, reverse)}
            className="photo-gradient-preview"
            title={t('gradient.edit')}
            aria-label={t('gradient.edit')}
            disabled={!editGradient}
            onClick={() => {
              if (!editGradient) return
              void editGradient({ title: t('gradient.title'), value: draft, midpoints: false, onLive: live ? apply : undefined }).then((chosen) => {
                if (chosen) apply(chosen)
                else if (live) apply(draft)
              })
            }}
            data-testid="photo-adjustment-gradient"
          />
          <Row>
            {check('reverse', phrase('Reverse'), reverse, (on) => ({ reverse: on }))}
            {check('dither', phrase('Dither'), flag(p.dither, false), (on) => ({ dither: on }))}
          </Row>
        </div>
      )
    }
    case 'selectiveColor': {
      const [key, label] = COLOR_RANGES[selective]
      const values = nums(p[key], [0, 0, 0, 0])
      return (
        <div className="photo-props-fields">
          <Choice label={phrase('Colors')} value={key} choices={COLOR_RANGES.map(([value, name]) => [value, phrase(name)] as const)} onChange={(value) => setSelective(COLOR_RANGES.findIndex(([item]) => item === value))} testId="photo-adjustment-colors" />
          {['Cyan', 'Magenta', 'Yellow', 'Black'].map((name, index) => (
            <Field key={`${label}-${name}`} field={`${key}-${index}`} label={phrase(name)} value={shownPercent(values[index])} min={-100} max={100} unit="%" set={set} patch={(value) => ({ [key]: values.map((item, at) => (at === index ? storedRatio(value) : item)) })} />
          ))}
          <Choice
            label={phrase('Method')}
            value={p.method === 'absolute' ? 'absolute' : 'relative'}
            choices={[
              ['relative', phrase('Relative')],
              ['absolute', phrase('Absolute')],
            ]}
            onChange={(method) => set({ method }, 'method', true)}
            testId="photo-adjustment-method"
          />
        </div>
      )
    }
    case 'colorLookup':
      return <ColorLookupSettings lookup={lookup} params={p} set={set} />
    default:
      // An adjustment kept as imported (upstream `Unsupported`): nothing to edit.
      return <Hint>{t('properties.unsupported')}</Hint>
  }
}

/**
 * The image's histogram per channel for Levels and Curves, read once when the section opens (the
 * engine's `histogram` extra, as the Histogram panel reads it).
 */
function useHistograms(wanted: boolean): Histograms | null {
  const { session } = useKitEditor()
  const doc = session.doc
  const [shown, setShown] = useState<Histograms | null>(null)
  useEffect(() => {
    if (!wanted || !doc) return undefined
    let stale = false
    void Promise.all(RGB_CHANNELS.map((channel) => doc.invoke<Uint32Array>('histogram', channel).catch(() => null))).then((bins) => {
      if (stale) return
      const out: Histograms = {}
      RGB_CHANNELS.forEach((channel, index) => {
        if (bins[index]) out[channel] = bins[index]
      })
      setShown(out)
    })
    return () => {
      stale = true
    }
  }, [wanted, doc])
  return shown
}

/** The largest look file the editor reads (a 65-point .cube is about 9 MB). */
const LUT_LIMIT = 32 * 1024 * 1024

/**
 * Color Lookup (upstream `adjust_ui::color_lookup_editor`): a built-in look, or a look file from
 * the workspace through the host (`host/pick`, then `host/read`; upstream's path field), and the
 * interpolation and dithering.
 */
function ColorLookupSettings({ lookup, params, set }: { lookup: string; params: Params; set: Set }) {
  const { phrase, t } = useKitEditor()
  const looks = useEngineQuery<{ id: string; label: string }[]>('image.adjustments.listColorLookups') ?? []
  const files = useHostPick()
  const current = lookup ? (looks.find((look) => look.label === lookup)?.id ?? 'custom') : 'none'
  const load = async () => {
    const file = await files.pick('colorLookup', ['cube', '3dl', 'look', 'csp'])
    if (!file) return
    if (file.bytes.byteLength > LUT_LIMIT) {
      toast('warning', t('properties.lutTooLarge', { name: file.name, mb: Math.round(LUT_LIMIT / 1024 / 1024) }))
      return
    }
    set({ data: new TextDecoder('utf-8', { fatal: false }).decode(file.bytes), fileName: file.name }, 'lutFile', true)
  }
  return (
    <div className="photo-props-fields">
      <Row>
        <Choice
          label={phrase('3D LUT File')}
          value={current}
          choices={[['none', phrase('Load 3D LUT…')], ...looks.map((look) => [look.id, phrase(look.label)] as const), ...(current === 'custom' ? ([['custom', lookup]] as const) : [])]}
          onChange={(lut) => {
            if (lut !== 'custom' && lut !== current) set({ lut }, 'lut', true)
          }}
          testId="photo-adjustment-lut"
        />
        {/* A workspace file stands in for upstream's path field, when the host lets the editor pick one. */}
        {files.can ? (
          <Button onClick={() => void load()} data-testid="photo-adjustment-lutFile">
            {phrase('Load')}
          </Button>
        ) : null}
      </Row>
      <Choice
        label={phrase('Interpolation')}
        value={params.interpolation === 'tetrahedral' ? 'tetrahedral' : 'trilinear'}
        choices={[
          ['trilinear', phrase('Trilinear')],
          ['tetrahedral', phrase('Tetrahedral')],
        ]}
        onChange={(interpolation) => set({ interpolation }, 'interpolation', true)}
        testId="photo-adjustment-interpolation"
      />
      <Checkbox label={phrase('Dither')} checked={flag(params.dither, false)} onChange={(dither) => set({ dither }, 'dither', true)} testId="photo-adjustment-dither" />
    </div>
  )
}

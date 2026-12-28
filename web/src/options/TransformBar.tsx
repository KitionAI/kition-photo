import { BarSeparator, Checkbox, Choice, IconButton, NumberField, TesseraIcons, useKitEditor } from '@kition/base/editor'
import { optionLabel } from '../dialogs/labels'
import { SplitWarpBothIcon, SplitWarpLevelIcon, SplitWarpUprightIcon } from '../tools/icons'
import { WARP_STYLES, gridName, type SplitKind, type WarpStyle } from '../tools/canvas/warp'
import type { TransformBar as Transform } from './bar'
import type { OptionControl } from './controls'
import { Opt, bare } from './fields'

const round = (value: number) => Math.round(value * 100) / 100

/** The largest document side: how far the reference point goes, and how large a typed scale makes the layer. */
const LARGEST_PX = 300_000

const SPLITS: readonly (readonly [SplitKind, typeof SplitWarpBothIcon, string])[] = [
  ['crosswise', SplitWarpBothIcon, 'Split Warp Crosswise'],
  ['vertically', SplitWarpUprightIcon, 'Split Warp Vertically'],
  ['horizontally', SplitWarpLevelIcon, 'Split Warp Horizontally'],
]

/** One number of the bar. */
function Field({ field, name, value, min, max, step = 1, unit, onChange }: { field: OptionControl; name: string; value: number; min: number; max: number; step?: number; unit: string; onChange: (value: number) => void }) {
  const { t } = useKitEditor()
  return (
    <Opt field={field}>
      <NumberField label={bare(t(`transform.${name}`))} value={round(value)} min={min} max={max} step={step} unit={unit} onChange={onChange} testId={`photo-transform-${name}`} />
    </Opt>
  )
}

/** The box's numbers: the reference point, W and H in % of the layer's (linked, they change together), the angle, and how new pixels are made. */
function BoxFields({ transform }: { transform: Transform }) {
  const { t, phrase } = useKitEditor()
  const { fields, set: change, linked, link } = transform
  return (
    <>
      <Field field="transformX" name="x" value={fields.x} min={-LARGEST_PX} max={LARGEST_PX} unit="px" onChange={(x) => change({ x })} />
      <Field field="transformY" name="y" value={fields.y} min={-LARGEST_PX} max={LARGEST_PX} unit="px" onChange={(y) => change({ y })} />
      <BarSeparator />
      <Field field="transformW" name="w" value={fields.w} min={-100000} max={100000} unit="%" onChange={(w) => change({ w })} />
      <Opt field="transformLink">
        <IconButton icon={linked ? TesseraIcons.LinkIcon : TesseraIcons.UnlinkIcon} label={t('transform.link')} pressed={linked} onClick={() => link(!linked)} data-testid="photo-transform-link" />
      </Opt>
      <Field field="transformH" name="h" value={fields.h} min={-100000} max={100000} unit="%" onChange={(h) => change({ h })} />
      <BarSeparator />
      <Field field="transformAngle" name="angle" value={fields.angle} min={-180} max={180} step={0.1} unit="°" onChange={(angle) => change({ angle })} />
      <BarSeparator />
      <Opt field="transformInterpolation">
        <Choice label={phrase('Interpolation')} value={transform.interpolation} choices={(['bicubic', 'bilinear', 'nearest'] as const).map((value) => [value, optionLabel({ t, phrase }, value)] as const)} onChange={(value) => transform.setInterpolation(value as Transform['interpolation'])} testId="photo-transform-interpolation" />
      </Opt>
    </>
  )
}

/** Warp's: the style; for a preset the way it bends and by how much, for a grid of one's own the split tools and an even grid. */
function WarpFields({ transform, warp }: { transform: Transform; warp: NonNullable<Transform['warp']> }) {
  const { t, phrase } = useKitEditor()
  const words = { t, phrase }
  const { setNumbers } = transform
  return (
    <>
      <Opt field="warpStyle">
        <Choice label={t('transform.warp')} value={warp.style} choices={WARP_STYLES.map((style) => [style, optionLabel(words, style)] as const)} onChange={(style) => transform.setStyle(style as WarpStyle)} testId="photo-transform-warpStyle" />
      </Opt>
      <BarSeparator />
      {warp.style === 'custom' ? (
        <>
          <Opt field="warpSplit">
            <span className="photo-options-group">
              <span className="photo-options-label">{t('transform.split')}</span>
              {SPLITS.map(([kind, icon, label]) => (
                <IconButton key={kind} icon={icon} label={phrase(label)} pressed={warp.split === kind} onClick={() => transform.armSplit(warp.split === kind ? null : kind)} data-testid={`photo-transform-split-${kind}`} />
              ))}
            </span>
          </Opt>
          <BarSeparator />
          <Opt field="warpGrid">
            <Choice
              label={phrase('Grid')}
              value={gridName(warp.mesh)}
              choices={[
                ['custom', optionLabel(words, 'custom')],
                ['default', t('transform.gridDefault')],
                ['3', '3 × 3'],
                ['4', '4 × 4'],
                ['5', '5 × 5'],
              ]}
              onChange={(size) => size !== 'custom' && transform.setGrid(size)}
              testId="photo-transform-warpGrid"
            />
          </Opt>
        </>
      ) : (
        <>
          <Opt field="warpVertical">
            <Checkbox label={phrase('Vertical')} checked={warp.upright} onChange={(upright) => setNumbers({ upright })} testId="photo-transform-upright" />
          </Opt>
          <Field field="warpBend" name="bend" value={warp.bend} min={-100} max={100} unit="%" onChange={(bend) => setNumbers({ bend })} />
          <Field field="warpHorizontal" name="distortH" value={warp.horizontal} min={-100} max={100} unit="%" onChange={(horizontal) => setNumbers({ horizontal })} />
          <Field field="warpVerticalDistortion" name="distortV" value={warp.vertical} min={-100} max={100} unit="%" onChange={(vertical) => setNumbers({ vertical })} />
        </>
      )}
    </>
  )
}

/**
 * Free Transform's bar while its box is open: the box's numbers, or with Warp on the grid's, then
 * the switch between the two, Cancel and Commit (Escape, Enter).
 */
export function TransformBar({ transform }: { transform: Transform }) {
  const { t } = useKitEditor()
  const { warp } = transform
  return (
    <>
      {warp ? <WarpFields transform={transform} warp={warp} /> : <BoxFields transform={transform} />}
      <span className="photo-options-end">
        <Opt field="transformWarp">
          <IconButton icon={TesseraIcons.Grid3x3Icon} label={t(transform.canWarp ? 'transform.warpSwitch' : 'transform.needsPixels')} pressed={warp !== null} disabled={!transform.canWarp} onClick={transform.switchWarp} data-testid="photo-transform-warp" />
        </Opt>
        <Opt field="cancel">
          <IconButton icon={TesseraIcons.BanIcon} label={t('transform.cancel')} onClick={transform.cancel} data-testid="photo-transform-cancel" />
        </Opt>
        <Opt field="commit">
          <IconButton icon={TesseraIcons.CheckIcon} label={t('transform.commit')} onClick={transform.commit} data-testid="photo-transform-commit" />
        </Opt>
      </span>
    </>
  )
}

/**
 * Photo's own tool icons, for the tools whose picture no general icon shows: a brush that paints
 * back the past, a bandage over a spot, a lasso with corners. Drawn for Kition Photo on Tessera's
 * grid (24 × 24, 1.5 strokes, the accent under them), so they sit beside its icons on the rail.
 */
import { createElement, useId } from 'react'
import type { IconData } from '@kition/tessera/icons'
import { createIcon, type IconComponent } from '@kition/tessera/icons/react'

const icon = (name: string, shapes: { paths?: readonly string[]; fills?: readonly string[]; accents?: readonly string[] }) =>
  createIcon({ name: `photo-${name}`, family: 'tool', paths: shapes.paths ?? [], fills: shapes.fills ?? [], accents: shapes.accents ?? [] } satisfies IconData)

/** A brush lying from the lower left to the upper right: its bristles and its handle. */
const BRISTLES = 'M6.5 21A3.5 3.5 0 1 0 3 17.5a2.62 2.62 0 0 1-.708 1.792A1 1 0 0 0 3 21z'
const BRUSH = [BRISTLES, 'M9.97 17.03 21.38 5.62a1 1 0 0 0-3-3L6.97 14.03', 'm11 10 3 3']
const ERASER = ['M14 4.5l6 6-9 9H7l-4-4z', 'M8 10.5l6 6', 'M13 19.5h7']
const RUBBER = 'M3 15.5l5-5 6 6-3 3H7z'
const POINTER = 'M4.5 4.5l15 6-6.5 2.5-2.5 6.5z'
/** A bandage on the diagonal, centred on (12, 12). */
const BANDAGE = 'M4.93 14.12l9.19-9.19a3.5 3.5 0 0 1 4.95 4.95l-9.19 9.19a3.5 3.5 0 0 1-4.95-4.95z'
const PAD = 'M8.11 10.94l2.83-2.83 4.95 4.95-2.83 2.83z'

const SQUARE_FRAME = 'M5.5 4h13A1.5 1.5 0 0 1 20 5.5v13a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-13A1.5 1.5 0 0 1 5.5 4z'
const GradientFrame = icon('gradient', { paths: [SQUARE_FRAME] })
/** The Gradient tool: a square that fades from the icon's colour to nothing. */
export const GradientToolIcon: IconComponent = function GradientToolIcon(props) {
  const id = useId()
  return createElement(
    GradientFrame,
    props as object,
    createElement('defs', null, createElement('linearGradient', { id }, createElement('stop', { offset: 0.05, stopColor: 'currentColor' }), createElement('stop', { offset: 0.95, stopColor: 'currentColor', stopOpacity: 0 }))),
    createElement('path', { d: SQUARE_FRAME, fill: `url(#${id})`, stroke: 'none' }),
  )
}
export const HealingToolIcon = icon('healing', { paths: [BANDAGE, 'M8.11 10.94l4.95 4.95', 'M10.94 8.11l4.95 4.95', 'M12 12v.01'], accents: [PAD] })
export const SpotHealingToolIcon = icon('spot-healing', {
  paths: ['M8.6 11.9l6.9-6.9a2.9 2.9 0 0 1 4.1 4.1l-6.9 6.9a2.9 2.9 0 0 1-4.1-4.1z', 'M11.1 9.4l4.1 4.1', 'M13 7.5l4.1 4.1', 'M5.4 11.2a6 6 0 0 0-2 2.6', 'M3 16.9a6 6 0 0 0 1.7 3', 'M7.6 21.4a6 6 0 0 0 3.4 0', 'M13.6 19.7a6 6 0 0 0 1-1.4'],
  accents: ['M11.1 9.4L13 7.5l4.1 4.1-1.9 1.9z'],
})
export const PatchToolIcon = icon('patch', {
  paths: ['M6 6h12v12H6z', 'M4 9.5h4', 'M4 14.5h4', 'M16 9.5h4', 'M16 14.5h4', 'M9.5 4v4', 'M14.5 4v4', 'M9.5 16v4', 'M14.5 16v4'],
  accents: ['M6 6h12v12H6z'],
})
export const SmartMoveToolIcon = icon('smart-move', {
  paths: ['M10 10h11v11H10z', 'M3 6V3h3', 'M9.5 3h3', 'M16 3v3', 'M3 9.5v3', 'M3 16h3', 'M13 15.5h5', 'm16 13.5 2 2-2 2'],
  accents: ['M10 10h11v11H10z'],
})
export const MixerBrushToolIcon = icon('mixer-brush', { paths: [...BRUSH, 'M18.5 13.5c1.7 2 2.75 3.3 2.75 4.9a2.75 2.75 0 0 1-5.5 0c0-1.6 1.05-2.9 2.75-4.9z'], accents: [BRISTLES, 'M18.5 13.5c1.7 2 2.75 3.3 2.75 4.9a2.75 2.75 0 0 1-5.5 0c0-1.6 1.05-2.9 2.75-4.9z'] })
export const ColorReplacementToolIcon = icon('color-replacement', { paths: [...BRUSH, 'M15 15h6v6h-6z'], fills: ['M21 15v6h-6z'], accents: [BRISTLES] })
export const HistoryBrushToolIcon = icon('history-brush', { paths: [...BRUSH, 'M12 2.75A8 8 0 0 0 3.4 9.4', 'M1.5 6.9l1.9 2.5 2.6-1.7'], accents: [BRISTLES] })
export const PatternStampToolIcon = icon('pattern-stamp', {
  paths: ['M14 12V8.5C14 7 15 7 15 5a3 3 0 0 0-6 0c0 2 1 2 1 3.5V12', 'M4 12h16v6H4z', 'M8 12v6', 'M12 12v6', 'M16 12v6', 'M4 15h16', 'M5 22h14'],
  accents: ['M4 12h4v3H4z', 'M12 12h4v3h-4z', 'M8 15h4v3H8z', 'M16 15h4v3h-4z'],
})
export const BackgroundEraserToolIcon = icon('background-eraser', { paths: ERASER, fills: ['M3 3h2v2H3z', 'M6.25 6.25h2v2h-2z'], accents: [RUBBER] })
export const MagicEraserToolIcon = icon('magic-eraser', { paths: ERASER, fills: ['M5.75 2.5c.4 2 1.25 2.85 3.25 3.25-2 .4-2.85 1.25-3.25 3.25-.4-2-1.25-2.85-3.25-3.25 2-.4 2.85-1.25 3.25-3.25z'], accents: [RUBBER] })
export const PolygonLassoToolIcon = icon('polygon-lasso', {
  paths: ['M7 15 3 8.5 11 3l10 3.5L18 15l-9 1', 'M7 15a2 2 0 1 0 2.5 2.5A2 2 0 0 0 7 15z', 'M8 19c0 1.2-.5 2.2-1.5 3'],
  accents: ['M7 15 3 8.5 11 3l10 3.5L18 15l-9 1z'],
})
export const MagneticLassoToolIcon = icon('magnetic-lasso', {
  paths: ['M9.5 15.7C5.2 15 2 12.4 2 9.3 2 5.8 6.5 3 12 3s10 2.8 10 6.3', 'M5 14a2 2 0 1 0 2 2 2 2 0 0 0-2-2z', 'M5 18a5 5 0 0 1-1 3', 'M12.5 12.5h3v4.25a1.5 1.5 0 0 0 3 0V12.5h3v4.25a4.5 4.5 0 0 1-9 0z', 'M12.5 15h3', 'M18.5 15h3'],
  accents: ['M12.5 15h3v1.75a1.5 1.5 0 0 0 3 0V15h3v1.75a4.5 4.5 0 0 1-9 0z'],
})
export const QuickSelectionToolIcon = icon('quick-selection', {
  paths: ['M20.75 3.25 13.5 10.5', 'M11.6 10.9c-2.3 0-3.4 1.6-3.4 3.4 0 1.1-.8 1.9-1.9 2.2.8.4 1.6.6 2.6.6 2.3 0 4.1-1.2 4.1-3.6 0-.9-.5-1.9-1.4-2.6z', 'M7 6.6A8 8 0 0 0 3.6 10', 'M2.5 14.2a8 8 0 0 0 1.4 4', 'M7 20.9a8 8 0 0 0 4 .6', 'M14.7 20.1a8 8 0 0 0 2.9-3.2'],
  accents: ['M11.6 10.9c-2.3 0-3.4 1.6-3.4 3.4 0 1.1-.8 1.9-1.9 2.2.8.4 1.6.6 2.6.6 2.3 0 4.1-1.2 4.1-3.6 0-.9-.5-1.9-1.4-2.6z'],
})
export const CountToolIcon = icon('count', { paths: ['M4.5 8.5 7.5 6.5v11', 'M12.5 9.6c0-1.9 1.3-3.1 3.2-3.1s3.3 1.2 3.3 3c0 2.9-6.5 4.6-6.5 8H19.5'] })
export const VerticalTypeToolIcon = icon('vertical-type', { paths: ['M3 7V4.5h11V7', 'M8.5 4.5v15', 'M6 19.5h5', 'M19 4.5v15', 'm16.5 17 2.5 2.5 2.5-2.5'] })
export const PathSelectionToolIcon = icon('path-selection', { fills: [POINTER] })
export const DirectSelectionToolIcon = icon('direct-selection', { paths: [POINTER] })
export const SharpenToolIcon = icon('sharpen', { paths: ['M12 3l6.5 17.5h-13z', 'M12 3v17.5'], accents: ['M12 3l6.5 17.5H12z'] })
export const DodgeToolIcon = icon('dodge', { paths: ['M12 14v7.5'], fills: ['M6.5 8.5a5.5 5.5 0 1 0 11 0a5.5 5.5 0 1 0-11 0z'] })
export const SpongeToolIcon = icon('sponge', {
  paths: ['M6.5 6h11A3.5 3.5 0 0 1 21 9.5v5a3.5 3.5 0 0 1-3.5 3.5h-11A3.5 3.5 0 0 1 3 14.5v-5A3.5 3.5 0 0 1 6.5 6z', 'M6.75 10a1.25 1.25 0 1 0 2.5 0a1.25 1.25 0 1 0-2.5 0z', 'M11.5 13.75a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0z', 'M13.5 9.25v.01', 'M17.25 10.75v.01', 'M8 14.5v.01', 'M17.5 14.5v.01'],
  accents: ['M6.5 6h11A3.5 3.5 0 0 1 21 9.5v5a3.5 3.5 0 0 1-3.5 3.5h-11A3.5 3.5 0 0 1 3 14.5v-5A3.5 3.5 0 0 1 6.5 6z'],
})

/** The brush bar's switches: pressure for size, pressure for opacity, build-up, symmetry. */
const RING = 'M3.5 12a8.5 8.5 0 1 0 17 0a8.5 8.5 0 1 0-17 0z'
const DOT = 'M8.75 12a3.25 3.25 0 1 0 6.5 0a3.25 3.25 0 1 0-6.5 0z'
export const PressureSizeIcon = icon('pressure-size', { paths: [RING, 'M12 6.75V5.5', 'M12 18.5v-1.25', 'M6.75 12H5.5', 'M18.5 12h-1.25'], fills: [DOT] })
export const PressureOpacityIcon = icon('pressure-opacity', { paths: [RING], fills: ['M12 3.5a8.5 8.5 0 0 1 0 17z'], accents: [RING] })
export const AirbrushIcon = icon('airbrush', {
  paths: ['M11 10h6a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2h-6a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2z', 'M12 10V7h4v3', 'M8.5 6.5v.01', 'M5.5 4.5v.01', 'M5.5 8.5v.01', 'M2.5 3v.01', 'M2.5 6.5v.01', 'M2.5 10v.01'],
  accents: ['M9 14h10v5a2 2 0 0 1-2 2h-6a2 2 0 0 1-2-2z'],
})
export const SymmetryIcon = icon('symmetry', { paths: ['M12 3v3', 'M12 10.5v3', 'M12 18v3', 'M8.5 6.5v11H2.75z', 'M15.5 6.5v11h5.75z'], accents: ['M15.5 6.5v11h5.75z'] })
/** Straighten: a level line drawn across a tilted one. */
export const StraightenIcon = icon('straighten', { paths: ['M3 17.5h18', 'M3 17.5 19.5 8', 'M12 17.5a9 9 0 0 0-1.2-4.5'], fills: ['M1.75 17.5a1.25 1.25 0 1 0 2.5 0a1.25 1.25 0 1 0-2.5 0z'], accents: ['M3 17.5 10.8 13a9 9 0 0 1 1.2 4.5z'] })

/** Beside the colour swatches: exchange the two colours, put back black and white, Quick Mask. */
export const SwapColorsIcon = icon('swap-colors', { paths: ['M7 18v-7a4 4 0 0 1 4-4h7', 'm4 15 3 3 3-3', 'm15 4 3 3-3 3'] })
export const DefaultColorsIcon = icon('default-colors', { paths: ['M17 9.5h3.5v11h-11V17'], fills: ['M4 4h10v10H4z'] })
export const QuickMaskIcon = icon('quick-mask', { paths: ['M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2z', 'M8.25 12a3.75 3.75 0 1 0 7.5 0a3.75 3.75 0 1 0-7.5 0z'], accents: ['M5 5h14a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2zM8.25 12a3.75 3.75 0 1 0 7.5 0a3.75 3.75 0 1 0-7.5 0z'] })

/** The Gradient tool's styles, each as the gradient it draws. */
const styleIcon = (name: string, background: string): IconComponent =>
  function GradientStyleIcon({ size = 16, className, ...rest }) {
    return createElement('span', {
      className: ['photo-gradient-style', className].filter(Boolean).join(' '),
      'data-style': name,
      'aria-hidden': rest['aria-hidden'] ?? true,
      style: { width: size, height: size, background, ...rest.style },
    })
  }
const quarter = (to: string, at: string) => `linear-gradient(${to}, currentColor, transparent 50%) ${at} / 50% 50% no-repeat`
export const LinearGradientIcon = styleIcon('linear', 'linear-gradient(90deg, currentColor, transparent)')
export const RadialGradientIcon = styleIcon('radial', 'radial-gradient(circle closest-side, currentColor, transparent)')
export const AngleGradientIcon = styleIcon('angle', 'conic-gradient(from 90deg, currentColor, transparent)')
export const ReflectedGradientIcon = styleIcon('reflected', 'linear-gradient(90deg, transparent, currentColor, transparent)')
export const DiamondGradientIcon = styleIcon('diamond', [quarter('to top left', '0 0'), quarter('to top right', '100% 0'), quarter('to bottom left', '0 100%'), quarter('to bottom right', '100% 100%')].join(', '))

/** The Warp bar's split tools: a new line of the grid upright, level, or both. */
export const SplitWarpBothIcon = icon('split-warp-both', { paths: [SQUARE_FRAME, 'M12 4v16', 'M4 12h16'], fills: ['M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z'] })
export const SplitWarpUprightIcon = icon('split-warp-upright', { paths: [SQUARE_FRAME, 'M12 4v16'], fills: ['M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z'] })
export const SplitWarpLevelIcon = icon('split-warp-level', { paths: [SQUARE_FRAME, 'M4 12h16'], fills: ['M12 10a2 2 0 1 0 0 4 2 2 0 0 0 0-4z'] })

import { useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState, type KeyboardEvent } from 'react'
import { toEngine } from './engineColor'
import { answerOf } from './answer'
import { TesseraIcons, getAsset, hostKeepsAssets, putAsset } from '@kition/base/editor'
import {
  IconButton,
  KitElement,
  rgbToHex,
  FloatingPanels,
  KitEditorProvider,
  createKitStrings,
  kitLeases,
  shortcutMatches,
  toast,
  useKitEditorState,
  useKitSession,
  type DockAreaHandle,
  type FloatingPanel,
  type FrameTab,
  type HostConnection,
  type KitViewState,
  type CommentAnchor,
  type CommentsOptions,
  type KitCanvasHandle,
  type KitCanvasView,
  type KitPointer,
  type KitTool,
  type Phrases,
  type Strings,
  type RasterRect,
  type RasterView,
} from '@kition/base/editor'
import { leasedGesture, photoLeaseKit, reserve, usePhotoCommandLeases } from './collaborationLeases'
import { PhotoCollaboration } from './PhotoCollaboration'
import { anchorPoint, CommentPins } from './CommentPins'
import { PhotoCommentsContext, type CommentTarget, type PhotoComments, type PlaceRequest } from './commentTarget'
import { PhotoAssets, assetBundle, type AssetRef, type AssetStore, type Pixels } from './assets'
import { copyFormat, copyPath } from './io/copyFormat'
import { TileArrivals } from './panels/tileArrivals'
import { engineManifest } from './engine'
import { CATALOGS } from './strings'
import { describe, pictureArea, picturePanBounds, type PhotoLayer } from './photo'
import { LayerNames, shownName } from './layerNames'
import { CanvasScrollbars } from './CanvasScrollbars'
import { dashed, forgetStrokeEnd, photoCanvasTool, transformTool, ALT_PICKS, type CropFrame, type PendingClicks, type PhotoToolEnv, type TransformMode } from './tools/canvas'
import { brushSizeStep, cropParams, digitPercent, hardnessStep, nudgeStep, type BoxTurn, type DigitEntry } from './tools/canvas/geometry'
import type { SplitKind } from './tools/canvas/warp'
import { livePreview } from './tools/canvas/live'
import { createHeldKeys } from './tools/held'
import { BrushCursor, outlineDiameter, type CanvasPoint } from './tools/BrushCursor'
import { SelectionMatte } from './dialogs/SelectionMatte'
import type { Matte } from './dialogs/colorRange'
import type { PointAt } from './dialogs/ColorRangeDialog'
import { SelectionBadge } from './tools/SelectionBadge'
import { brushResizeGesture } from './tools/canvas/brushResize'
import { previewEngine, useFreeTransform } from './tools/useFreeTransform'
import { Nudges, digitTarget } from './tools/canvasKeys'
import { encodingAhead } from './ahead'
import { glimpseView } from './dialogs/glimpse'
import { previewCanvas, previewsUnderWay, wholePreviews, type GlimpseCanvas, type PreviewRun } from './dialogs/preview'
import { NO_REPAINT } from './tools/canvas/common'
import { liveMove } from './tools/canvas/liveMove'
import { moveLayers, pressTakes } from './tools/canvas/moveChoice'
import { liveStroke } from './tools/canvas/stroke'
import { SHIFT_SWITCH, usePhotoPrefs, type PhotoPrefs } from './prefs'
import { showServedFonts } from './fonts/served'
import { paintsPixels, rasterizeNeeded, rasterizeThenPaint, withRasterizePrompt, type RasterizeAsk } from './tools/rasterize'
import { RasterizePrompt } from './tools/RasterizePrompt'
import { cropRatioSize, fitRatio, optionsFor, pressMode, toolFields, toolParams, type SelectionMode, type ToolOptions } from './tools/options'
import { DefaultColorsIcon, QuickMaskIcon, SwapColorsIcon } from './tools/icons'
import { PhotoToolRail, type ToolKeys } from './tools/PhotoToolRail'
import { toolFor, type PhotoToolId } from './tools/catalog'
import { NO_EXTRAS, NO_MARKS, usePhotoOverlays, type CanvasExtras, type CanvasMarks } from './overlays'
import { OptionsBar } from './options/OptionsBar'
import { useToolOptions } from './options/store'
import { PhotoDock, dockGroupId } from './panels/dock'
import { createLive, trackPointer, useLive, type DocPoint } from './panels/live'
import { usePhotoColors } from './colors'
import { PresetsProvider, usePhotoPresets } from './presets/usePresets'
import { paintsLayer } from './panels/maskTarget'
import { useMaskTarget } from './panels/useMaskTarget'
import { pendingFontChoices, pendingTypeFont } from './panels/useTypeStyle'
import { TextField, type TextDraft, type TextFieldActions } from './TextField'
import { TypeSession, sessionKey } from './type/session'
import { TypeEditor } from './type/TypeEditor'
import { TypeEditingContext, type TypeEditing } from './type/context'
import { dragBox, isBoxDrag, type Range as TextRange } from './type/text'
import { DEFAULT_WINDOWS, editorOnlyRow, windowCommand, zoomStep, type DockTabs } from './menus/kitMenus'
import { isHiddenCommand } from './menus/hidden'
import { PhotoStatus } from './PhotoStatus'
import { PaintLease, layerScope, parseLayerObjectIds, useLayerObjectIds, withPaintLease } from './layerLeases'
import { PhotoMenuKeys, photoFileTab, photoMenuTabs, type MenuKeys } from './menus/photoMenus'
import { AboutDialog } from './menus/HelpDialog'
import { HomeTab } from './HomeTab'
import { usePhotoViewState, type Camera } from './viewState'
import { PhotoCanvas } from './PhotoCanvas'
import { DialogsProvider, PhotoDialogs, type Dialogs } from './dialogs/DialogHost'
import { ColorPickerOutlet, ColorPickerProvider, type SampleAt } from './color/ColorPickerHost'
import { ColorWell } from './color/ColorWell'
import { GradientEditorOutlet, GradientEditorProvider } from './gradient/GradientEditorHost'
import { canvasGradient, type CanvasGradient } from './gradient/onCanvas'
import { NO_GRADIENT, type GradientView } from './gradient/onCanvasTool'
import { StopColor, type StopAsk } from './gradient/StopColor'
import { BrushPickerPopover, BrushPresets, BrushSettingsPanel, type BrushOptions } from './brushes/BrushPicker'
import { SMOOTHING_TOOLS } from './tools/options'
import manifest from '../../kit.json'
import { Busy } from './io/busy'
import { BusyIndicator } from './io/BusyIndicator'
import { ErrorNotices, dismissNotice, reportError, tellNotice } from './io/ErrorNotices'
import { LOSS_NOTICE_MS, NotKeptNotice, notKeptNotice, unreadNotice, type Loss } from './io/lossNotice'
import { saveAs, writeBeside, type CopyDesk } from './io/copies'
import { PhotoFileIo, fileAbilities, type FileIo } from './io/PhotoFileIo'
import { usePhotoExportOptions } from './io/exportOptions'
import { PhotoFrame } from './menus/shortcuts'
import { withoutEllipsis } from './dialogs/routes'
import { CanvasMenu } from './canvasMenu/CanvasMenu'
import { PATH_TOOLS, canvasMenuRows, type CanvasMenuContext, type CanvasMenuRow } from './canvasMenu/rows'
import { Rulers } from './guides/Rulers'
import { useDocGuides, useViewSettings, withGuides, type GuideControl } from './guides/useGuides'
import { NO_GUIDES, SNAP_DISTANCE, snapMove, snapPoint, snapSource, type Box, type SnapLine, type Snapper } from './guides/snap'
import { VIEW_SETTING_ROWS, gridSpacing, shown as extraShown, viewChecked, viewRow } from './guides/view'
import type { GuideDraft } from './guides/draw'
import { NO_PATHS, createPathStore, partAt as partAtPoint, prunedSelection } from './paths/store'
import type { PathData } from './paths/bezier'
import { NO_MEASURES, countsOf, rulerOf, slicesOf, type MeasureView } from './measure/marks'
import { MEASURE_TOOLS, SYMMETRY_TOOLS } from './measure/draw'
import { deleteChosenSlice } from './tools/canvas/measure'
import { deleteSelectedAnchors, editPointAt, nudgeAnchors } from './tools/canvas/pathTools'
import { PHOTO_MENUS } from './menus/catalog'
import { installFocusGuard } from './focusGuard'
import { resting } from './hands'



/**
 * The status bar's zoom control (KitCommon CM-S2): the canvas zooms from 1% to 3200%, upstream's
 * range; the percentage takes a typed value and opens Fit, Actual Size and the presets.
 */
const ZOOM_CONTROL = { min: 0.01, max: 32 } as const

/** Tools whose Cmd (Ctrl) is their own, so holding it does not turn a press into the Move tool's (upstream's list). */
const CMD_IS_OWN: ReadonlySet<PhotoToolId> = new Set<PhotoToolId>(['Move', 'Type', 'VerticalType', 'Hand', 'Zoom', 'Crop', 'Slice', 'SliceSelect', 'Pen', 'PathSelection', 'DirectSelection', 'Rectangle', 'EllipseShape', 'Triangle', 'Polygon', 'Line', 'CustomShape'])
/** Tools whose arrow keys nudge the selection's outline while there is one. */
const OUTLINE_TOOLS: ReadonlySet<PhotoToolId> = new Set<PhotoToolId>(['RectMarquee', 'EllipseMarquee', 'Lasso', 'PolygonLasso', 'MagneticLasso', 'ObjectSelection', 'QuickSelection', 'MagicWand'])
const ARROWS: Readonly<Record<string, readonly [number, number]>> = { arrowleft: [-1, 0], arrowright: [1, 0], arrowup: [0, -1], arrowdown: [0, 1] }
/** Where arrow and number keys stay the control's own (a menu, a slider, a list). */
const OWN_KEYS = 'input, select, textarea, [role="menu"], [role="menubar"], [role="menuitem"], [role="slider"], [role="listbox"], [role="option"], [role="tree"], [role="treeitem"], [role="grid"], [role="row"], [role="tablist"], [role="tab"], [role="radiogroup"], [role="scrollbar"], .kui-popover'
/** The tools whose arrow keys and Delete act on the selected anchors of a path. */
const PATH_EDIT_TOOLS: ReadonlySet<string> = new Set(['Pen', 'PathSelection', 'DirectSelection', 'ConvertPoint'])
/** The menu rows View answers itself, with their keys (Cmd+R Rulers, Cmd+; Guides, Cmd+' Grid…). */
/** Edit › Transform's rows the editor answers with Free Transform's box in that mode (Warp: with its grid). */
const TRANSFORM_MODE_ROWS: Readonly<Record<string, TransformMode | 'warp'>> = { 'edit.transform.scale': 'scale', 'edit.transform.rotate': 'rotate', 'edit.transform.skew': 'skew', 'edit.transform.distort': 'distort', 'edit.transform.perspective': 'perspective', 'edit.transform.warp': 'warp' }
/** No pixels of the image are missing (`assets.ts`). */
const ALL_HERE: { pixels: Pixels; lacking: number } = { pixels: 'here', lacking: 0 }
/** The tools whose press selects, by itself or with the selection there. */
const SELECTION_TOOLS: ReadonlySet<PhotoToolId> = new Set<PhotoToolId>(['RectMarquee', 'EllipseMarquee', 'SingleRowMarquee', 'SingleColumnMarquee', 'Lasso', 'PolygonLasso', 'MagneticLasso', 'MagicWand', 'QuickSelection', 'ObjectSelection'])
/** The modes that move corners or points alone, which type and shapes take only rasterized (the engine's rule). */
const PIXEL_MODES: ReadonlySet<string> = new Set(['distort', 'perspective', 'warp'])
/** Edit › Transform's turns and flips: with the box open they turn the box, about its reference point. */
const TRANSFORM_TURN_ROWS: Readonly<Record<string, BoxTurn>> = { 'edit.transform.rotate180': 'rotate180', 'edit.transform.rotate90Cw': 'rotate90Cw', 'edit.transform.rotate90Ccw': 'rotate90Ccw', 'edit.transform.flipHorizontal': 'flipHorizontal', 'edit.transform.flipVertical': 'flipVertical' }
const VIEW_KEY_ROWS = PHOTO_MENUS.filter((row) => row.shortcut && VIEW_SETTING_ROWS.has(row.command))
/** Select › Find Layers' key (the engine's row). */
const FIND_LAYERS_KEY = PHOTO_MENUS.find((row) => row.command === 'select.findLayers')?.shortcut ?? 'Cmd+Alt+Shift+F'

export function App({ host: given, phrase }: { host: HostConnection; phrase: Phrases }) {
  // A `.kphoto` that only names its pixels is written once the host's store has them; a file that
  // carries them and was written while some were missing is written again when they come.
  const assets = useRef<PhotoAssets | null>(null)
  const lacksPixels = useRef(false)
  const writtenLacking = useRef(false)
  const host = useMemo<HostConnection>(
    () => ({
      ...given,
      files: {
        ...given.files,
        write: async (path, bytes, expected) => {
          const lacks = lacksPixels.current
          if (/\.kphoto$/i.test(path)) await assets.current?.keep(new Uint8Array(bytes))
          writtenLacking.current = lacks
          const written = await given.files.write(path, bytes, expected)
          if (lacks) assets.current?.look()
          return written
        },
      },
    }),
    [given],
  )
  // Declared tool labels are upstream's English labels: a string Photo's catalogs lack is looked up in upstream's translations.
  const t = useMemo<Strings>(() => {
    const own = createKitStrings(CATALOGS, host.init.locale)
    return (key, values) => {
      const text = own(key, values)
      return text === key ? phrase(key) : text
    }
  }, [host, phrase])
  const engine = useMemo(engineManifest, [])
  // A viewer's document (read-only, fixed for the session, UI-K7): the Hand tool only, no key that
  // edits, and menus, panels and rulers without their editing rows and controls.
  const readOnly = host.readOnly === true
  // The person's view (selection, collapsed groups, …), kept by the host after each save (see `viewState.ts`).
  const keptView = useRef<() => KitViewState | undefined>(() => undefined)
  const sessionOptions = useMemo(() => ({ viewState: () => keptView.current() }), [])
  const kitSession = useKitSession(host, engine, describe, sessionOptions)
  // The camera the view state keeps: the canvas's, shown again on open (set below, once they exist).
  const viewCamera = useRef<{ get: () => Camera | null; show: (camera: Camera) => boolean; subscribe: (listener: () => void) => () => void }>({ get: () => null, show: () => false, subscribe: () => () => {} })
  const cameraPort = useMemo(() => ({ get: () => viewCamera.current.get(), show: (c: Camera) => viewCamera.current.show(c), subscribe: (l: () => void) => viewCamera.current.subscribe(l) }), [])
  keptView.current = usePhotoViewState(host, kitSession, cameraPort)
  // The editor runs every command through the mask target's session (see `useMaskTarget`).
  const { session: photoSession, maskTarget, setMaskTarget, aim } = useMaskTarget(kitSession)
  const commandSequence = useRef(0)
  const pendingCommands = useRef(new Set<Promise<unknown>>())
  // A command still running after half a second shows the progress bar with Cancel; a
  // cancelled one's step is taken away when it ends (`io/busy.ts`).
  const busy = useMemo(() => new Busy(), [])
  const titleOf = useRef<(command: string) => string>((command) => command)
  // A thread the Note tool started (its point, and the colour its PSD note gets): the frame's New
  // Comment writes it as `comment.add` at that point, which then takes the colour.
  const noteThread = useRef<{ x: number; y: number; color: string } | null>(null)
  const photoRun = useRef(photoSession)
  photoRun.current = photoSession
  // Whether the person has selected layers since the image opened (see `layerChoice` below).
  const layerChosen = useRef(false)
  const layerNames = useMemo(() => new LayerNames(phrase), [phrase])
  const runSession = useCallback((...args: Parameters<typeof photoSession.run>) => {
    commandSequence.current += 1
    if (args[0] === 'layer.select') layerChosen.current = true
    const note = noteThread.current
    const at = (args[1]?.anchor as { point?: { x?: number; y?: number } } | undefined)?.point
    if (args[0] === 'comment.add' && note && at?.x === note.x && at?.y === note.y) {
      noteThread.current = null
      args[1] = { ...args[1], color: toEngine(note.color) }
    }
    // A layer the person makes is named in their language, unless the command says its name.
    const open = photoRun.current.doc
    const layerName = open && layerNames.names(args[0]) ? layerNames.take(args[0], args[1] ?? {}, describe(open.info)) : null
    if (layerName !== null) args[1] = { ...args[1], name: layerName }
    const [id, params] = args
    // A dialog shows its own progress (its preview), and History's own steps are not ones to cancel.
    const tracked = !document.querySelector('.kui-dialog') && !id.startsWith('history.') && !(typeof params?.coalesce === 'string' && params.coalesce.startsWith('photo-dialog'))
    const job = tracked ? busy.begin(titleOf.current(id), id !== 'edit.undo' && id !== 'edit.redo') : null
    const before = photoRun.current.doc?.info.revision ?? 0
    // Moved pixels land at once (one step): every read would drop them, after the canvas was drawn.
    const command = id === 'select.float' ? photoSession.run(id, params, NO_REPAINT).then((answer) => (answer === null ? null : photoSession.run('select.drop', {}, args[2]).then(() => answer))) : photoSession.run(...args)
    pendingCommands.current.add(command)
    const finished = () => {
      pendingCommands.current.delete(command)
      if (layerName !== null) layerNames.release(layerName)
    }
    void command.then(finished, finished)
    if (job) {
      void command.then(
        async (answer) => {
          if (!busy.end(job) || answer === null) return
          // Cancelled: the step it made leaves the history (Redo included), as a cancelled dialog's preview does.
          const session = photoRun.current
          if ((session.doc?.info.revision ?? 0) === before) return
          if ((await session.run('history.deleteState', {})) === null) await session.run('edit.undo', {})
        },
        () => void busy.end(job),
      )
    }
    return command
  }, [photoSession.run, busy, layerNames])
  const session = { ...photoSession, run: runSession }
  // The engine's errors in the editor's words, never its English with command ids.
  const editorOptions = useMemo(() => ({ report: (title: string, error: unknown) => void reportError(t, title, error) }), [t])
  const editor = useKitEditorState(session, host, t, 'photo', phrase, undefined, editorOptions)
  titleOf.current = (command) => {
    const title = editor.byId.get(command)?.title
    return title ? phrase(withoutEllipsis(title)) : command
  }
  const { doc, change, state } = session
  // Type edited on the canvas: one session at a time, its commands in one history step.
  const typeRun = useRef(editor.run)
  typeRun.current = editor.run
  const typeQuery = useRef(editor.query)
  typeQuery.current = editor.query
  const typeSession = useMemo(
    () =>
      new TypeSession({
        run: (command, params) => typeRun.current(command, params),
        query: (command, params) => typeQuery.current(command, params),
        revision: () => docNow.current?.info.revision ?? 0,
      }),
    [],
  )
  const typeTarget = useLive(typeSession.target)
  const typeEditing = typeTarget != null
  const canvas = useRef<KitCanvasHandle>(null)
  const workspace = useRef<HTMLDivElement>(null)
  const viewMemory = useRef<RasterView | null>(null)
  const dock = useRef<DockAreaHandle>(null)
  // Which tab each dock group shows, read when the Window menu opens or runs a row.
  const dockTabs = useCallback<DockTabs>((group) => dock.current?.activeTab(dockGroupId(group)) ?? null, [])
  const [tool, setTool] = useState<PhotoToolId>(readOnly ? 'Hand' : 'Brush')
  const [toolGeneration, setToolGeneration] = useState(0)
  const toolGenerationNow = useRef(0)
  const [optionsState, setToolOptions] = useToolOptions()
  // Preferences › General (Cmd+K): saved, Show Transform Controls goes to the Move tool at once.
  const [prefs, setPrefs] = usePhotoPrefs()
  const prefsNow = useRef(prefs)
  prefsNow.current = prefs
  // Use Shift Key for Tool Switch is the engine's preference (the tool keys read it): saved, it goes
  // to the engine at once, and to each document's engine opened while it differs from the engine's
  // default (on).
  const prefsRun = useRef(editor.run)
  prefsRun.current = editor.run
  const savePrefs = useCallback(
    (next: PhotoPrefs) => {
      setPrefs(next)
      setToolOptions('Move', { showTransform: next.showTransform })
      void prefsRun.current('prefs.set', { path: SHIFT_SWITCH, value: next.shiftToolSwitch })
    },
    [setPrefs, setToolOptions],
  )
  useEffect(() => {
    if (doc && !prefs.shiftToolSwitch) void prefsRun.current('prefs.set', { path: SHIFT_SWITCH, value: false })
  }, [doc, prefs.shiftToolSwitch])
  // The Type tool's fields show a family in its own face.
  useEffect(showServedFonts, [])
  // The Crop tool's frame: the whole canvas when the tool is chosen.
  const [crop, setCrop] = useState<CropFrame | null>(null)
  // The Crop bar's Straighten: the next drag draws the line to level.
  const [straightening, setStraightening] = useState(false)
  const straighteningNow = useRef(false)
  straighteningNow.current = straightening && tool === 'Crop'
  const cropNow = useRef<CropFrame | null>(null)
  cropNow.current = crop
  // The frame's own steps while it is open: Cmd+Z takes back its last
  // adjustment, the frame before each settled change (null: there was none).
  const cropSteps = useRef<(CropFrame | null)[]>([])
  const cropSettled = useRef<CropFrame | null>(null)
  const updateCropNow = useRef<(frame: CropFrame, settled: boolean) => void>(() => undefined)
  const atCropRatioNow = useRef<(frame: CropFrame) => CropFrame>((frame) => frame)
  const [textDraft, setTextDraft] = useState<TextDraft | null>(null)
  const [textPending, setTextPending] = useState(false)
  const [textDirty, setTextDirty] = useState(false)
  const textSave = useRef<Promise<void> | null>(null)
  const textSaveTarget = useRef<{ draft: number; revision: number | null; command: number } | null>(null)
  const textSaveAgain = useRef(false)
  const textDraftId = useRef(0)
  const textNavigation = useRef(0)
  const focusText = useRef(true)
  const focusAfterText = useRef(false)
  useLayoutEffect(() => {
    if ((textDraft && !textPending) || !focusAfterText.current) return
    focusAfterText.current = false
    // The input must be removed before focus moves, or its blur can commit the draft again.
    // Restore focus in this commit, without waiting for the worker or another animation frame.
    workspace.current?.focus()
  }, [textDraft, textPending])
  const [cloneSource, setCloneSource] = useState<{ x: number; y: number } | null>(null)
  const cloneOffset = useRef<{ x: number; y: number } | null>(null)
  const [zoom, setZoom] = useState<number | null>(null)
  // Scrolling stops a margin past the picture: the view never leaves it for empty canvas.
  const [shown, setShown] = useState<{ zoom: number; width: number; height: number } | null>(null)
  const panBounds = useMemo(() => picturePanBounds(state?.width ?? 0, state?.height ?? 0, shown), [state?.width, state?.height, shown])
  const [windows, setWindows] = useState(DEFAULT_WINDOWS)
  const [about, setAbout] = useState(false)
  const showShortcuts = useRef<(() => void) | null>(null)
  // The brush preset picker's place (the brush chip's, a right click's), and the brush windows open.
  const [brushPicker, setBrushPicker] = useState<{ x: number; y: number } | null>(null)
  const [floating, setFloating] = useState<readonly string[]>([])
  const [floatingFocus, setFloatingFocus] = useState<string | null>(null)
  const toggleFloating = useCallback((id: string) => {
    setFloating((open) => (open.includes(id) ? open.filter((item) => item !== id) : [...open, id]))
    setFloatingFocus(id)
  }, [])
  const [moving, setMoving] = useState(false)
  // The "Rasterize?" prompt a press on a type, shape, object or fill layer opened; one at a time.
  const [rasterize, setRasterize] = useState<(RasterizeAsk & { generation: number }) | null>(null)
  const rasterizeOpen = useRef(false)
  rasterizeOpen.current = rasterize != null
  const textActions = useRef<TextFieldActions | null>(null)
  const menuKeys = useRef<MenuKeys | null>(null)
  const toolKeys = useRef<ToolKeys | null>(null)
  const pending = useRef<PendingClicks | null>(null)
  const cancelToolDrafts = useCallback(() => {
    // Released gestures can still await a query/lease. Invalidate their command continuations,
    // even if permission returns before the asynchronous work completes.
    setToolGeneration(++toolGenerationNow.current)
    pending.current?.cancel()
    setCrop(null)
    cropSteps.current = []
    cropSettled.current = null
    setRasterize(null)
    rasterizeOpen.current = false
  }, [])
  useLayoutEffect(() => {
    // A file-stamp refresh replaces the engine without remounting App. Proposals and
    // asynchronous tool continuations still belong to the engine that created them.
    cancelToolDrafts()
    typeSession.drop()
    setCloneSource(null)
    forgetStrokeEnd()
    transformNow.current.forget()
    // The canvas builds a new viewport for a new document: the old one must never draw again (it
    // would put the previous document's pixels back). The next pointer event brings the new one.
    viewport.current = null
  }, [doc, cancelToolDrafts, typeSession])
  // Someone else's change (an undo, a panel, an agent) ends the edit where it is; so does another
  // layer becoming the active one (the edit commits then).
  useLayoutEffect(() => {
    const open = kitSession.doc
    if (!open || !host.init.capabilities.includes('live-editing')) return
    const update = open.liveUpdate.bind(open)
    open.liveUpdate = async request => {
      const damage = await update(request)
      if (request.method === 'liveReceive') await typeSession.remoteChange()
      return damage
    }
    return () => { open.liveUpdate = update }
  }, [kitSession.doc, host, typeSession])
  useEffect(() => typeSession.checkExternal(), [change.revision, typeSession])
  // A denied tool drops its drafts and commits text being edited (a stable callback: the canvas runs it from an effect).
  const denyTools = useCallback(() => {
    cancelToolDrafts()
    void typeSession.commit()
  }, [cancelToolDrafts, typeSession])
  const activeBefore = useRef<number | null | undefined>(undefined)
  useEffect(() => {
    const before = activeBefore.current
    activeBefore.current = state?.activeLayer
    if (typeSession.active && before === typeSession.layer && state?.activeLayer !== typeSession.layer) void typeSession.commit()
  }, [state?.activeLayer, typeSession])
  useLayoutEffect(() => {
    typeSession.onDeleted = () => toast('info', t('lease.textDeleted'))
    typeSession.onEnd = () => {
      // The keyboard goes back to the canvas when it was the session's.
      if (document.activeElement instanceof HTMLTextAreaElement && document.activeElement.dataset.testid === 'photo-type-input') workspace.current?.focus({ preventScroll: true })
    }
  }, [typeSession, t])
  const { run, query } = editor
  // Keys work as soon as the picture shows: the editor takes the keyboard focus once, on open.
  const focused = useRef(false)
  useEffect(() => {
    if (!state || focused.current) return
    focused.current = true
    const active = document.activeElement
    if (active && active !== document.body && active !== document.documentElement) return
    window.focus()
    workspace.current?.focus({ preventScroll: true })
  }, [state])
  // The keyboard never falls to the page's body, and Photo's dialogs take Enter and outside presses
  // as modal dialogs do (`focusGuard.ts`).
  useEffect(() => installFocusGuard(() => workspace.current), [])
  // The foreground and background colours live in the engine (`usePhotoColors`).
  const sayLocalSwatches = useCallback(() => toast('info', t('swatches.local')), [t])
  const colors = usePhotoColors(doc, change.revision, query, sayLocalSwatches)
  // The gradient and pattern libraries: the panels and the options bar read them again as they change.
  const presets = usePhotoPresets(doc, query)
  // The pointer over the document and the canvas's view change on every move: the panels that
  // read them (Info, Navigator) subscribe, the editor does not redraw.
  const pointer = useMemo(() => createLive<DocPoint>(null), [])
  const view = useMemo(() => createLive<KitCanvasView | null>(null), [])
  viewCamera.current = {
    get: () => {
      const shown = canvas.current?.view()
      return shown ? { x: shown.x, y: shown.y, zoom: shown.zoom } : null
    },
    show: (camera) => {
      const handle = canvas.current
      if (!handle?.view()) return false
      handle.zoomTo(camera.zoom)
      handle.panTo(camera.x, camera.y)
      return true
    },
    subscribe: (listener) => view.subscribe(listener),
  }
  const options = optionsFor(optionsState, tool)
  // The canvas tools read the options when they act, so a scrubbed field rebuilds no tool.
  const optionsNow = useRef(options)
  // The frame's New Comment, for the Note tool and the menus (set by CommentPins inside the frame).
  const commentStart = useRef<(() => void) | null>(null)
  // What a menu's New Comment pointed at, read by the next `selectionAnchor`.
  const commentTarget = useRef<CommentTarget | null>(null)
  const canComment = (host.init.document.comments ? host.init.document.comments.canComment === true : !readOnly) && editor.byId.has('comment.add')
  const [placeRequest, setPlaceRequest] = useState<PlaceRequest | null>(null)
  // Counts the times a new comment made the image's KDM state, so the layers' object ids are read again.
  const [objectsAsked, setObjectsAsked] = useState(0)
  const startComment = useCallback((target: CommentTarget | null) => {
    commentTarget.current = target
    commentStart.current?.()
  }, [])
  const photoComments = useMemo<PhotoComments>(() => ({ canComment, start: startComment }), [canComment, startComment])
  // Comments (KitCommon CM-C; comments-by-hand-1216, H1-H4): the frame's button and panel over
  // the engine's `comment.*`; the pins are the canvas's (CommentPins), and a press on one shows its
  // thread beside it. A new thread goes, in this order: at the Note tool's click; at the point of
  // the image the canvas's menu was opened at (on the words selected in the type being edited, or
  // on the selection when the point is in it); on the layer a Layers row's menu was opened on; on
  // the words selected in the type being edited (its layer, the words as the quote); on the
  // selection's bounds (`area`); on the layers the person selected; else at a place the person
  // presses on the image (Escape cancels). A thread on a layer has its point on the layer's
  // top-right corner, which the engine keeps there as the layer moves.
  const commentOptions = useMemo<CommentsOptions>(
    () => {
      const clamp = (value: number, size: number) => Math.round(Math.min(Math.max(value, 0), Math.max(size - 1, 0)))
      const pointAnchor = (point: { x: number; y: number }) => ({ ids: ['image'], point, label: t('comment.point', { x: String(point.x), y: String(point.y) }) })
      /** The anchor of a layer (and the layers selected with it): its top-right corner. */
      const layerAnchor = async (layers: readonly PhotoLayer[], quote?: string) => {
        const image = stateNow.current
        const engine = docNow.current
        if (!image || !engine || !layers.length) return null
        const read = async () => parseLayerObjectIds(await engine.invoke<string>('layerObjectIds').catch(() => '{}'))
        let objects = await read()
        if (!layers.every((layer) => layer.id != null && objects.has(layer.id))) {
          // Layers have object ids once the image has its KDM state, which it makes on its first
          // shared edit: make it now (as a host does before an exchange), so the thread names them.
          await engine.invoke('version').catch(() => undefined)
          objects = await read()
          setObjectsAsked((n) => n + 1)
        }
        const ids = layers.flatMap((layer) => (layer.id != null && objects.has(layer.id) ? [objects.get(layer.id)!] : [])).slice(0, 100)
        if (!ids.length) return null
        const first = layers.find((layer) => layer.id != null && objects.get(layer.id) === ids[0])!
        const [x, y, width] = first.bounds ?? [0, 0, image.width]
        return { ids, point: { x: x + width, y }, ...(quote ? { quote } : {}), label: first.name }
      }
      const areaAnchor = ([x, y, width, height]: readonly [number, number, number, number]) => ({
        ids: ['image'],
        point: { x: x + width, y },
        area: { x, y, width, height },
        label: t('comment.area', { width: String(width), height: String(height) }),
      })
      /** The words selected in the type being edited (or the ones a menu was opened on), and their layer. */
      const typedWords = (given?: { layer: number; quote: string }) => {
        const words = given ?? selectedWords()
        const found = words ? stateNow.current?.layers.find((item) => item.id === words.layer) : undefined
        return words && found ? { layer: found, quote: words.quote } : null
      }
      /** Asks the person for a place: the anchor at the point they press on the image, or null. */
      const askPlace = () =>
        new Promise<CommentAnchor | null>((resolve) => {
          const request: PlaceRequest = {
            hint: t('comment.place'),
            field: t('comment.placeField'),
            answer: (point) => {
              setPlaceRequest((now) => (now === request ? null : now))
              resolve(point ? pointAnchor(point) : null)
            },
          }
          setPlaceRequest(request)
        })
      return {
        markerVariant: () => 'pin',
        markers: 'kit',
        onActivate: (thread) => {
          const point = anchorPoint(thread.anchor)
          const shown = view.get()
          if (!point || !shown || !(shown.zoom > 0)) return
          canvas.current?.panTo(point.x - shown.width / (2 * shown.zoom), point.y - shown.height / (2 * shown.zoom))
        },
        selectionAnchor: async () => {
          const image = stateNow.current
          const target = commentTarget.current
          commentTarget.current = null
          if (!image) return null
          const note = noteThread.current
          if (note) return pointAnchor({ x: note.x, y: note.y })
          const words = typedWords(target?.kind === 'words' ? target : undefined)
          const selection = image.hasSelection ? image.selectionBounds : null
          if (target?.kind === 'point') {
            const inside = selection && target.x >= selection[0] && target.y >= selection[1] && target.x < selection[0] + selection[2] && target.y < selection[1] + selection[3]
            if (inside) return areaAnchor(selection)
            return pointAnchor({ x: clamp(target.x, image.width), y: clamp(target.y, image.height) })
          }
          if (target?.kind === 'layer') {
            const layer = image.layers.find((item) => item.id === target.layer)
            return layer ? layerAnchor([layer]) : null
          }
          if (words) return layerAnchor([words.layer], words.quote)
          if (selection) return areaAnchor(selection)
          if (layerChosen.current) {
            const chosen = image.layers.filter((layer) => layer.selected)
            const layers = chosen.length ? chosen : image.layers.filter((layer) => layer.id === image.activeLayer)
            const anchor = await layerAnchor(layers)
            if (anchor) return anchor
          }
          return askPlace()
        },
      }
    },
    // `stateNow`, `docNow`, `noteThread` and the type session are read when a thread starts.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [t, view],
  )
  /** The words selected in the type being edited, and their layer (null with none selected). */
  function selectedWords(): { layer: number; quote: string } | null {
    const layer = typeSession.layer
    const words = typeSession.selection
    if (layer == null || !words) return null
    const [start, end] = words.range
    const quote = [...words.text].slice(start, end).join('').trim()
    return quote ? { layer, quote: quote.slice(0, 500) } : null
  }
  optionsNow.current = options
  // A ratio chosen, typed or swapped in the Crop bar shapes the open frame at once.
  useEffect(() => {
    const frame = cropNow.current
    if (frame) updateCropNow.current(atCropRatioNow.current(frame), true)
  }, [options.cropRatio])
  const activeLayer = state?.layers.find((layer) => layer.id === state.activeLayer)
  const quickMask = state?.channels?.quickMask != null
  // The canvas's marks (crop frame, transform box, the selected layer's mark), read on every frame.
  const marks = useRef<CanvasMarks>(NO_MARKS)
  const viewport = useRef<Parameters<KitTool['begin']>[1]['viewport'] | null>(null)
  // The canvas hands its viewport over with the first pointer event. Until then (a picture just
  // opened, a tool chosen by its key) a new decoration makes it draw, and `repaint` asks its handle.
  const [redraws, setRedraws] = useState(0)
  const redraw = useCallback(() => (viewport.current ? viewport.current.draw() : setRedraws((count) => count + 1)), [])
  const repaint = useCallback(() => void (viewport.current ? viewport.current.render() : canvas.current?.retryRender()), [])
  // A preview's canvas (`previewCanvas`): drawn, or asked again while another render is under way.
  useEffect(() => {
    const paint = async () => {
      for (let tries = 0; tries < 20 && canvas.current; tries += 1) {
        if (await canvas.current.retryRender()) return
        await new Promise((done) => setTimeout(done, 16))
      }
    }
    previewCanvas.paint = paint
    return () => {
      if (previewCanvas.paint === paint) previewCanvas.paint = null
    }
  }, [])
  // Values shown without running their command (`glimpse.ts`), aimed at the mask target as the run is.
  const aimNow = useRef(aim)
  aimNow.current = aim
  useEffect(() => {
    if (!doc) return
    const ahead = encodingAhead({ encode: (tiles, again) => doc.invoke<boolean>('encodeAhead', tiles, again), resting, wait: (ms) => new Promise((done) => setTimeout(done, ms)) })
    if (!readOnly) ahead.start()
    const glimpse: GlimpseCanvas = {
      show: async (request, whole) => {
        const reduction = await doc.invoke<number>('glimpseShow', request)
        // OK records what these values changed. (0: not all of it is worked out yet.)
        if (whole && reduction) ahead.start()
        return reduction
      },
      end: (kept) => doc.invoke('glimpseEnd', kept),
      aim: (command, params) => aimNow.current(command, params),
      view: () => {
        const view = canvas.current?.view()
        return view ? glimpseView(view, window.devicePixelRatio || 1) : null
      },
    }
    previewCanvas.glimpse = glimpse
    return () => {
      ahead.stop()
      if (previewCanvas.glimpse === glimpse) previewCanvas.glimpse = null
    }
  }, [doc, readOnly])
  useLayoutEffect(() => (doc ? wholePreviews(doc) : undefined), [doc])
  // View's rulers, guides, grid and snapping, and the paths the path tools edit.
  const [viewSettings, setViewSettings] = useViewSettings()
  const viewSettingsNow = useRef(viewSettings)
  viewSettingsNow.current = viewSettings
  const guides = useDocGuides(doc, change.revision)
  const guidesNow = useRef(guides)
  guidesNow.current = guides
  const extras = useRef<CanvasExtras>(NO_EXTRAS)
  const paths = useMemo(createPathStore, [])
  const pathTool = PATH_TOOLS.has(tool)
  // What the measuring tools show and drag: the ruler, the count marks, the slices.
  const measures = useMemo(() => createLive<MeasureView>(NO_MEASURES), [])
  // The selected gradient fill layer's gradient, which the Gradient tool shows on the canvas and
  // drags (`gradientView`), as the document has it (`layerGradient`: the bar's settings).
  const gradientView = useMemo(() => createLive<GradientView>(NO_GRADIENT), [])
  const [layerGradient, setLayerGradient] = useState<CanvasGradient | null>(null)
  const [gradientReads, readGradient] = useReducer((count: number) => count + 1, 0)
  const gradientHeld = useRef(false)
  // From a drag's first move until its gradient is read again; `heard` is who waits for that.
  const gradientReading = useRef(false)
  const gradientHeard = useRef<(() => void)[]>([])
  const [stopAsk, setStopAsk] = useState<StopAsk | null>(null)
  const symmetry = SYMMETRY_TOOLS.has(tool) ? (state?.symmetry ?? null) : null
  // View's extras as the canvas draws them, set as the editor renders; a change of them gives the
  // canvas a new decoration, which it draws at once (even before any pointer has been over it).
  const activeBounds = state?.activeBounds ?? null
  extras.current = {
    ...extras.current,
    settings: viewSettings,
    guides,
    resolution: state?.resolution ?? 72,
    paths: pathTool ? paths : null,
    measures: MEASURE_TOOLS.has(tool) ? measures : null,
    gradient: tool === 'Gradient' ? gradientView : null,
    symmetry,
    tool,
    layerEdges: activeBounds ? { x0: activeBounds.x0, y0: activeBounds.y0, x1: activeBounds.x1, y1: activeBounds.y1 } : null,
  }
  const [guideDraftShown, setGuideDraftShown] = useState<GuideDraft | null>(null)
  const extrasVersion = JSON.stringify([viewSettings, guides, state?.resolution, pathTool, tool, symmetry, activeBounds, guideDraftShown, layerGradient, redraws])
  const overlays = usePhotoOverlays(doc, change, state?.hasSelection ?? false, zoom, marks, extras, extrasVersion)
  /** A guide being dragged (out of a ruler, or moved), drawn at once (the ruler's drag may come before the canvas has seen the pointer, so the canvas is also given a new decoration). */
  const setGuideDraft = useCallback(
    (draft: GuideDraft | null) => {
      extras.current = { ...extras.current, guideDraft: draft }
      setGuideDraftShown(draft)
      redraw()
    },
    [redraw],
  )
  // The paths the path tools edit: the work path and the active shape layer's, read again after every change.
  const activeKind = state?.layers.find((layer) => layer.id === state.activeLayer)?.kind
  useEffect(() => {
    if (!doc || !pathTool) {
      paths.set(NO_PATHS)
      return undefined
    }
    let current = true
    const shapeLayer = activeKind === 'Shape' ? (state?.activeLayer ?? null) : null
    const read = (command: string, params: Record<string, unknown>) => doc.execute(command, params).then((answer) => (JSON.parse(answer) as { path?: PathData }).path ?? null, () => null)
    void Promise.all([read('path.info', { name: 'work' }), shapeLayer != null ? read('shape.info', { layer: shapeLayer }) : Promise.resolve(null)]).then(([work, shape]) => {
      if (!current) return
      const view = paths.get()
      const next = { ...view, work, shape: shape && shapeLayer != null ? { layer: shapeLayer, path: shape } : null }
      paths.set({ ...next, selected: prunedSelection(next) })
    })
    return () => {
      current = false
    }
  }, [doc, change.revision, pathTool, state?.activeLayer, activeKind, paths])
  useEffect(() => paths.subscribe(redraw), [paths, redraw])
  useEffect(() => measures.subscribe(redraw), [measures, redraw])
  // Read again after every change, and when a measuring tool is chosen.
  useEffect(() => {
    if (!doc || !MEASURE_TOOLS.has(tool)) {
      const { ruler, counts, slices, autoHidden } = measures.get()
      if (ruler || counts.length || slices.length) measures.set({ ...NO_MEASURES, autoHidden })
      return undefined
    }
    let current = true
    const read = tool === 'Ruler' ? 'image.analysis.rulerTool' : tool === 'Count' ? 'image.analysis.countTool' : 'slice.list'
    void doc.execute(read, {}).then(
      (text) => {
        if (!current) return
        const answer: unknown = JSON.parse(text)
        const slices = read === 'slice.list' ? slicesOf(answer) : []
        const { chosen, autoHidden } = measures.get()
        measures.set({
          autoHidden,
          ruler: tool === 'Ruler' ? rulerOf(answer) : null,
          counts: tool === 'Count' ? countsOf(answer) : [],
          slices,
          chosen: slices.some((slice) => slice.number === chosen) ? chosen : null,
        })
      },
      () => undefined,
    )
    return () => {
      current = false
    }
  }, [doc, change.revision, tool, measures])
  useEffect(() => gradientView.subscribe(redraw), [gradientView, redraw])
  const activeRow = state?.layers.find((layer) => layer.id === state.activeLayer)
  const gradientLayer = tool === 'Gradient' && !options.gradientClassic && activeRow?.kind === 'Fill' && activeRow.visible ? activeRow.id : null
  // Read again after every change, but not over a drag that holds it.
  useEffect(() => {
    let current = true
    const show = (gradient: CanvasGradient | null) => {
      if (!current || gradientHeld.current) return
      gradientView.set(gradient ? { gradient, grab: null } : NO_GRADIENT)
      setLayerGradient(gradient)
      gradientReading.current = false
      for (const heard of gradientHeard.current.splice(0)) heard()
    }
    if (!doc || gradientLayer == null) show(null)
    // A solid colour or a pattern has no gradient: the command refuses it.
    else void doc.execute('gradient.fill.get', { layer: gradientLayer }).then((answer) => show(canvasGradient(JSON.parse(answer))), () => show(null))
    return () => {
      current = false
    }
  }, [doc, change.revision, gradientLayer, gradientReads, gradientView])
  // Whether there is a work path (or the active shape's, which `path.*` takes in its place): the Pen's
  // Selection, Mask and Shape, and the brushes' symmetry on it.
  const [hasWorkPath, setHasWorkPath] = useState(false)
  const asksWorkPath = tool === 'Pen' || SYMMETRY_TOOLS.has(tool)
  useEffect(() => {
    if (!doc || !asksWorkPath) return undefined
    let current = true
    void doc.execute('path.info', { name: 'work' }).then(
      (text) => current && setHasWorkPath(Boolean((JSON.parse(text) as { path?: PathData }).path?.subpaths.length)),
      () => current && setHasWorkPath(false),
    )
    return () => {
      current = false
    }
  }, [doc, change.revision, asksWorkPath])
  // The keys held now, the pointer over the canvas (the brush outline follows it), and the cursor a tool asks for.
  const held = useMemo(createHeldKeys, [])
  const keys = useLive(held)
  const canvasPointer = useMemo(() => createLive<CanvasPoint>(null), [])
  const [toolCursor, setToolCursor] = useState<string | null>(null)
  const docNow = useRef(doc)
  docNow.current = doc
  const say = useCallback((key: string) => toast('info', t(key)), [t])
  const sessionRunNow = useRef<PreviewRun>(() => Promise.resolve(null))
  const revisionNow = useCallback(() => docNow.current?.info.revision ?? 0, [])
  // The box's drags recompute the marks (`syncMarks`, defined below) and redraw them.
  const syncMarksNow = useRef<() => void>(() => undefined)
  const remark = useCallback(() => syncMarksNow.current(), [])
  const leaseKit = useMemo(() => photoLeaseKit(t), [t])
  const transformLease = useRef<Promise<() => Promise<void>> | null>(null)
  const releaseTransform = useCallback(() => {
    const grant = transformLease.current
    transformLease.current = null
    void grant?.then(drop => drop(), () => undefined)
  }, [])
  useEffect(() => releaseTransform, [kitSession.doc, releaseTransform])
  const holdTransform = useCallback(() => {
    if (transformLease.current) return transformLease.current
    const open = kitSession.doc
    if (!open || !host.init.capabilities.includes('lease')) return null
    const grant = reserve(leaseKit, host, open, 'edit.transform', {}, stateNow.current).then((hold) => hold.release)
    transformLease.current = grant
    return grant
  }, [leaseKit, host, kitSession.doc])
  const transform = useFreeTransform({ release: releaseTransform, info: () => stateNow.current, run: (...args) => sessionRunNow.current(...args), revision: revisionNow, say, redraw: remark })
  const transformNow = useRef(transform)
  transformNow.current = transform
  const nudges = useMemo(() => new Nudges((command) => previewEngine(command, (...args) => sessionRunNow.current(...args), revisionNow), () => say('nudge.failed')), [revisionNow, say])
  useEffect(() => () => nudges.close(), [nudges])
  const fg = colors.foreground
  const bg = colors.background
  /** The document pixel under a page point over the canvas, and whether it is in the picture. */
  const pointAt = useCallback<PointAt>((clientX, clientY) => {
      const surface = workspace.current?.querySelector('[data-testid="kit-canvas-surface"]')
      const shownView = canvas.current?.view()
      const size = stateNow.current
      if (!surface || !shownView || !size) return null
      const box = surface.getBoundingClientRect()
      if (clientX < box.left || clientX >= box.right || clientY < box.top || clientY >= box.bottom) return null
      const x = Math.floor(shownView.x + (clientX - box.left) / (shownView.zoom || 1))
      const y = Math.floor(shownView.y + (clientY - box.top) / (shownView.zoom || 1))
      return { x, y, inside: x >= 0 && y >= 0 && x < size.width && y < size.height }
  }, [])
  // The Color Picker's eyedropper: the picture's colour under a page point over the canvas.
  const sampleAt = useCallback<SampleAt>(
    (clientX, clientY) => {
      const at = pointAt(clientX, clientY)
      if (!at) return null
      const { x, y, inside } = at
      if (!inside) return Promise.resolve(null)
      return query<number[]>('file.sampleColor', { x, y, size: 'point', sampleLayer: 'all' }).then((rgba) =>
        Array.isArray(rgba) && rgba.length >= 3 ? rgbToHex(rgba.slice(0, 3).map((value) => value * 255) as [number, number, number]) : null,
      )
    },
    [pointAt, query],
  )
  // Color Range's canvas: where a press picks, and what its dialog shows there.
  const selectionMatte = useMemo(() => createLive<Matte>('none'), [])
  const colorRangeHost = useMemo(() => ({ pointAt, shown: selectionMatte }), [pointAt, selectionMatte])
  // The canvas tools read the colours when they act, so a colour field's drag rebuilds no tool.
  const colorsNow = useRef(colors)
  colorsNow.current = colors
  // The image's tiles and kept parts in the host's asset store (assets.ts): the new ones kept there
  // after every change, and the engine handed the bytes of those it shows and lacks (a
  // collaborator's new tiles, an image opened from its content); the canvas redraws when they come.
  const [tileArrivals, setTileArrivals] = useState(0)
  const [{ pixels, lacking }, setPixels] = useState<{ pixels: Pixels; lacking: number }>(ALL_HERE)
  const assetStore = useMemo<AssetStore>(() => ({ keeps: () => hostKeepsAssets(host), put: (bytes, mime) => putAsset(host, bytes, mime), get: (ref) => getAsset(host, ref) }), [host])
  const photoAssets = useMemo(() => {
    const open = kitSession.doc
    if (!open) return null
    const redraw = () => {
      repaint()
      setTileArrivals((n) => n + 1)
    }
    return new PhotoAssets(assetStore, {
      fresh: async () => JSON.parse(await open.invoke<string>('newAssets')) as AssetRef[],
      named: async (file) => JSON.parse(await open.invoke<string>('assetsNamed', file)) as AssetRef[],
      unkept: (refs) => open.invoke<void>('assetsNotKept', JSON.stringify(refs)),
      bytes: (ref) => open.invoke<Uint8Array>('assetBytes', ref),
      wanted: async () => JSON.parse(await open.invoke<string>('wantedAssets')) as string[],
      give: async (assets) => JSON.parse(await open.invoke<string>('addAssets', assetBundle(assets))) != null,
    }, redraw, undefined, (now, lacks) => setPixels({ pixels: now, lacking: lacks }))
  }, [assetStore, kitSession.doc])
  assets.current = photoAssets
  useEffect(() => () => { photoAssets?.close(); setPixels(ALL_HERE); writtenLacking.current = false }, [photoAssets])
  // Pixels that did not come: said once, until they do, since the image shows without them.
  useEffect(() => {
    if (pixels !== 'missing') return
    const notice = tellNotice(t('assets.missingTitle'), t('assets.missing', { count: lacking }))
    return () => dismissNotice(notice)
  }, [pixels, lacking, t])
  // Whether the document's file carries its own pixels: a PSD, or a `.kphoto` that is a package.
  const [carries, setCarries] = useState(true)
  useEffect(() => {
    const open = kitSession.doc
    if (!open) return
    let current = true
    void open.invoke<boolean>('carriesPixels').then((answer) => { if (current) setCarries(answer === true) }, () => undefined)
    return () => { current = false }
  }, [kitSession.doc])
  lacksPixels.current = carries && pixels !== 'here'
  // Such a file waits for the pixels on their way, a while at most (`PhotoAssets.arrived`), and is
  // then written without them: a save the person or the host asks for as well as an autosave.
  const awaitsPixels = carries && pixels === 'loading'
  const edited = kitSession.doc?.info.dirty ?? false
  const saveOwn = useRef(() => undefined as void)
  saveOwn.current = () => { if (!kitSession.saving) void kitSession.save({ auto: true }).catch(() => undefined) }
  const { hold, saving } = kitSession
  useEffect(() => {
    if (!awaitsPixels || !edited || readOnly || !photoAssets) return
    void photoAssets.arrived()
    const release = hold(() => photoAssets.arrived())
    // The page goes away: what is there is saved, as far as there is time.
    const leave = () => saveOwn.current()
    window.addEventListener('pagehide', leave)
    return () => {
      release()
      window.removeEventListener('pagehide', leave)
    }
  }, [awaitsPixels, edited, readOnly, photoAssets, hold])
  useEffect(() => {
    if (pixels !== 'here' || saving || !writtenLacking.current) return
    writtenLacking.current = false
    saveOwn.current()
  }, [pixels, saving])
  useEffect(() => {
    if (photoAssets) void photoAssets.sync().then((took) => {
      if (!took) return
      repaint()
      setTileArrivals((n) => n + 1)
    })
  }, [change.revision, photoAssets])
  // The tools read the document's state and the mask target when they act, so neither rebuilds a tool.
  const stateNow = useRef(state)
  stateNow.current = state
  usePhotoCommandLeases(leaseKit, host, kitSession.doc, stateNow)
  sessionRunNow.current = session.run
  const maskTargetNow = useRef(maskTarget)
  maskTargetNow.current = maskTarget
  // A pixel tool's strokes lease the layer they paint while the document is co-edited (`layerLeases.ts`).
  const leases = useMemo(() => kitLeases(host), [host])
  const paintLease = useMemo(() => new PaintLease(leases, (holder) => toast('info', t('lease.painting', { name: holder || t('lease.someone') }))), [leases, t])
  useEffect(() => () => paintLease.release(), [paintLease])
  const layerObjects = useLayerObjectIds(doc, change.revision, leases.available)
  // Each layer's area by its object id, for the mark of a comment being written on layers.
  const commentObjects = useLayerObjectIds(doc, change.revision + objectsAsked, canComment)
  const commentAreas = useMemo(() => {
    const areas = new Map<string, readonly [number, number, number, number]>()
    for (const layer of state?.layers ?? []) {
      const object = layer.id != null ? commentObjects.get(layer.id) : undefined
      if (object && layer.bounds) areas.set(object, layer.bounds)
    }
    return areas
  }, [commentObjects, state?.layers])
  // The comment field closed: the keyboard goes back to the image when it was in the panel or nowhere.
  const focusImageAfterComment = useCallback(() => {
    window.setTimeout(() => {
      const active = document.activeElement
      if (!active || active === document.body || active === document.documentElement || active.closest('[data-testid$="-comments-panel"]')) workspace.current?.focus({ preventScroll: true })
    }, 0)
  }, [])
  // Layers count as selected for a new comment once the person has selected some since the image
  // opened (the active layer a file opens with was not pointed at): a change of the selected
  // layers, or a Layers row pressed (`layer.select`, in `runSession`).
  const layerChoice = useRef<{ doc: unknown; opened: string | null }>({ doc: null, opened: null })
  const selectedLayersKey = state ? JSON.stringify([state.activeLayer, state.layers.filter((layer) => layer.selected).map((layer) => layer.id)]) : null
  useEffect(() => {
    const choice = layerChoice.current
    if (choice.doc !== doc) {
      layerChoice.current = { doc, opened: selectedLayersKey }
      layerChosen.current = false
    } else if (choice.opened === null) choice.opened = selectedLayersKey
    else if (selectedLayersKey !== choice.opened) layerChosen.current = true
  }, [doc, selectedLayersKey])
  const activeObject = activeLayer?.id != null ? layerObjects.get(activeLayer.id) : undefined
  useEffect(() => paintLease.setScope(activeObject ? layerScope(activeObject) : null), [paintLease, activeObject])
  // A tool's command: false when it failed, which a toast explains (the same failure again refreshes
  // it), or when the layer's lease was refused (which `paintLease` explains).
  const runTool = useCallback(
    async (command: string, params: Record<string, unknown>, damage: RasterRect | null = null, current: () => boolean = () => true) => {
      if (!current()) return false
      if (paintLease.waiting && !(await paintLease.allowed())) return false
      // The gesture before this one leaves its step first.
      const earlier = previewsUnderWay()
      if (earlier) await earlier
      if (!current()) {
        paintLease.idle()
        return false
      }
      const done = await session.run(command, params, damage).then(
        (result) => result !== null,
        (error: unknown) => {
          toast('error', t('commandFailed'), error instanceof Error ? error.message : String(error))
          return false
        },
      )
      paintLease.idle()
      return done
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps -- session.run is stable
    [t, paintLease],
  )
  // [ and ] step the brush's size through the size steps, Shift+[ and Shift+] its hardness by quarters.
  const stepBrush = (direction: 1 | -1, hardness: boolean) => {
    const fields = toolFields(tool)
    if (hardness) {
      if (fields.includes('hardness')) setToolOptions(tool, { hardness: hardnessStep(options.hardness, direction) })
    } else if (fields.includes('size')) setToolOptions(tool, { size: brushSizeStep(options.size, direction) })
  }
  // Number keys: Opacity (Shift: Flow), two quick keys an exact value; other tools the layer's.
  const digitEntry = useRef<DigitEntry>(null)
  const typeDigit = (digit: number, shift: boolean) => {
    const typed = digitPercent(digitEntry.current, digit, Date.now())
    digitEntry.current = typed.entry
    const target = digitTarget(tool, shift)
    if (!target) return
    if ('option' in target) {
      const [low, high] = target.option === 'flow' ? [1, 100] : [0, 100]
      setToolOptions(tool, { [target.option]: Math.min(high, Math.max(low, typed.percent)) })
      return
    }
    const active = stateNow.current?.layers.find((layer) => layer.id === stateNow.current?.activeLayer)
    if (!active || active.background) return
    void run('layer.setProps', { [target.layer === 'fill' ? 'fillOpacity' : 'opacity']: typed.percent / 100 })
  }

  // The crop frame and Free Transform's box, as the canvas marks them; the selected layer's mark
  // (the Move tool's: Show Transform Controls' handles, or a thin outline).
  const syncMarks = useCallback(() => {
    const box = transformNow.current.boxNow.current
    const now = stateNow.current
    const active = now?.layers.find((layer) => layer.id === now.activeLayer)
    const frame = cropNow.current
    const bounds = now?.activeBounds
    const markLayer = markNow.current.tool === 'Move' && !markNow.current.moving && bounds && active && !active.background
    const next: CanvasMarks = {
      crop: markNow.current.tool === 'Crop' && frame ? { frame, guide: markNow.current.guide } : null,
      transform: box
        ? { quad: box.quad, handles: true, reference: box.reference, warp: box.warp }
        : markLayer
          ? { quad: [{ x: bounds.x0, y: bounds.y0 }, { x: bounds.x1, y: bounds.y0 }, { x: bounds.x1, y: bounds.y1 }, { x: bounds.x0, y: bounds.y1 }], handles: markNow.current.handles && !active.locks.position && !active.locks.all, reference: null, warp: null }
          : null,
      hideAnts: marks.current.hideAnts,
    }
    // Redraw only when a mark changed (the editor renders often; the canvas need not).
    if (JSON.stringify(next) === JSON.stringify(marks.current)) return
    marks.current = next
    redraw()
  }, [redraw])
  const markNow = useRef({ tool, moving, guide: options.cropOverlay ? options.cropGuide : null, handles: options.showTransform })
  markNow.current = { tool, moving, guide: options.cropOverlay ? options.cropGuide : null, handles: options.showTransform }
  syncMarksNow.current = syncMarks
  useLayoutEffect(syncMarks)
  /** A crop frame from a drag: drawn at once, and kept (for the options bar) when `settled`. */
  const updateCrop = useCallback(
    (frame: CropFrame | null, settled: boolean, undoing = false) => {
      cropNow.current = frame
      syncMarks()
      if (!settled) return
      if (!frame || frame.initial) cropSteps.current = []
      else if (!undoing && JSON.stringify(frame) !== JSON.stringify(cropSettled.current)) cropSteps.current.push(cropSettled.current)
      cropSettled.current = frame
      setCrop(frame)
    },
    [syncMarks],
  )
  /** Cmd+Z while a frame is open: its last adjustment back, or with none the frame dropped. */
  const undoCrop = () => {
    const steps = cropSteps.current
    if (!steps.length) return updateCrop(null, true)
    updateCrop(steps.pop() ?? null, true, true)
  }
  const applyCropNow = useRef<() => void>(() => undefined)
  /** The frame the bar's ratio was last fitted in, and the frame it made (the next ratio fits in the first, so trying several never shrinks it). */
  const cropFitted = useRef<{ from: CropFrame; to: CropFrame } | null>(null)
  /** `frame` at the bar's ratio, when it has one: the untouched frame stays untouched if it is the whole canvas already. */
  const atCropRatio = (frame: CropFrame): CropFrame => {
    const size = stateNow.current
    const ratio = size && cropRatioSize(optionsNow.current.cropRatio, size.width, size.height)
    if (!ratio) return frame
    const from = cropFitted.current?.to === frame ? cropFitted.current.from : frame
    const fitted = fitRatio(from, ratio)
    const to = { ...fitted, initial: from.initial && fitted.width === from.width && fitted.height === from.height }
    cropFitted.current = { from, to }
    return to
  }
  updateCropNow.current = updateCrop
  atCropRatioNow.current = atCropRatio

  // The Type tools' presses and the Move tool's double click on type (defined below, read when they act).
  type TypeContextArg = Parameters<KitTool['begin']>[1]
  const typePressNow = useRef<(pointer: KitPointer, orientation: 'horizontal' | 'vertical', context: TypeContextArg) => ReturnType<KitTool['begin']>>(() => undefined)
  const typeHoverNow = useRef<(pointer: KitPointer, context: TypeContextArg) => void>(() => undefined)
  const editTextAtNow = useRef<(pointer: KitPointer) => Promise<void>>(() => Promise.resolve())

  // Snapping: to the guides and the grid, to other layers and the
  // document as View › Snap To asks, and with Smart Guides on, the Move tool's drag to the other
  // layers' and the document's edges and centres, with magenta lines. Ctrl held suspends it.
  const snapper = useMemo<Snapper>(() => {
    const source = (moving: ReadonlySet<number> | null | undefined, smart: boolean) => {
      const settings = viewSettingsNow.current
      const now = stateNow.current
      if (!now || held.get().ctrl) return null
      const to = settings.snap ? settings.snapTo : { guides: false, grid: false, layers: false, documentBounds: false }
      const smartOn = smart && extraShown(settings, 'smartGuides')
      const layers = to.layers || smartOn
      const boxes: Box[] = layers ? now.layers.filter((layer) => layer.visible && !(layer.id != null && moving?.has(layer.id)) && layer.kind !== 'Group' && layer.bounds && layer.bounds[2] > 0 && layer.bounds[3] > 0).map((layer) => ({ x0: layer.bounds![0], y0: layer.bounds![1], x1: layer.bounds![0] + layer.bounds![2], y1: layer.bounds![1] + layer.bounds![3] })) : []
      if (!settings.snap && !smartOn) return null
      return snapSource({
        guides: extraShown(settings, 'guides') ? guidesNow.current : NO_GUIDES,
        layers: boxes,
        width: now.width,
        height: now.height,
        grid: extraShown(settings, 'grid') ? gridSpacing(now.resolution).minor : null,
        to: { ...to, layers, documentBounds: to.documentBounds || smartOn },
      })
    }
    // The lines a snap shows: what it met besides a guide or the grid (those show already).
    const report = (lines: readonly SnapLine[]) => {
      const shownLines = lines.filter((line) => line.kind === 'layer' || line.kind === 'document')
      if (!shownLines.length && !extras.current.snapLines.length) return
      extras.current = { ...extras.current, snapLines: shownLines }
      redraw()
    }
    return {
      point: (p, zoom) => {
        const from = source(null, false)
        const answer = from ? snapPoint(p, from, SNAP_DISTANCE / (zoom || 1)) : { ...p, lines: [] }
        report(answer.lines)
        return answer
      },
      move: (box, dx, dy, zoom, moving) => {
        const from = source(moving, true)
        const answer = from ? snapMove(box, dx, dy, from, SNAP_DISTANCE / (zoom || 1)) : { dx, dy, lines: [] }
        report(answer.lines)
        return answer
      },
      done: () => report([]),
    }
  }, [held, redraw])
  // Guides to grab with the Move tool (or Cmd held): moved, or dragged back to a ruler to delete them.
  const guideControl = useMemo<GuideControl>(
    () => ({
      guides: () => guidesNow.current,
      grabbable: () => extraShown(viewSettingsNow.current, 'guides') && !viewSettingsNow.current.lockGuides,
      size: () => {
        const shownView = canvas.current?.view()
        return shownView ? { width: shownView.width, height: shownView.height } : null
      },
      draft: setGuideDraft,
      move: (orientation, index, position) => void typeRun.current('view.moveGuide', { orientation, index, position }),
      remove: (orientation, index) => void typeRun.current('view.deleteGuide', { orientation, index }),
      setCursor: setToolCursor,
    }),
    [setGuideDraft],
  )

  // The session's `run` takes a repaint area, which tells the canvas what to redraw; a failed tool
  // command says why. A tool that paints pixels asks first to rasterize a layer that has none.
  const env = useMemo<PhotoToolEnv>(() => ({
        // The Note tool: a new thread at its click, in the comments panel (CommentPins lends it the
        // frame's New Comment).
        comment: (point) => {
          noteThread.current = { ...point, color: optionsNow.current.noteColor }
          commentStart.current?.()
        },
        get options() {
          return optionsNow.current
        },
        get foreground() {
          return colorsNow.current.foreground
        },
        get background() {
          return colorsNow.current.background
        },
        // Read when the tool acts: a change of active layer (Auto-Select's, mid-drag) rebuilds no
        // tool, so the canvas keeps the drag under way.
        get layer() {
          const now = stateNow.current
          const active = now?.layers.find((layer) => layer.id === now.activeLayer)
          if (!active) return null
          return { id: active.id, kind: active.kind, bounds: now?.activeBounds ?? null, locked: active.background || active.locks.position || active.locks.all, background: active.background, opacity: active.opacity ?? 1 }
        },
        get layers() {
          return moveLayers(stateNow.current?.layers ?? [])
        },
        selectLayers: async (layers, add) => {
          for (const [index, layer] of layers.entries()) await runTool('layer.select', { layer, mode: add || index > 0 ? 'add' : 'replace' }, NO_REPAINT)
        },
        get hasLayerEffects() {
          return stateNow.current?.layers.some((layer) => layer.visible && layer.effects?.enabled && layer.effects.items.some((effect) => effect.enabled)) ?? false
        },
        run: (command, params, damage) => runTool(command, params, damage, () => toolGeneration === toolGenerationNow.current),
        query,
        get selection() {
          return stateNow.current?.selectionBounds ?? null
        },
        get documentSize() {
          return { width: stateNow.current?.width ?? 0, height: stateNow.current?.height ?? 0 }
        },
        pick: (rgb, toBackground) => {
          if (toolGeneration === toolGenerationNow.current) colorsNow.current.set({ [toBackground ? 'background' : 'foreground']: rgbToHex(rgb) })
        },
        proposeCrop: (area) => updateCrop({ ...area, angle: 0, initial: false }, true),
        crop: {
          get frame() {
            return cropNow.current
          },
          update: updateCrop,
          commit: () => applyCropNow.current(),
          get straightening() {
            return straighteningNow.current
          },
          straightened: () => setStraightening(false),
        },
        transform: {
          get box() {
            return transformNow.current.boxNow.current
          },
          start: (mode) => {
            const started = transformNow.current.start(mode)
            if (started) void holdTransform()?.catch(() => transformNow.current.forget())
            return started
          },
          update: (quad, reference, settled) => transformNow.current.update(quad, reference, settled),
          bend: (warp, settled) => transformNow.current.bend(warp, settled),
          split: (kind, at) => transformNow.current.splitAt(kind, at),
          get proportional() {
            return prefsNow.current.proportionalTransform
          },
        },
        paintsLayer: () => paintsLayer(stateNow.current, maskTargetNow.current),
        preview: (command) => livePreview(previewEngine(command, (...args) => sessionRunNow.current(...args), revisionNow), () => toast('error', t('commandFailed'))),
        setCursor: setToolCursor,
        get selectionOutline() {
          return overlays.outline.current
        },
        holdSelection: () => overlays.hold(),
        hideSelection: (hidden) => {
          marks.current = { ...marks.current, hideAnts: hidden }
          redraw()
        },
        say,
        redraw,
        typePress: (pointer, orientation, context) => typePressNow.current(pointer, orientation, context),
        typeHover: (pointer, context) => typeHoverNow.current(pointer, context),
        editTextAt: (pointer) => void editTextAtNow.current(pointer),
        cloneSource,
        setCloneSource: (source) => {
          cloneOffset.current = null
          setCloneSource(source)
        },
        cloneOffset,
        pending,
        moving: setMoving,
        // The engine paints a brush stroke while it is drawn
        // (`bindings/wasm` `stroke.rs`), aimed at the mask target as the commit is.
        liveStroke: (command, params, viewport, failed) => {
          const open = docNow.current
          if (!open || toolGeneration !== toolGenerationNow.current) return null
          return liveStroke(
            {
              begin: async (name, given) => {
                const aimed = await aim(name, given)
                if (!aimed || docNow.current !== open) throw new Error('the document changed')
                return open.invoke<string>('strokeBegin', name, JSON.stringify(aimed))
              },
              push: (stroke, points) => open.invoke<Int32Array>('strokePush', stroke, points),
              pushTimed: (stroke, points) => open.invoke<Int32Array>('strokePushTimed', stroke, points),
              cancel: (stroke) => open.invoke<Int32Array>('strokeCancel', stroke),
              repaint: (area) => (docNow.current === open ? viewport.patch(area) : Promise.resolve(false)),
            },
            command,
            params,
            failed,
          )
        },
        // The engine shows a move while it is dragged (`bindings/wasm` `drag.rs`).
        liveMove: (request, viewport, drawn) => {
          const open = docNow.current
          if (!open || toolGeneration !== toolGenerationNow.current) return null
          return liveMove(
            {
              show: (asked, dx, dy) => (docNow.current === open ? open.invoke<Int32Array>('dragShow', asked, dx, dy) : Promise.reject(new Error('the document changed'))),
              end: () => open.invoke<Int32Array>('dragEnd'),
              repaint: (area) => (docNow.current === open ? viewport.patch(area) : Promise.resolve(false)),
            },
            request,
            drawn,
          )
        },
        paths,
        measures,
        gradient: {
          get: gradientView.get,
          show: (view) => {
            gradientHeld.current = true
            gradientReading.current = true
            gradientView.set(view)
          },
          reading: () => (gradientReading.current ? new Promise((heard) => gradientHeard.current.push(heard)) : null),
          done: () => {
            gradientHeld.current = false
            readGradient()
          },
          recolor: (gradient, stop) => setStopAsk({ layer: gradient.layer, index: stop, color: gradient.stops[stop].color }),
        },
        layerKind: (layer) => stateNow.current?.layers.find((item) => item.id === layer)?.kind ?? null,
        snap: snapper,
    }),
    // The getters read refs; what is passed by value is in the list.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [cloneSource, query, runTool, toolGeneration, updateCrop, revisionNow, say, redraw, t, overlays.outline, overlays.hold, aim, paths, measures, gradientView, snapper],
  )
  const transformOpen = transform.box != null
  // While Free Transform's box is open the canvas is the box's: asked on every press, so a box a
  // press opens (a Show Transform Controls handle) keeps that press's drag.
  const boxTool = useMemo(() => transformTool(env, () => void transformNow.current.commit()), [env])
  const canvasTool = useMemo(() => {
    const own0 = photoCanvasTool(tool, env)
    // The Move tool grabs guides.
    const made = tool === 'Move' ? withGuides(own0, guideControl) : own0
    const needed = () => (paintsPixels(tool, optionsNow.current.gradientClassic) ? rasterizeNeeded(stateNow.current, maskTargetNow.current) : null)
    // Alt-click with the Clone Stamp or Healing Brush only sets the source: it paints nothing.
    const paints = (pointer: { alt: boolean; meta: boolean }) => paintsPixels(tool, optionsNow.current.gradientClassic) && !((tool === 'CloneStamp' || tool === 'Healing' || ALT_PICKS.has(tool)) && pointer.alt && !pointer.meta)
    const live = host.init.capabilities.includes('live-editing')
    const guarded = live ? leasedGesture(leaseKit, made, host, kitSession.doc, () => stateNow.current, async p => {
      if (paints(p)) {
        const command = toolFor(tool)!.command
        return [command, await aim(command, {}) ?? {}]
      }
      if (tool === 'Move') {
        const opts = optionsNow.current
        if (!stateNow.current?.hasSelection && opts.autoSelect !== p.meta) {
          const hit = await env.query<{layer: number | null}>('layer.pickAt', {x:p.x, y:p.y, target:opts.autoSelectTarget, select:false})
          // Nothing there, or something that may not move: the press draws a frame, which needs no lease.
          if (pressTakes(env.layers, hit?.layer ?? null) === 'frame') return null
          if (hit?.layer != null) return ['layer.translate', {layer:hit.layer}]
        }
        return ['layer.translate', {}]
      }
      if (tool === 'Type' || tool === 'VerticalType') {
        const vp = viewport.current
        if (vp && typeSession.handleAt({x:p.canvasX, y:p.canvasY}, (x,y) => vp.toScreen(x,y))) return ['text.edit', {layer:typeSession.layer}]
      }
      if (tool === 'Crop') return ['image.crop', {}]
      return null
    }) : withPaintLease(made, paints, paintLease)
    const own = withRasterizePrompt(guarded, tool, needed, (ask) => {
      if (!rasterizeOpen.current) setRasterize({ ...ask, generation: toolGeneration })
      rasterizeOpen.current = true
    })
    const boxed = () => transformNow.current.boxNow.current != null
    const toolNow: KitTool = {
      ...own,
      begin: (pointer, context) => (boxed() ? boxTool.begin(pointer, context) : own.begin(pointer, context)),
      hover: (pointer, context) => (boxed() ? boxTool.hover?.(pointer, context) : own.hover?.(pointer, context)),
      doubleClick: (pointer, context) => (boxed() ? boxTool.doubleClick?.(pointer, context) : own.doubleClick?.(pointer, context)),
      leave: (context) => {
        boxTool.leave?.(context)
        own.leave?.(context)
      },
    }
    return toolNow
  }, [env, paintLease, tool, toolGeneration, boxTool, guideControl, host, kitSession.doc, aim, leaseKit])
  // Cmd held turns a press into the Move tool's (a temporary Move), except for tools whose Cmd is their own.
  const moveOptionsNow = useRef(optionsFor(optionsState, 'Move'))
  moveOptionsNow.current = optionsFor(optionsState, 'Move')
  const temporaryMove = useMemo(
    () => {
      if (CMD_IS_OWN.has(tool) || transformOpen) return null
      const move = withGuides(photoCanvasTool('Move', Object.create(env, { options: { get: () => moveOptionsNow.current } }) as PhotoToolEnv), guideControl)
      return leasedGesture(leaseKit, move, host, kitSession.doc, () => stateNow.current, async p => {
        const hit = !stateNow.current?.hasSelection && moveOptionsNow.current.autoSelect !== p.meta
          ? await env.query<{layer: number | null}>('layer.pickAt', {x:p.x, y:p.y, target:moveOptionsNow.current.autoSelectTarget, select:false}) : null
        if (hit && pressTakes(env.layers, hit.layer) === 'frame') return null
        return ['layer.translate', hit?.layer != null ? {layer:hit.layer} : {}]
      })
    },
    [env, tool, transformOpen, guideControl, host, kitSession.doc, leaseKit],
  )
  // The Info panel reads the pointer on every move over the canvas, whatever the tool or the view is
  // doing; the brush outline follows it in the canvas's pixels.
  const [heldMode, setHeldMode] = useState<SelectionMode | null>(null)
  const trackedTool = useMemo(() => {
    const tracked = trackPointer(canvasTool, pointer.set)
    return {
      ...tracked,
      track: (at: Parameters<NonNullable<KitTool['track']>>[0], context: Parameters<NonNullable<KitTool['track']>>[1]) => {
        canvasPointer.set({ x: at.canvasX, y: at.canvasY })
        tracked.track?.(at, context)
      },
      leave: (context: Parameters<NonNullable<KitTool['leave']>>[0]) => {
        canvasPointer.set(null)
        tracked.leave?.(context)
      },
      // The keys of the press say what a selection does with the one there; changed mid-drag they shape it.
      begin: (at: Parameters<KitTool['begin']>[0], context: Parameters<KitTool['begin']>[1]) => {
        const gesture = tracked.begin(at, context)
        if (!gesture || !SELECTION_TOOLS.has(tool)) return gesture
        setHeldMode(pressMode(tool, optionsNow.current.selectionMode, at, stateNow.current?.hasSelection ?? false))
        const { end, cancel } = gesture
        return { ...gesture, end: (...given: Parameters<NonNullable<typeof end>>) => { setHeldMode(null); return end?.(...given) }, cancel: (...given: Parameters<NonNullable<typeof cancel>>) => { setHeldMode(null); cancel?.(...given) } }
      },
    }
  }, [canvasTool, pointer, canvasPointer, tool])
  // The brush outline: the brush tools' cursor, unless a held key gives the press to something else.
  const brushLike = Boolean(toolFor(tool)?.brush) && !transformOpen
  const altOwn = keys.alt && !keys.meta && (ALT_PICKS.has(tool) || tool === 'CloneStamp' || tool === 'Healing')
  // Caps Lock gives the other of the two cursors Preferences › General chooses (outline or precise).
  const precise = (prefs.brushCursor === 'precise') !== keys.capsLock
  // Ctrl and Alt held with a tool that has a size: a drag changes the brush instead of painting (`brushResizeGesture`).
  const sized = !transformOpen && toolFields(tool).includes('size')
  const resizeHeld = sized && Boolean(keys.ctrl) && keys.alt
  const [resizing, setResizing] = useState(false)
  const outline = brushLike && !resizing && !keys.space && !(keys.meta && temporaryMove && !resizeHeld) && !altOwn && !precise ? outlineDiameter(options.size, zoom) : null
  const resizeBrush = useCallback(
    (at: Parameters<KitTool['begin']>[0], context: Parameters<KitTool['begin']>[1]) => {
      const now = optionsNow.current
      setResizing(true)
      return brushResizeGesture(
        { size: now.size, hardness: toolFields(tool).includes('hardness') ? now.hardness : null },
        at,
        context,
        { diameter: t('brush.diameter'), hardness: t('brush.hardness') },
        ({ size, hardness }) => setToolOptions(tool, hardness == null ? { size } : { size, hardness }),
        () => setResizing(false),
      )
    },
    [tool, t, setToolOptions],
  )
  /** What the next press of a selection tool does with the selection, by its cursor; none while the press is another tool's. */
  const selects = SELECTION_TOOLS.has(tool) && !transformOpen && !keys.space && (heldMode != null || !keys.meta)

  // A right click on the canvas opens the tool's menu there, with a brush
  // tool the brush preset picker; Cmd (Ctrl) held lists the layers under the pointer. The
  // shared canvas drops right presses: Photo listens itself, as for Space and the wheel.
  const brushLikeNow = useRef(brushLike)
  brushLikeNow.current = brushLike
  const sizedNow = useRef(sized)
  sizedNow.current = sized
  const [canvasMenu, setCanvasMenu] = useState<{ at: { x: number; y: number }; rows: CanvasMenuRow[]; point: { x: number; y: number } | null } | null>(null)
  const openCanvasMenuNow = useRef<(at: { x: number; y: number }, meta: boolean) => void>(() => undefined)
  useEffect(() => {
    const menu = (event: MouseEvent) => {
      const target = event.target
      if (!(target instanceof Element) || target.getAttribute('data-testid') !== 'kit-canvas-surface' || !workspace.current?.contains(target)) return
      event.preventDefault()
      event.stopPropagation()
      // Ctrl and Alt resize the brush; on a Mac a Ctrl press is a right click to the browser as well.
      if (event.ctrlKey && event.altKey && sizedNow.current) return
      openCanvasMenuNow.current({ x: event.clientX, y: event.clientY }, event.metaKey || event.ctrlKey)
    }
    window.addEventListener('contextmenu', menu, true)
    return () => window.removeEventListener('contextmenu', menu, true)
  }, [])

  /** Makes `next` the tool; `PhotoToolRail` has checked that the host allows it. */
  const chooseTool = async (next: PhotoToolId) => {
    // A viewer keeps the Hand tool: the others draw, select or edit.
    if (readOnly) return
    const navigation = ++textNavigation.current
    if (next !== tool) {
      // Choosing another tool commits text edited on the canvas.
      if (typeSession.active) await typeSession.commit()
      // Visiting text options leaves the draft open but no longer focused, so switching tools
      // may not blur it. Finish with the old tool's options and keep focus on the chosen tool.
      const actions = textActions.current
      if (actions && !(await actions.commit(false))) return
      // Several clicks can share the pending submission; only the latest may navigate.
      if (navigation !== textNavigation.current) return
      pending.current?.cancel()
    }
    // Choosing another tool applies an open Free Transform.
    if (transformNow.current.boxNow.current && !(await transformNow.current.commit().then(() => true, () => false))) return
    if (navigation !== textNavigation.current) return
    setTool(next)
    setToolCursor(null)
    // The Crop tool starts with a frame round the whole canvas, or the most of it the bar's ratio takes.
    const size = stateNow.current
    updateCrop(next === 'Crop' && size ? atCropRatio({ x: 0, y: 0, width: size.width, height: size.height, angle: 0, initial: true }) : null, true)
  }
  const applyCrop = async () => {
    const frame = cropNow.current
    // The untouched first frame is the whole canvas: there is nothing to crop.
    if (!frame || frame.initial) return
    // Move focus before disabling Apply, while the command may still be waiting on the worker.
    // Do not focus again on completion: the user may have moved to another control meanwhile.
    workspace.current?.focus()
    updateCrop(null, true)
    if (await run('image.crop', { ...cropParams(frame), ...toolParams('Crop', options) })) {
      canvas.current?.fit()
    }
  }
  applyCropNow.current = () => void applyCrop()
  const cancelCrop = () => {
    workspace.current?.focus()
    updateCrop(null, true)
  }
  /** Edit › Free Transform (Cmd+T), and Edit › Transform's Scale, Rotate, Skew, Distort, Perspective and Warp (`mode`); of the selection's outline for Select › Transform Selection. */
  const startTransform = async (mode?: TransformMode | 'warp', selection = false) => {
    if (readOnly) return
    // The outline is this person's own: no layer to hold.
    if (!selection) try { await holdTransform() } catch { releaseTransform(); return }
    if (!transformNow.current.start(mode, selection)) { releaseTransform(); return }
    workspace.current?.focus({ preventScroll: true })
  }
  // View's zoom rows, as upstream's (`menus.rs`, `view_cmds.rs`); Print Size assumes a 72 ppi screen.
  const viewCommand = (command: string) => {
    const handle = canvas.current
    const now = handle?.view()?.zoom ?? 1
    if (!handle) return
    if (command === 'kit:view.zoomIn') handle.zoomTo(zoomStep(now, 1))
    else if (command === 'kit:view.zoomOut') handle.zoomTo(zoomStep(now, -1))
    else if (command === 'kit:view.fitOnScreen') handle.fit()
    else if (command === 'kit:view.fitLayersOnScreen') handle.show(state?.activeBounds ?? { x0: 0, y0: 0, x1: state?.width ?? 1, y1: state?.height ?? 1 })
    else if (command === 'kit:view.fillScreen') {
      // The shorter side fills the canvas: the picture is centred, then zoomed about its centre.
      handle.fit()
      const shownView = handle.view()
      const size = { width: Math.max(1, state?.width ?? 1), height: Math.max(1, state?.height ?? 1) }
      if (shownView) handle.zoomTo(Math.max(shownView.width / size.width, shownView.height / size.height))
    }
    else if (command === 'kit:view.actualPixels') handle.zoomTo(1)
    else if (command === 'kit:view.twoHundredPercent') handle.zoomTo(2)
    else if (command === 'kit:view.printSize') handle.zoomTo(72 / Math.max(1, state?.resolution ?? 72))
  }
  // Kition's own menu rows: Help's dialogs, View's zoom rows, and the Window and Type › Panels rows
  // (a panel row may bring its tab forward, expanding its group).
  const kitCommand = (command: string) => {
    // A viewer's keys (F6 Color, Cmd+T) reach no panel or box it does not have.
    if (readOnly && editorOnlyRow(command)) return
    if (command === 'kit:edit.freeTransform') startTransform()
    else if (command === 'kit:help.about') setAbout(true)
    else if (command === 'kit:help.shortcuts') showShortcuts.current?.()
    else if (command.startsWith('kit:view.')) viewCommand(command)
    else {
      const next = windowCommand(windows, command, dockTabs)
      setWindows(next.state)
      if (next.reveal) dock.current?.showTab(next.reveal)
    }
  }
  // The menus' rows run the latest `kitCommand`; the tabs are built again only when the windows change.
  const kitCommandNow = useRef(kitCommand)
  kitCommandNow.current = kitCommand
  const runKitCommand = useCallback((command: string) => kitCommandNow.current(command), [])
  // The dialog host (`PhotoDialogs`, inside the editor's provider) answers through `dialogApi`; the
  // menus, built out here, reach it through `dialogs`. A "…" row opens its dialog instead of running.
  const dialogApi = useRef<Dialogs | null>(null)
  // A dialog of `PhotoDialogs` is open (autosave waits).
  const [dialogShown, setDialogShown] = useState(false)
  // Its preview is looked at close up: View's zoom keys work while a dialog holds the keyboard.
  const viewCommandNow = useRef(viewCommand)
  viewCommandNow.current = viewCommand
  useEffect(() => {
    if (!dialogShown) return
    const zoom = (event: globalThis.KeyboardEvent) => {
      if (!(event.metaKey || event.ctrlKey) || event.altKey) return
      const row = new Map([['=', 'view.zoomIn'], ['+', 'view.zoomIn'], ['-', 'view.zoomOut'], ['0', 'view.fitOnScreen'], ['1', 'view.actualPixels']]).get(event.key)
      if (!row) return
      event.preventDefault()
      event.stopPropagation()
      viewCommandNow.current(`kit:${row}`)
    }
    window.addEventListener('keydown', zoom, true)
    return () => window.removeEventListener('keydown', zoom, true)
  }, [dialogShown])
  const runNow = useRef(run)
  runNow.current = run
  // Files in and out: Place Embedded picks through the host, Copy also
  // fills the system clipboard, Paste takes an image from it (`io/PhotoFileIo.tsx`).
  const fileIo = useRef<FileIo | null>(null)
  // View's rows the editor answers (Rulers, Show, Snap, Snap To, Lock Guides).
  const viewRowNow = useRef((command: string) => setViewSettings(viewRow(viewSettingsNow.current, command)))
  viewRowNow.current = (command: string) => setViewSettings(viewRow(viewSettingsNow.current, command))
  const dialogs = useMemo<Dialogs>(
    () => ({
      invoke: (command) => {
        if (VIEW_SETTING_ROWS.has(command)) return viewRowNow.current(command)
        // Edit › Transform › Scale, Rotate, Skew, Distort, Perspective, Warp: Free Transform's box in that mode.
        const mode = TRANSFORM_MODE_ROWS[command]
        if (mode) return startTransformNow.current(mode)
        if (command === 'select.transformSelection') return startTransformNow.current(undefined, true)
        // While the box is open, a turn or a flip is the box's, and Undo and Redo step through its changes.
        if (transformNow.current.boxNow.current) {
          const turn = TRANSFORM_TURN_ROWS[command]
          if (turn) return transformNow.current.turn(turn)
          if (command === 'edit.undo' || command === 'edit.redo') return transformNow.current.step(command === 'edit.redo')
        }
        // Select › Find Layers: the Layers panel's name search.
        if (command === 'select.findLayers') return findLayersNow.current()
        // Select › Subject says so when it finds none (the selection goes, as the engine's replace does).
        if (command === 'select.subject') {
          return void runNow.current(command).then((answer) => {
            if (answerOf(answer)?.selected === false) sayNow.current('select.noSubject')
          })
        }
        const io = fileIo.current
        if (io && command === 'file.placeEmbedded') return void io.place()
        if (io && (command === 'edit.copy' || command === 'edit.copyMerged')) return io.copy(command)
        if (io && command === 'edit.paste') return io.paste()
        return dialogApi.current ? dialogApi.current.invoke(command) : void runNow.current(command)
      },
      open: (command, values) => dialogApi.current?.open(command, values) ?? false,
      asks: (command) => dialogApi.current?.asks(command) ?? false,
      newDocument: () => dialogApi.current?.newDocument(),
    }),
    [],
  )
  const sayNow = useRef(say)
  sayNow.current = say
  const findLayersNow = useRef(() => undefined as void)
  findLayersNow.current = () => {
    // The Layers panel shown and in front (its group may be hidden: it shows on the next render).
    if (!windows.panels.layers) setWindows({ ...windows, panels: { ...windows.panels, layers: true } })
    let tries = 0
    const reveal = () => {
      dock.current?.showTab('layers')
      const search = document.querySelector<HTMLInputElement>('[data-testid="photo-layers-search"]')
      if (search) {
        search.focus()
        search.select()
      } else if ((tries += 1) < 20) requestAnimationFrame(reveal)
    }
    requestAnimationFrame(reveal)
  }
  // File › New Image… (the engine's row is the host's): Kition's own action, at the top of the File menu.
  // Edit › Free Transform (Cmd+T) is Kition's own row in upstream's place (`kit:edit.freeTransform`).
  const startTransformNow = useRef(startTransform)
  startTransformNow.current = startTransform
  // File's own rows: what the host can do, and nothing it cannot.
  const saveNow = useRef<() => unknown>(() => undefined)
  const settleNow = useRef<() => Promise<boolean>>(async () => true)
  const abilities = useMemo(() => fileAbilities(host), [host])
  const otherFormat = host.readOnly || !host.permissions.export ? null : copyFormat(host.init.document.path || host.init.document.name)
  // What a save leaves out, said before the first one that does (`io/lossNotice.ts`): once what the
  // file holds and the open image does not, which keeps that file from being saved over, and once
  // each what the image has come to hold and a PSD does not, which the save goes without.
  const lossesTold = useRef<{ doc: unknown; unread: boolean; notKept: NotKeptNotice } | null>(null)
  const tellLoss = useCallback(
    (notice: { title: string; message: string } | null) => {
      const action = otherFormat === 'kphoto' ? { label: t('file.saveAsKphoto'), run: () => void writeCopyNow.current('kphoto') } : undefined
      return notice && tellNotice(notice.title, notice.message, { ms: LOSS_NOTICE_MS, action })
    },
    [otherFormat, t],
  )
  useEffect(() => {
    // A dialog's preview is not yet an edit.
    if (readOnly || !state || dialogShown) return
    if (lossesTold.current?.doc !== kitSession.doc) lossesTold.current = { doc: kitSession.doc, unread: false, notKept: new NotKeptNotice() }
    const told = lossesTold.current!
    if (!told.unread && tellLoss(unreadNotice(t, state.unread))) told.unread = true
    tellLoss(told.notKept.next(t, state.notKept))
  }, [kitSession.doc, state, dialogShown, readOnly, tellLoss, t])
  // An autosave the engine is known to refuse is not tried (over a file that was not read whole), and
  // one of a file that carries its own pixels waits for those on their way.
  const holdsSave = (state?.unread.length ?? 0) > 0 || awaitsPixels
  /** File's copies of the image (`io/copies.ts`): Save As, or its other format beside it. Says where the copy is. */
  const writeCopyNow = useRef(async (_copy: 'kphoto' | 'psd' | 'saveAs') => undefined as void)
  writeCopyNow.current = async (copy) => {
    const open = kitSession.doc
    if (!open) return
    const desk: CopyDesk = {
      bytesAs: (name) => open.invoke<Uint8Array>('bytesAs', name),
      lossesIn: async (name) => (JSON.parse(await open.invoke<string>('notKeptIn', name)) as Loss[] | null) ?? [],
      keep: async (file) => assets.current?.keep(file),
      tell: (losses) => tellLoss(notKeptNotice(t, losses)),
      copyName: (name) => t('dialog.copyOf', { name }),
      beside: (path, bytes) => host.exportFile(path, bytes),
      saveAs: async ({ name, format, bytes }) => (await host.service('file.saveAs', { name, format, bytes: bytes.slice().buffer })).path,
    }
    try {
      if (!(await settleNow.current())) return
      const at = open.info.revision
      const { path, name } = host.init.document
      const written = copy === 'saveAs' ? await saveAs(desk, kitSession.path, (state?.unread.length ?? 0) > 0) : { path: await writeBeside(desk, copyPath(path || name, copy)), beside: true }
      if (!written) return
      if (!written.beside) return void toast('success', t('file.savedAs', { path: written.path }))
      toast('success', t('file.copyWritten', { name: written.path.slice(written.path.lastIndexOf('/') + 1) }))
      // Saved as a file of its own (Kition's format, or a copy of one that is not saved over): the
      // person goes on in the new file, in this tab (the host replaces the tab only for a file this
      // frame just wrote; the one that was open stays as last saved), unless the image has changed
      // since: the new file does not hold that.
      if (copy !== 'psd' && docNow.current === open && open.info.revision === at) void host.peer.request('host/open', { link: { path: `/${written.path}` }, placement: 'tab' }).catch(() => undefined)
    } catch (error) {
      reportError(t, t('file.copyFailed'), error)
    }
  }
  const fileActions = useMemo(
    () => ({
      File: [
        // New Image… (Photo's New dialog: size, resolution, background) beside the host's New.
        { label: t('dialog.newDocumentMenu'), icon: TesseraIcons.ImagePlusIcon, onSelect: dialogs.newDocument, testId: 'photo-file-new-document' },
        ...(abilities.open ? [{ label: t('file.open'), icon: TesseraIcons.FolderOpenIcon, onSelect: () => void fileIo.current?.open(), testId: 'photo-file-open' }] : []),
        ...(host.readOnly ? [] : [{ label: t('file.save'), icon: TesseraIcons.SaveIcon, onSelect: () => void saveNow.current(), testId: 'photo-file-save' }]),
        ...(abilities.saveAs ? [{ label: t('file.saveAs'), icon: TesseraIcons.FilePenLineIcon, onSelect: () => void writeCopyNow.current('saveAs'), testId: 'photo-file-save-as' }] : []),
        // The image's other format (H6): a PSD open saves as Kition's own `.kphoto` beside it, and
        // the person goes on in it, in this tab; a `.kphoto` open exports a PSD and stays.
        ...(otherFormat === 'kphoto' ? [{ label: t('file.saveAsKphoto'), icon: TesseraIcons.FilePenLineIcon, onSelect: () => void writeCopyNow.current('kphoto'), testId: 'photo-file-save-as-kphoto' }] : []),
        ...(otherFormat === 'psd' ? [{ label: t('file.exportPsd'), icon: TesseraIcons.FileOutputIcon, onSelect: () => void writeCopyNow.current('psd'), testId: 'photo-file-export-psd' }] : []),
      ],
      // Window › Brush Settings (F5) and Brushes: Kition's own floating windows (an editor's only).
      Window: readOnly ? [] : [
        { label: phrase('Brush Settings'), icon: TesseraIcons.SlidersVerticalIcon, onSelect: () => toggleFloating('brushSettings'), testId: 'photo-window-brush-settings' },
        { label: phrase('Brushes'), icon: TesseraIcons.BrushIcon, onSelect: () => toggleFloating('brushes'), testId: 'photo-window-brushes' },
      ],
    }),
    [t, dialogs, phrase, toggleFloating, abilities, host, readOnly, otherFormat],
  )
  const viewCheck = useCallback((command: string) => viewChecked(viewSettings, command), [viewSettings])
  // The File menu is the SDK's (KitCommon CM-S1): its shared rows, Photo's own between them, and
  // the host's actions the editor offers at the top; the other menus are upstream's catalog.
  const { byId } = editor
  // A viewer's menus leave out the rows that edit (View's guides and slices) and the Window rows of
  // panels and bars it does not have.
  const viewerHides = useMemo(() => (readOnly ? (command: string) => editorOnlyRow(command) || byId.get(command)?.mutates === true : undefined), [readOnly, byId])
  const layersHidden = state != null && state.layers.some((layer) => layer.selected) && state.layers.every((layer) => !layer.selected || !layer.visible)
  const menuTabs = useMemo(
    () =>
      photoMenuTabs({ layersHidden, windows, dock: dockTabs, onKitCommand: runKitCommand, onCommand: dialogs.invoke, before: fileActions, phrase, viewChecked: viewCheck, viewerHides }).map((tab) =>
        tab.id === 'File' ? photoFileTab({ byId, host, t }, { phrase, t, onKitCommand: runKitCommand, onCommand: dialogs.invoke, before: fileActions.File }) : tab,
      ),
    [windows, dockTabs, runKitCommand, dialogs, fileActions, phrase, viewCheck, viewerHides, layersHidden, byId, host, t],
  )
  // Home's tool buttons choose as the rail does (the latest `chooseTool`); the tabs are built again when the tool changes, for its pressed state.
  const chooseToolNow = useRef(chooseTool)
  chooseToolNow.current = chooseTool
  const chooseFromHome = useCallback((id: PhotoToolId) => void chooseToolNow.current(id), [])
  const tabs = useMemo<FrameTab[]>(() => [{ id: 'home', label: t('homeTab'), ribbon: <HomeTab tool={tool} onTool={chooseFromHome} /> }, ...menuTabs], [t, tool, chooseFromHome, menuTabs])

  const cancelText = (focusEditor: boolean) => {
    focusAfterText.current = focusEditor
    setTextDirty(false)
    setTextDraft(null)
  }
  // New text takes the Type tool's options (with its anti-aliasing, in one step) and the foreground colour.
  // Enter (`goOn`) goes on editing it on the canvas, on a new line, in the same history step.
  const placeText = (text: string, focusEditor: boolean, goOn = false) => {
    const draft = textDraft
    if (!draft) return Promise.resolve(false)
    focusAfterText.current = focusEditor
    setTextPending(true)
    const generation = toolGenerationNow.current
    const navigation = textNavigation.current
    const key = sessionKey()
    const font = pendingTypeFont(doc)
    const create = (choice: Partial<ToolOptions> = {}) => generation === toolGenerationNow.current
      ? run('text.add', { x: Math.round(draft.x), y: Math.round(draft.y), text, color: toEngine(fg), orientation: draft.orientation, ...toolParams('Type', { ...options, ...choice }), coalesce: key })
      : Promise.resolve(null)
    // A font selection is an editing intent even before metadata answers. Capture its result
    // for this draft; later option changes still belong to the next draft (UI38).
    return (font ? font.then((choice) => choice ? create(choice) : null) : create()).then((result) => {
      if (result !== null) {
        setTextDirty(false)
        setTextDraft(null)
        if (goOn) void continueText(result, key, navigation, revisionNow())
      }
      // Restore typing only if focus is still in the workspace; preserve a later field choice.
      else focusText.current = document.activeElement === workspace.current
      setTextPending(false)
      return result !== null
    })
  }

  // The text being typed, a font being chosen and the commands still running become part of the
  // image before a file of it is written; false when one of them could not.
  const settleText = async () => {
    if (typeSession.active) await typeSession.commit()
    const actions = textActions.current
    if (actions && !(await actions.commit())) return false
    const fonts = await Promise.all(pendingFontChoices(doc))
    if (fonts.some((choice) => choice === null)) return false
    // A requested Undo/Redo may still be waiting on the worker and have no new revision
    // yet. Include commands already submitted before taking the save's content boundary.
    await Promise.allSettled([...pendingCommands.current])
    return true
  }
  settleNow.current = settleText
  // Every editor Save entry point must finish a draft, including one left open in text options.
  // Repeated requests for the same content share a write; newer edits request a follow-up.
  saveNow.current = () => saveWithText()
  const saveWithText = () => {
    if (textSave.current) {
      const target = textSaveTarget.current
      if (target && (target.draft !== textDraftId.current || (target.revision !== null && (target.revision !== doc?.info.revision || target.command !== commandSequence.current)))) textSaveAgain.current = true
      return textSave.current
    }
    const saving = (async () => {
      do {
        textSaveAgain.current = false
        const target = { draft: textDraftId.current, revision: null as number | null, command: commandSequence.current }
        textSaveTarget.current = target
        if (!(await settleText())) return
        // A draft's own commit changes revision. Compare later requests with its committed
        // revision, so repeating Save during that commit does not schedule a duplicate write.
        target.revision = doc?.info.revision ?? null
        target.command = commandSequence.current
        await editor.save()
      } while (textSaveAgain.current)
    })().finally(() => {
      textSave.current = null
      textSaveTarget.current = null
    })
    textSave.current = saving
    return saving
  }

  /** The layer id a `text.add` answered (its JSON), or null. */
  const createdLayer = (result: string | null): number | null => {
    try {
      const layer = result ? (JSON.parse(result) as { layer?: unknown }).layer : null
      return typeof layer === 'number' ? layer : null
    } catch {
      return null
    }
  }
  /** After Enter on new text: edit it on the canvas, the caret on a new line, if nothing came between. */
  const continueText = async (result: string | null, key: string, navigation: number, revision: number) => {
    const layer = createdLayer(result)
    if (layer == null) return
    // Let the field go and the keyboard come back to the canvas first.
    await new Promise<void>((resolve) => requestAnimationFrame(() => resolve()))
    if (navigation !== textNavigation.current || revisionNow() !== revision || document.activeElement !== workspace.current) return
    await typeSession.start({ layer, created: true, key, pendingBreak: true })
  }
  /** Edits type layer `layer` with `select` selected (its caret when empty); the layer becomes the active one first. */
  const startEditing = async (layer: number, select: TextRange) => {
    // A fully locked layer refuses every edit: say so once instead of at every key.
    if (stateNow.current?.layers.find((item) => item.id === layer)?.locks.all) {
      say('type.locked')
      return false
    }
    if (stateNow.current?.activeLayer !== layer && (await run('layer.select', { layer, mode: 'replace' })) === null) return false
    return typeSession.start({ layer, select })
  }
  /** Chooses the Type tool for a layer's orientation, then edits it (the Move tool's double click, a Layers thumbnail's). */
  const editLayerText = async (layer: number, select: (length: number) => TextRange) => {
    if (editor.host.readOnly) return
    const info = await query<{ text: string; orientation: string }>('text.info', { layer })
    if (!info || typeof info.text !== 'string') return
    const next: PhotoToolId = info.orientation === 'vertical' ? 'VerticalType' : 'Type'
    if (next !== tool) await chooseToolNow.current(next)
    await startEditing(layer, select(Array.from(info.text).length))
  }
  editTextAtNow.current = async (pointer) => {
    const hit = await query<{ layer: number; index: number }>('text.hitTest', { x: pointer.x, y: pointer.y })
    if (typeof hit?.layer === 'number') await editLayerText(hit.layer, () => [hit.index, hit.index])
  }
  const typeEditingApi = useMemo<TypeEditing>(() => ({ target: typeSession.target, editLayer: (layer) => void editLayerTextNow.current(layer, (length) => [0, length]) }), [typeSession])
  const editLayerTextNow = useRef(editLayerText)
  editLayerTextNow.current = editLayerText
  /** A new paragraph box dragged out: an empty paragraph layer, edited at once (removed if left empty). */
  const placeParagraph = async (box: [number, number, number, number], orientation: 'horizontal' | 'vertical', navigation: number) => {
    const key = sessionKey()
    const result = await run('text.add', { frame: { x: box[0], y: box[1], width: box[2], height: box[3] }, text: '', color: toEngine(colorsNow.current.foreground), orientation, ...toolParams('Type', optionsNow.current), coalesce: key })
    const layer = createdLayer(result)
    if (layer == null || navigation !== textNavigation.current) return
    await typeSession.start({ layer, created: true, key, select: [0, 0] })
  }
  /** A Type tool press with no text edited: on type it edits it; elsewhere a click places point text, a drag a paragraph box. */
  const freshTypePress = (pointer: KitPointer, orientation: 'horizontal' | 'vertical'): ReturnType<KitTool['begin']> => {
    // The old draft can be unfocused after visiting its options. Finish it before replacing it; a
    // rejected command keeps the old draft available for retry. Only the latest press may go on.
    const navigation = ++textNavigation.current
    const draftActions = textActions.current
    const finished = Promise.all([draftActions ? draftActions.commit(false) : Promise.resolve(true), typeSession.settled()]).then(([committed]) => committed)
    const from = { x: pointer.canvasX, y: pointer.canvasY }
    // Counted now: a double click's second press can come before the first one's edit has started.
    const clicks = typeSession.countPress(from)
    let last = pointer
    let moved = false
    let onType = false
    let release: (outcome: 'cancel' | [number, number, number, number] | null) => void = () => undefined
    const released = new Promise<'cancel' | [number, number, number, number] | null>((resolve) => {
      release = resolve
    })
    void (async () => {
      if (!(await finished) || navigation !== textNavigation.current) return
      // A Shift-press makes new text even over type (the way to start text on text).
      const hit = !pointer.shift && !editor.host.readOnly ? await query<{ layer: number; index: number }>('text.hitTest', { x: pointer.x, y: pointer.y }) : null
      if (navigation !== textNavigation.current) return
      if (typeof hit?.layer === 'number') {
        onType = true
        if (!(await startEditing(hit.layer, [hit.index, hit.index]))) return
        typeSession.press(pointer, from, false, clicks)
        if (moved) typeSession.dragTo(last)
        return
      }
      const outcome = await released
      if (outcome === 'cancel' || navigation !== textNavigation.current) return
      if (outcome) return void placeParagraph(outcome, orientation, navigation)
      focusText.current = true
      setTextDirty(false)
      setTextDraft({ id: ++textDraftId.current, x: pointer.x, y: pointer.y, left: pointer.canvasX, top: pointer.canvasY, orientation })
    })()
    return {
      move: (at, { overlay }) => {
        last = at
        moved = moved || Math.hypot(at.canvasX - from.x, at.canvasY - from.y) >= 3
        if (onType) {
          if (typeSession.active && moved) typeSession.dragTo(at)
          return
        }
        if (!isBoxDrag(from, { x: at.canvasX, y: at.canvasY })) return overlay.clear()
        // The paragraph box being dragged out.
        overlay.draw((context, toScreen) => {
          const a = toScreen(pointer.x, pointer.y)
          const b = toScreen(at.x, at.y)
          context.beginPath()
          context.rect(Math.min(a.x, b.x) + 0.5, Math.min(a.y, b.y) + 0.5, Math.abs(b.x - a.x), Math.abs(b.y - a.y))
          dashed(context)
        })
      },
      end: (at, { overlay }) => {
        last = at
        overlay.clear()
        release(!onType && isBoxDrag(from, { x: at.canvasX, y: at.canvasY }) ? dragBox(pointer, at) : null)
        if (onType && typeSession.active) {
          if (moved) typeSession.dragTo(at)
          typeSession.focusInput()
        }
      },
      cancel: ({ overlay }) => {
        overlay.clear()
        release('cancel')
      },
    }
  }
  typePressNow.current = (pointer, orientation, { viewport }) => {
    if (typeSession.active) {
      const screen = { x: pointer.canvasX, y: pointer.canvasY }
      const toScreen = (x: number, y: number) => viewport.toScreen(x, y)
      const handle = typeSession.handleAt(screen, toScreen)
      if (handle) {
        // A paragraph box's handle: the box follows the drag, its text wrapping as it goes.
        return {
          move: (at) => typeSession.resize(handle, at),
          end: (at) => {
            typeSession.resize(handle, at)
            typeSession.focusInput()
          },
        }
      }
      const zoom = canvas.current?.view()?.zoom ?? 1
      if (typeSession.contains(pointer, 4 / zoom)) {
        // On the edited text: the caret goes there (two clicks a word, three a paragraph), a drag selects.
        typeSession.press(pointer, screen, pointer.shift)
        let moved = false
        return {
          move: (at) => {
            moved = moved || Math.hypot(at.canvasX - screen.x, at.canvasY - screen.y) >= 3
            if (moved) typeSession.dragTo(at)
          },
          end: (at) => {
            if (moved) typeSession.dragTo(at)
            typeSession.focusInput()
          },
        }
      }
      // Elsewhere the press commits the edit, then does what a press does with nothing edited.
      void typeSession.commit()
    }
    return freshTypePress(pointer, orientation)
  }
  typeHoverNow.current = (pointer, { viewport }) => {
    const handle = typeSession.active ? typeSession.handleAt({ x: pointer.canvasX, y: pointer.canvasY }, (x, y) => viewport.toScreen(x, y)) : null
    setToolCursor(handle ? (handle === 'n' || handle === 's' ? 'ns-resize' : handle === 'e' || handle === 'w' ? 'ew-resize' : handle === 'nw' || handle === 'se' ? 'nwse-resize' : 'nesw-resize') : null)
  }
  /** Undo, Redo and Save from the keys of text being edited: the edit is committed first. */
  const typeAction = async (kind: 'undo' | 'redo' | 'save') => {
    await typeSession.commit()
    workspace.current?.focus({ preventScroll: true })
    if (kind === 'save') await saveWithText()
    else await run(kind === 'undo' ? 'edit.undo' : 'edit.redo', {})
  }

  /** The document point under page point (`clientX`, `clientY`), or null before the canvas is laid out. */
  const documentAt = (clientX: number, clientY: number) => {
    const surface = workspace.current?.querySelector('[data-testid="kit-canvas-surface"]')
    const shownView = canvas.current?.view()
    if (!surface || !shownView) return null
    const box = surface.getBoundingClientRect()
    return { x: shownView.x + (clientX - box.left) / (shownView.zoom || 1), y: shownView.y + (clientY - box.top) / (shownView.zoom || 1), zoom: shownView.zoom || 1 }
  }
  // The canvas's menu: read what is under the pointer, then show the tool's rows.
  const menuSerial = useRef(0)
  // Read when the menu opens and when a row runs: this render's paths and tools.
  const pathsNow = {
    current: {
    target: async () => {
      const view = paths.get()
      return view.shape ? { kind: 'shape' as const } : view.work ? { kind: 'work' as const } : null
    },
    partAt: (_target: { kind: 'work' | 'shape' }, p: { x: number; y: number }, zoom: number): 'anchor' | 'segment' | null => {
      const part = partAtPoint(paths.get(), [p.x, p.y], 6 / zoom)
      return part?.anchor ? 'anchor' : part?.segment ? 'segment' : null
    },
    editPoint: (kind: 'addAnchor' | 'deleteAnchor', p: { x: number; y: number }) => editPointAt(env, kind, [p.x, p.y], canvas.current?.view()?.zoom ?? 1),
    },
  }
  openCanvasMenuNow.current = (at, meta) => {
    const box = transformNow.current.boxNow.current
    if (brushLikeNow.current && !meta && !box) return setBrushPicker(at)
    const serial = ++menuSerial.current
    const point = documentAt(at.x, at.y)
    const now = stateNow.current
    void (async () => {
      const inside = point != null && now != null && point.x >= 0 && point.y >= 0 && point.x < now.width && point.y < now.height
      const picked = (meta || tool === 'Move') && inside ? await query<{ layers?: { layer: number; name: string }[] }>('layer.pickAt', { x: Math.floor(point.x), y: Math.floor(point.y), list: true, select: false }) : null
      const pathTool = PATH_TOOLS.has(tool) && !meta
      const target = pathTool ? await pathsNow.current.target() : null
      const latest = stateNow.current
      const active = latest?.layers.find((layer) => layer.id === latest.activeLayer)
      const context: CanvasMenuContext = {
        tool,
        layersOnly: meta,
        hasSelection: latest?.hasSelection ?? false,
        layer: active ? { kind: active.kind, background: active.background } : null,
        layersHere: (picked?.layers ?? []).map((layer) => ({ id: layer.layer, name: shownName(latest?.layers.find((row) => row.id === layer.layer) ?? { name: layer.name, background: false }, phrase) })),
        activeLayer: latest?.activeLayer ?? null,
        typeEditing: typeSession.active || textDraft != null,
        path: target?.kind ?? null,
        pathPart: pathTool && target && point ? pathsNow.current.partAt(target, point, point.zoom) : null,
        penOpen: tool === 'Pen' && pending.current?.tool === 'Pen',
        cropping: cropNow.current != null && !cropNow.current.initial,
        sampleSize: optionsFor(optionsState, 'Eyedropper').sampleSize,
        transform: box ? { mode: box.warp ? 'warp' : box.mode, whole: box.whole } : null,
      }
      // New Comment, last, for a person who may comment: at the point the menu opened at, in every
      // tool's menu (plan 5.2 D10). Not in the list of the layers under the pointer (Cmd held),
      // which is a picker of its own.
      const rows = canComment && !meta ? [...canvasMenuRows(context), { kind: 'separator' as const }, { kind: 'item' as const, label: t('comment.new'), action: { own: 'comment' as const } }] : canvasMenuRows(context)
      if (serial !== menuSerial.current || !rows.length) return
      setCanvasMenu({ at, rows, point })
    })()
  }
  /** A choice in the canvas's menu: a command (a "…" one through its dialog), a layer, or the editor's own action. */
  const chooseFromCanvasMenu = (row: Extract<CanvasMenuRow, { kind: 'item' }>, point: { x: number; y: number } | null) => {
    const action = row.action
    if ('own' in action && action.own === 'comment') {
      // On the words selected in the type being edited, else at the point the menu opened at.
      const words = selectedWords()
      return startComment(words ? { kind: 'words', ...words } : point && point.x >= 0 && point.y >= 0 ? { kind: 'point', x: point.x, y: point.y } : null)
    }
    workspace.current?.focus({ preventScroll: true })
    if ('layer' in action) return void run('layer.select', { layer: action.layer, mode: 'replace' })
    if ('command' in action) return action.params ? void run(action.command, action.params) : dialogs.invoke(action.command)
    if (action.own === 'freeTransform') return startTransform()
    if (action.own === 'transformMode') return startTransform(action.value as TransformMode | 'warp')
    if (action.own === 'transformTurn') return transform.turn(action.value as BoxTurn)
    if (action.own === 'warpSplit') return transform.splitAt(action.value as SplitKind | 'remove', point ?? undefined)
    if (action.own === 'editType') {
      const layer = stateNow.current?.activeLayer
      return layer != null ? void editLayerTextNow.current(layer, (length) => [0, length]) : undefined
    }
    if (action.own === 'commitType') return void (typeSession.active ? typeSession.commit() : textActions.current?.commit())
    if (action.own === 'cancelType') return void (typeSession.active ? typeSession.cancel() : textActions.current?.cancel())
    if (action.own === 'cropCommit') return void applyCrop()
    if (action.own === 'cropCancel') return cancelCrop()
    if (action.own === 'sampleSize' && action.value) return setToolOptions('Eyedropper', { sampleSize: action.value })
    if (action.own === 'view' && action.value) return viewCommand(action.value)
    if (action.own === 'closePath') return pending.current?.tool === 'Pen' ? (pending.current as PendingClicks & { close?: () => void }).close?.() : undefined
    if ((action.own === 'deleteAnchor' || action.own === 'addAnchor') && point) return void pathsNow.current.editPoint(action.own, point)
  }
  const chooseFromCanvasMenuNow = useRef(chooseFromCanvasMenu)
  chooseFromCanvasMenuNow.current = chooseFromCanvasMenu
  /** The menu key or Shift+F10: the canvas's menu at the pointer (the canvas's centre when the pointer is elsewhere). */
  const menuFromKeys = () => {
    const surface = workspace.current?.querySelector('[data-testid="kit-canvas-surface"]')
    if (!surface) return
    const box = surface.getBoundingClientRect()
    const over = canvasPointer.get()
    openCanvasMenuNow.current(over ? { x: box.left + over.x, y: box.top + over.y } : { x: box.left + box.width / 2, y: box.top + box.height / 2 }, false)
  }

  // Arrow keys nudge: Free Transform's box, the crop frame, the active
  // layer (its selected pixels with a selection) with the Move tool or Cmd held, and the selection's
  // outline with a selection tool; 1 screen pixel, 10 document pixels with Shift. Bundled presses are one step.
  const pathNudge = useRef({ at: 0, key: '' })
  const nudge = (event: KeyboardEvent<HTMLDivElement>, command: boolean): boolean => {
    const arrow = ARROWS[event.key.toLowerCase()]
    if (!arrow || (event.target instanceof Element && event.target.closest(OWN_KEYS))) return false
    const step = nudgeStep(canvas.current?.view()?.zoom ?? 1, event.shiftKey)
    const [dx, dy] = [arrow[0] * step, arrow[1] * step]
    const box = transformNow.current.boxNow.current
    if (box) {
      transformNow.current.move(dx, dy)
      return true
    }
    const frame = cropNow.current
    if (frame && !frame.initial) {
      updateCrop({ ...frame, x: frame.x + dx, y: frame.y + dy }, true)
      return true
    }
    // A path's selected anchors (the path tools), one step for presses in a row.
    if (PATH_EDIT_TOOLS.has(tool) && paths.get().selected?.anchors.length) {
      const at = Date.now()
      if (at - pathNudge.current.at > 1000) pathNudge.current.key = `photo-path-nudge-${at}`
      pathNudge.current.at = at
      void nudgeAnchors(env, dx, dy, pathNudge.current.key)
      return true
    }
    const now = stateNow.current
    const active = now?.layers.find((layer) => layer.id === now.activeLayer)
    if (tool === 'Move' || (command && temporaryMove)) {
      if (!active) return true
      if (now?.hasSelection && active.kind === 'Pixel') {
        if ((active.locks.position || active.locks.all) && !active.background) say('move.locked')
        else nudges.nudge('float', 'select.float', dx, dy, { copy: false })
      } else if (active.background || active.locks.position || active.locks.all) say('move.locked')
      else nudges.nudge('layer', 'layer.translate', dx, dy)
      return true
    }
    if (OUTLINE_TOOLS.has(tool) && now?.hasSelection && !pending.current && !command) {
      nudges.nudge('outline', 'select.transformSelection', dx, dy)
      return true
    }
    return false
  }

  // The editor's keys (kit-editor's canvas drops the drag under way on Escape): Enter and Escape finish
  // or drop Free Transform, a crop or a several-click tool (Pen, Polygonal Lasso; Backspace takes its
  // last point back), Cmd+T opens Free Transform, arrows nudge, [ and ] size the brush (Shift: its
  // hardness), number keys set its opacity (Shift: flow), X swaps the colors, D resets them, letters
  // choose tools. An Escape with none of these to drop is not taken, so in Focus it leaves Focus
  // (KitPointer 4.4); nor is one on the crop tool's untouched first frame.
  const keyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const command = event.metaKey || event.ctrlKey
    const key = event.key.toLowerCase()
    // Text being edited while the keyboard is elsewhere in the editor (after the options bar, say):
    // Escape cancels it and Cmd+Enter commits it, as in its own field.
    if (typeSession.active && !(event.target instanceof Element && event.target.closest(OWN_KEYS))) {
      if (key === 'escape') {
        void typeSession.cancel()
        return true
      }
      if (key === 'enter' && (command || event.code === 'NumpadEnter')) {
        void typeSession.commit()
        return true
      }
    }
    // The menu key and Shift+F10: the canvas's menu.
    if ((event.key === 'ContextMenu' || (event.shiftKey && !command && !event.altKey && event.key === 'F10')) && !(event.target instanceof Element && event.target.closest('input, select, [role="menu"], [role="menuitem"]'))) {
      menuFromKeys()
      return true
    }
    // View's own rows' keys: Cmd+R Rulers, Cmd+; Guides, Cmd+' Grid, Cmd+H Extras, Cmd+Shift+; Snap, Cmd+Alt+; Lock Guides.
    // Select › Find Layers' key goes to the Layers panel's name search, as its row does.
    if (shortcutMatches(FIND_LAYERS_KEY, event, undefined, true)) {
      findLayersNow.current()
      return true
    }
    const viewKey = VIEW_KEY_ROWS.find((row) => shortcutMatches(row.shortcut!, event, undefined, true))
    if (viewKey) {
      viewRowNow.current(viewKey.command)
      return true
    }
    // A viewer's other keys: the menus' (F7 Layers) only. Delete and Backspace, the tools' letters
    // and keys ([ and ], X, D, Q, digits) and Cmd+T reach nothing, so no editing key gets a refusal.
    if (readOnly) {
      if (event.target instanceof Element && event.target.closest(OWN_KEYS)) return false
      if (!command && !event.altKey && (key === 'delete' || key === 'backspace' || (event.key.length === 1 && event.key !== ' ' && event.key !== '\\'))) return true
      return menuKeys.current?.(event) ?? false
    }
    const box = transformNow.current.boxNow.current
    const frame = cropNow.current
    if (box && key === 'enter') void transformNow.current.commit()
    else if (box && key === 'escape') void transformNow.current.cancel()
    else if (box && command && !event.altKey && key === 'z') transformNow.current.step(event.shiftKey)
    else if (command && !event.altKey && !event.shiftKey && key === 't') startTransform()
    else if (frame && !frame.initial && command && !event.altKey && !event.shiftKey && key === 'z') undoCrop()
    else if (menuKeys.current?.(event)) return true
    else if (frame && !frame.initial && key === 'enter') void applyCrop()
    else if (frame && !frame.initial && key === 'escape') cancelCrop()
    else if (pending.current && key === 'enter') pending.current.finish()
    // Escape finishes the Pen's path as Enter does; it drops the other tools' clicks.
    else if (pending.current && key === 'escape') (pending.current.tool === 'Pen' ? pending.current.finish() : pending.current.cancel())
    else if (pending.current?.back && (key === 'backspace' || key === 'delete')) pending.current.back()
    // Delete on a path's selected anchors takes them out; Escape lets them go.
    else if (PATH_EDIT_TOOLS.has(tool) && paths.get().selected?.anchors.length && (key === 'backspace' || key === 'delete') && !command && !(event.target instanceof Element && event.target.closest(OWN_KEYS))) void deleteSelectedAnchors(env)
    else if (PATH_EDIT_TOOLS.has(tool) && paths.get().selected?.anchors.length && key === 'escape' && !command) {
      paths.set({ ...paths.get(), selected: null })
    }
    // Delete with a slice chosen takes the slice, never the layer.
    else if (tool === 'SliceSelect' && measures.get().chosen != null && (key === 'backspace' || key === 'delete') && !command && !(event.target instanceof Element && event.target.closest(OWN_KEYS))) void deleteChosenSlice(env)
    // Escape gives Straighten up.
    else if (straighteningNow.current && key === 'escape' && !command) setStraightening(false)
    else if (nudge(event, command)) return true
    // Delete or Backspace with no selection deletes the selected layers; with one the
    // engine's Clear takes the key, as before.
    else if ((key === 'backspace' || key === 'delete') && !command && !event.altKey && !event.shiftKey && !stateNow.current?.hasSelection && !typeSession.active && !(event.target instanceof Element && event.target.closest(OWN_KEYS))) {
      if (!editor.enabled('layer.delete')) return false
      void run('layer.delete', {})
    }
    else if (command || event.altKey) return false
    else if (event.code === 'BracketLeft' || event.code === 'BracketRight') stepBrush(event.code === 'BracketRight' ? 1 : -1, event.shiftKey)
    else if (/^Digit[0-9]$/.test(event.code) && !(event.target instanceof Element && event.target.closest(OWN_KEYS))) typeDigit(Number(event.code.slice(5)), event.shiftKey)
    else if (event.key === 'F5') toggleFloating('brushSettings')
    else if (key === 'x') colors.swap()
    else if (key === 'd') colors.reset()
    else return toolKeys.current?.(event) ?? false
    return true
  }

  // File › Export… (KitCommon CM-F): the frame's dialog over file.export, with the image or the
  // selected layer, and the exported file as its preview.
  const exportOptions = usePhotoExportOptions({ engine: session.doc, info: state, t })
  // The brush panels change the shared brush's options (size, hardness, pressure) as the bar does.
  const brushOptions = useMemo<BrushOptions>(() => ({ size: options.size, hardness: options.hardness, set: (patch) => setToolOptions(tool, patch) }), [options.size, options.hardness, setToolOptions, tool])
  const smoothing = useMemo(() => ((SMOOTHING_TOOLS as readonly string[]).includes(tool) ? { value: options.smoothing, set: (value: number) => setToolOptions(tool, { smoothing: value }) } : null), [tool, options.smoothing, setToolOptions])
  const brushSettingsBody = useCallback(() => <BrushSettingsPanel options={brushOptions} smoothing={smoothing} />, [brushOptions, smoothing])
  const brushesBody = useCallback(() => <BrushPresets options={brushOptions} testId="photo-brushes" />, [brushOptions])
  const floatingPanels = useMemo<FloatingPanel[]>(
    () =>
      floating.flatMap((id): FloatingPanel[] =>
        id === 'brushSettings' ? [{ id, title: phrase('Brush Settings'), render: brushSettingsBody }] : id === 'brushes' ? [{ id, title: phrase('Brushes'), render: brushesBody }] : [],
      ),
    [floating, phrase, brushSettingsBody, brushesBody],
  )
  const closeFloating = useCallback((id: string) => setFloating((open) => open.filter((item) => item !== id)), [])
  // View's own rows (Rulers, Show, Snap…) have no engine command: the editor answers them, so they are live.
  const editorEnabled = editor.enabled
  // Image › Crop crops to the selection: without one it is greyed out rather than failing.
  const hasSelection = state?.hasSelection ?? false
  // Edit › Transform › Distort, Perspective and Warp move corners alone, which type and shapes take only rasterized (the engine's rule; the rows are greyed otherwise).
  const photoEnabled = useCallback(
    (command: string) =>
      VIEW_SETTING_ROWS.has(command) ||
      (command in TRANSFORM_MODE_ROWS ? !PIXEL_MODES.has(TRANSFORM_MODE_ROWS[command]) || (activeKind !== 'Shape' && activeKind !== 'Type') : editorEnabled(command) && (command !== 'image.crop' || hasSelection)),
    [editorEnabled, hasSelection, activeKind],
  )
  const surfaceBox = useCallback(() => workspace.current?.querySelector('[data-testid="kit-canvas-surface"]')?.getBoundingClientRect() ?? null, [])
  const dropGuide = useCallback((orientation: 'horizontal' | 'vertical', position: number) => void typeRun.current('view.newGuide', { orientation, position }), [])
  const rulerLabel = useCallback((side: 'top' | 'left') => t(side === 'top' ? 'ruler.top' : 'ruler.left'), [t])

  // The Gradient tool's bar shows the selected gradient layer's settings, and changes them with the tool's own.
  const barOptions = layerGradient ? { ...options, gradientStyle: layerGradient.style, reverse: layerGradient.reverse, dither: layerGradient.dither, gradientMode: activeLayer?.blend ?? options.gradientMode } : options
  const setBarOptions = (patch: Partial<typeof options>) => {
    setToolOptions(tool, patch)
    if (!layerGradient) return
    const { layer } = layerGradient
    const edit = { ...(patch.gradientStyle != null && { style: patch.gradientStyle }), ...(patch.reverse != null && { reverse: patch.reverse }), ...(patch.dither != null && { dither: patch.dither }) }
    if (Object.keys(edit).length) void run('gradient.fill.set', { layer, ...edit })
    if (patch.gradientMode != null) void run('layer.setProps', { layer, blend: patch.gradientMode })
  }

  return (
    <KitEditorProvider editor={{ ...editor, enabled: photoEnabled, save: saveWithText, session: { ...session, dirty: session.dirty || textDirty } }}>
      <TileArrivals.Provider value={tileArrivals}>
      <TypeEditingContext.Provider value={typeEditingApi}>
      <PhotoCommentsContext.Provider value={photoComments}>
      <DialogsProvider value={dialogs}>
      <ColorPickerProvider sample={sampleAt}>
      <PresetsProvider value={presets}>
      <GradientEditorProvider colors={colors}>
        <PhotoFrame
          // An edit saves itself a moment later (KitCommon CM-S11): the top bar says Saved, and Save
          // shows only while an edit waits. A read-only document has nothing to save. While a
          // dialog is open its preview is on the canvas, not yet an edit: nothing saves until it
          // closes (OK keeps the step, Cancel takes it away).
          autosave={readOnly ? false : { waiting: dialogShown || holdsSave }}
          tabs={tabs}
          defaultTab="home"
          options={
            windows.options ? (
              <OptionsBar
                tool={tool}
                o={barOptions}
                set={setBarOptions}
                foreground={fg}
                background={bg}
                setForeground={(value) => colors.set({ foreground: value })}
                setBackground={(value) => colors.set({ background: value })}
                layer={activeLayer ? { id: activeLayer.id, kind: activeLayer.kind } : null}
                crop={{ proposed: crop != null && !crop.initial, commit: () => void applyCrop(), cancel: cancelCrop, straightening, straighten: () => { setStraightening((on) => !on); workspace.current?.focus({ preventScroll: true }) } }}
                brushSettings={{ open: floating.includes('brushSettings'), toggle: () => toggleFloating('brushSettings') }}
                symmetry={state?.symmetry?.mode ?? null}
                workPath={hasWorkPath}
                measures={measures}
                gradient={layerGradient}
                transform={
                  transform.box && transform.fields
                    ? {
                        fields: transform.fields,
                        set: transform.setFields,
                        linked: transform.linked,
                        link: transform.setLinked,
                        interpolation: transform.box.interpolation,
                        setInterpolation: transform.setInterpolation,
                        warp: transform.box.warp,
                        canWarp: !transform.box.whole,
                        outline: transform.box.layer === null,
                        switchWarp: () => {
                          transform.start(transform.box?.warp ? transform.box.mode : 'warp', transform.box?.layer === null)
                          workspace.current?.focus({ preventScroll: true })
                        },
                        setStyle: transform.setStyle,
                        setNumbers: transform.setNumbers,
                        setGrid: transform.setGrid,
                        armSplit: transform.armSplit,
                        commit: () => void transform.commit(),
                        cancel: () => void transform.cancel(),
                        release: () => workspace.current?.focus({ preventScroll: true }),
                      }
                    : null
                }
                text={{
                  editing: textDraft != null || typeEditing,
                  submitting: textPending,
                  layer: typeTarget?.layer ?? null,
                  commit: () => (typeSession.active ? void typeSession.commit() : textActions.current?.commit()),
                  cancel: () => (typeSession.active ? void typeSession.cancel() : textActions.current?.cancel()),
                }}
                cloneSourceSet={cloneSource != null}
                view={{ fit: () => canvas.current?.fit(), fill: () => viewCommand('kit:view.fillScreen'), actual: () => canvas.current?.zoomTo(1) }}
                brushPicker={setBrushPicker}
              />
            ) : undefined
          }
          canvas={canvas}
          statusBar={windows.status}
          hiddenCommands={isHiddenCommand}
          onKeyDown={keyDown}
          status={state ? <PhotoStatus info={state} tool={tool} /> : null}
          zoom={zoom}
          zoomControl={ZOOM_CONTROL}
          exportOptions={exportOptions}
          commentOptions={commentOptions}
          ownKeys={manifest.ui.keys}
          rail={
            <PhotoToolRail active={tool} onChoose={chooseTool} shown={windows.toolbar} keys={toolKeys} onView={(fit) => (fit ? canvas.current?.fit() : canvas.current?.zoomTo(1))}>
              <KitElement id="control:colors">
                <div className="photo-colors" title={t('colors')}>
                  {/* Each chip opens the Color Picker; the colour follows the picker as it moves. */}
                  <ColorWell className="photo-color photo-color-background" value={bg} label={phrase('Set background color')} title={t('color.title.background')} onChange={(value) => colors.set({ background: value })} onLive={(value) => colors.set({ background: value })} testId="photo-background" />
                  <ColorWell className="photo-color photo-color-foreground" value={fg} label={phrase('Set foreground color')} title={t('color.title.foreground')} onChange={(value) => colors.set({ foreground: value })} onLive={(value) => colors.set({ foreground: value })} testId="photo-foreground" />
                  <span className="photo-color-actions">
                    <IconButton icon={SwapColorsIcon} label={t('swapColors')} onClick={colors.swap} data-testid="photo-colors-swap" />
                    <IconButton icon={DefaultColorsIcon} label={t('defaultColors')} onClick={colors.reset} data-testid="photo-colors-reset" />
                  </span>
                </div>
              </KitElement>
              {/* Upstream's Quick Mask button under the chips (Q, as Select › Edit in Quick Mask Mode). */}
              <KitElement id="control:quickMask">
                <span className="photo-rail-modes">
                  <IconButton
                    icon={QuickMaskIcon}
                    label={phrase(quickMask ? 'Edit in Standard Mode  (Q)' : 'Edit in Quick Mask Mode  (Q)')}
                    pressed={quickMask}
                    disabled={!editor.enabled('select.editInQuickMaskMode')}
                    onClick={() => void run('select.editInQuickMaskMode', {})}
                    data-testid="photo-quick-mask"
                  />
                </span>
              </KitElement>
            </PhotoToolRail>
          }
          panels={
            state ? (
              <PhotoDock
                state={{
                  info: state,
                  maskTarget,
                  onMaskTarget: setMaskTarget,
                  colors,
                  typeOptions: optionsFor(optionsState, 'Type'),
                  setTypeOptions: (patch) => setToolOptions('Type', patch),
                  typing: textDraft != null,
                  pointer,
                  view,
                  canvas,
                }}
                windows={windows}
                dock={dock}
              />
            ) : null
          }
        >
          <PhotoMenuKeys showShortcuts={showShortcuts} onKitCommand={runKitCommand} keys={menuKeys} dialogs={dialogs} />
          <PhotoDialogs api={dialogApi} onShown={setDialogShown} info={state} colors={colors} prefs={{ value: prefs, save: savePrefs }} onPlace={() => void fileIo.current?.place()} colorRange={colorRangeHost} />
          <PhotoFileIo api={fileIo} workspace={workspace} canvas={canvas} size={state ? { width: state.width, height: state.height } : null} editing={() => typeSession.active || textDraft != null} />
          <GradientEditorOutlet />
          <ColorPickerOutlet />
          <StopColor ask={stopAsk} onDone={() => setStopAsk(null)} />
          <div className="kui-row photo-workspace" ref={workspace} tabIndex={-1} data-testid="photo-workspace" data-rulers={viewSettings.rulers ? '' : undefined} data-guides={JSON.stringify(guides)} data-ants={overlays.animated ? '' : undefined}>
            {viewSettings.rulers ? <Rulers view={view} pointer={canvasPointer} surface={surfaceBox} onDraft={setGuideDraft} onDrop={dropGuide} label={rulerLabel} editable={!readOnly} /> : null}
            <PhotoCanvas
              activeTool={tool}
              onDenied={denyTools}
              held={held}
              temporaryMove={temporaryMove}
              resizeBrush={sized ? resizeBrush : null}
              wheelZooms={prefs.zoomWithWheel}
              cursor={toolCursor ?? (outline != null || resizing ? 'none' : null)}
              viewport={viewport}
              canvas={canvas}
              viewMemory={viewMemory}
              panBounds={panBounds}
              tool={trackedTool}
              decorate={overlays.decorate}
              animated={overlays.animated}
              onView={(next) => {
                setZoom(next.zoom)
                setShown((before) => (before && before.zoom === next.zoom && before.width === next.width && before.height === next.height ? before : { zoom: next.zoom, width: next.width, height: next.height }))
                view.set(next)
                // The view, for the scroll test's checks (zoom and the document point at the top left).
                workspace.current?.setAttribute('data-view', `${next.zoom} ${next.x} ${next.y}`)
              }}
            >
              {outline != null ? <BrushCursor pointer={canvasPointer} diameter={outline} hardness={toolFields(tool).includes('hardness') ? options.hardness : 100} /> : null}
              <SelectionMatte shown={selectionMatte} view={view} size={state} />
              {selects ? <SelectionBadge pointer={canvasPointer} mode={heldMode ?? pressMode(tool, options.selectionMode, keys, hasSelection)} centred={tool === 'QuickSelection'} /> : null}
              {host.init.capabilities.some(c => ['presence','lease','history-authors'].includes(c)) && <PhotoCollaboration info={state} views={view} editing={typeSession} />}
              <CommentPins views={view} start={commentStart} place={placeRequest} areas={commentAreas} onFieldClosed={focusImageAfterComment} />
              <TypeEditor session={typeSession} view={view} label={t('type.editing')} onAction={(kind) => void typeAction(kind)} />
              {textDraft ? <TextField key={textDraft.id} draft={textDraft} submitting={textPending} focusOnMount={focusText.current} size={(options.fontSize * (state?.resolution ?? 72)) / 72} font={options.font} fontStyle={options.fontStyle} view={view} color={fg} placeholder={t('typePlaceholder')} label={phrase(textDraft.orientation === 'vertical' ? 'Vertical Type Tool' : 'Horizontal Type Tool')} actions={textActions} onTextChange={(text) => setTextDirty(text.trim().length > 0)} onCommit={placeText} onCancel={cancelText} /> : null}
              {/* The scrollbars: there only while the picture and its margin are longer than the view. */}
              <CanvasScrollbars views={view} content={(shownView) => pictureArea(state?.width ?? 0, state?.height ?? 0, shownView.zoom)} canvas={canvas} picture={state ? { width: state.width, height: state.height } : null} />
            </PhotoCanvas>
            <BusyIndicator busy={busy} t={t} onCancel={() => {
              const job = busy.cancel()
              if (job) toast('info', t('busy.cancelled', { label: job.label }))
            }} />
            {floatingPanels.length ? <FloatingPanels kit="kit.photo" store="floating" panels={floatingPanels} onClose={closeFloating} focused={floatingFocus} onFocus={setFloatingFocus} defaultSize={{ width: 300, height: 420 }} minSize={{ width: 260, height: 220 }} testId="photo-floating" /> : null}
          </div>
          {rasterize ? (
            <RasterizePrompt
              message={rasterize.message}
              onCancel={() => {
                setRasterize(null)
                workspace.current?.focus()
              }}
              onConfirm={() => {
                setRasterize(null)
                workspace.current?.focus()
                const current = () => rasterize.generation === toolGenerationNow.current
                void rasterizeThenPaint(rasterize, (command, params) => runTool(command, params, null, current), current)
              }}
            />
          ) : null}
          <ErrorNotices t={t} />
          {about ? <AboutDialog version={manifest.version} onClose={() => setAbout(false)} /> : null}
          {brushPicker ? <BrushPickerPopover at={brushPicker} options={brushOptions} onClose={() => setBrushPicker(null)} /> : null}
          <CanvasMenu at={canvasMenu?.at ?? null} rows={canvasMenu?.rows ?? []} phrase={phrase} onChoose={(row) => chooseFromCanvasMenuNow.current(row, canvasMenu?.point ?? null)} onClose={() => setCanvasMenu(null)} />
        </PhotoFrame>
      </GradientEditorProvider>
      </PresetsProvider>
      </ColorPickerProvider>
      </DialogsProvider>
      </PhotoCommentsContext.Provider>
      </TypeEditingContext.Provider>
      </TileArrivals.Provider>
    </KitEditorProvider>
  )
}

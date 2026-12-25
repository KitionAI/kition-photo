import { useEffect, useMemo, useRef, useState } from 'react'
import { useKitEditor, type PreviewDialogPreview } from '@kition/sdk/editor'
import { editLeases, photoLeaseKit } from '../collaborationLeases'
import type { PhotoInfo } from '../photo'
import { pointerHeld, whenReleased } from '../hands'
import { createGlimpse, glimpses, inSlices, pixelBudget, type GlimpsePreview } from './glimpse'
import { createPreview, previewCanvas, previewSteps, PREVIEW_DEBOUNCE_MS } from './preview'

/** `value`, once it has stayed the same (as JSON) for `ms`, and `waits` (asked then) lets it: while it does, once the pointer is let go. */
export function useDebounced<T>(value: T, ms: number, waits: () => boolean = () => false): T {
  const [settled, setSettled] = useState(value)
  const key = JSON.stringify(value)
  const latest = useRef(value)
  latest.current = value
  const waitsNow = useRef(waits)
  waitsNow.current = waits
  useEffect(() => {
    const settle = () => setSettled(latest.current)
    let calledOff = () => {}
    const timer = window.setTimeout(() => {
      if (waitsNow.current()) calledOff = whenReleased(settle)
      else settle()
    }, ms)
    return () => {
      window.clearTimeout(timer)
      calledOff()
    }
  }, [key, ms])
  return settled
}

/**
 * A dialog's command, run through the editor's session (the mask target's, so a dialog edits what
 * the panels and tools edit): `preview` for `PreviewDialog` when the dialog previews (run, and on a
 * change take the preview's step away and run again, 150 ms after the last change), `ok` that
 * leaves one history step with `params`, and `cancel` that takes the preview's step away. A
 * refused or failed run throws, so the dialog shows why and stays open.
 *
 * A command the engine can show without running it (`glimpse.ts`) leaves no step until OK, and the
 * canvas follows its values while they move.
 */
export function useCommandPreview(command: string, params: Record<string, unknown>, previewing: boolean) {
  return useStepsPreview(command, (values) => [{ command, params: values }], params, previewing)
}

/** The Kit UI id of the dialogs' Preview check box (`photoUi.ts`). */
export const PREVIEW_SWITCH = 'control:dialog.preview'

/** One command of a preview's run, and its parameters. */
export type PreviewStep = { command: string; params: Record<string, unknown> }

/**
 * `useCommandPreview` for a dialog whose run is several commands (Layer Style: the effects, then
 * the blending options): `steps` turns the dialog's values into them, and they run one after
 * another with one `coalesce` key, so the preview and OK are each one history step.
 */
export function useStepsPreview(id: string, steps: (params: Record<string, unknown>) => readonly PreviewStep[], params: Record<string, unknown>, previewing: boolean) {
  const { session, host, t } = useKitEditor()
  const held = useRef<ReturnType<typeof editLeases> | null>(null)
  const release = () => {
    const edit = held.current
    held.current = null
    return edit?.close()
  }
  useEffect(() => () => { void release() }, [session.doc, id])
  const sessionNow = useRef(session)
  sessionNow.current = session
  const stepsNow = useRef(steps)
  stepsNow.current = steps
  const paramsNow = useRef(params)
  paramsNow.current = params
  const preview = useMemo(
    () => {
      let runs = 0
      const { quietly, undo, refresh, paint } = previewSteps((...args) => sessionNow.current.run(...args))
      /** Holds what `list` edits before it is shown or run, so nobody else changes it meanwhile. */
      const hold = async (list: readonly PreviewStep[]) => {
        const doc = sessionNow.current.doc
        if (!doc || !host.init.capabilities.includes('lease')) return
        held.current ??= editLeases(photoLeaseKit(t), host, doc, () => sessionNow.current.state as PhotoInfo | null)
        try {
          for (const step of list) await held.current.hold(step.command, step.params)
        } catch (error) {
          await release()
          throw error
        }
      }
      const run = async (values: Record<string, unknown>) => {
        const list = stepsNow.current(values)
        await hold(list)
        // Several commands are one step: the same key, new for each run (a run never merges with the one before).
        runs += 1
        const coalesce = list.length > 1 ? `photo-dialog-${id}-${Date.now()}-${runs}` : undefined
        for (const step of list) {
          const result = await quietly(step.command, coalesce ? { ...step.params, coalesce } : step.params)
          if (result === null) throw new Error(t('dialog.refused'))
        }
      }
      const canvas = previewCanvas.glimpse
      if (canvas && stepsNow.current(paramsNow.current).every((step) => glimpses(step.command))) {
        const budget = pixelBudget()
        // The values the canvas shows small, or whole; none once the copy is gone.
        let seen = ''
        return createGlimpse({
          show: async (values, moving, wanted) => {
            const list = stepsNow.current(values)
            if (!moving) await hold(list)
            const steps: PreviewStep[] = []
            for (const step of list) {
              const aimed = await canvas.aim(step.command, step.params)
              if (!aimed) throw new Error(t('dialog.refused'))
              steps.push({ command: step.command, params: aimed })
            }
            const key = JSON.stringify(steps)
            const small = async () => {
              const view = canvas.view()
              if (!view) throw new Error('no canvas')
              const started = performance.now()
              const pixels = Number.isFinite(budget.pixels) ? { pixels: budget.pixels } : {}
              const reduction = await canvas.show(JSON.stringify({ steps, view: view.area, reduction: view.reduction, ...pixels }), false)
              budget.took(performance.now() - started, view, reduction)
              seen = key
            }
            if (moving) return small()
            const done = await inSlices(async (pixels) => {
              if (await canvas.show(JSON.stringify({ steps, slice: pixels }), true)) return true
              // It takes a while, and nothing of it is on the canvas yet (the dialog just opened).
              if (seen !== key && wanted()) await small().then(() => (wanted() ? paint() : undefined), () => void (seen = key))
              return false
            }, wanted)
            if (done) seen = key
            return done
          },
          end: (kept) => {
            seen = ''
            return canvas.end(kept)
          },
          run,
          paint,
          refresh,
          frame: (callback) => void requestAnimationFrame(() => callback()),
        })
      }
      return createPreview({ run, undo, refresh, paint, revision: () => sessionNow.current.doc?.info.revision ?? 0 })
    },
    // One preview for the dialog's life; `t` only words an error.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [id],
  )
  const live = 'move' in preview ? (preview as GlimpsePreview) : null
  // While the canvas follows a value the pointer drags, the full size is worked out on release: it would hold up the next value.
  const settled = useDebounced(params, PREVIEW_DEBOUNCE_MS, () => previewing && !!live?.follows && pointerHeld())
  const settledNow = useRef(settled)
  // Values that moved away and came back are shown whole again: the dialog hears of each rest.
  const rests = useRef(0)
  if (settledNow.current !== settled) rests.current += 1
  settledNow.current = settled
  const moved = JSON.stringify(params)
  const opened = useRef(moved)
  useEffect(() => {
    if (!previewing || opened.current === moved) return
    opened.current = ''
    live?.move(paramsNow.current)
  }, [moved, live, previewing])
  // `PreviewDialog` ends a preview once the picture being worked out is whole and drawn, which may
  // take seconds: Preview turned off gives it up at once.
  useEffect(() => {
    if (!live) return
    const switched = (event: Event) => {
      const box = event.target
      if (box instanceof HTMLInputElement && box.dataset.kitUiId === PREVIEW_SWITCH && !box.checked) live.stop()
    }
    document.addEventListener('change', switched, true)
    return () => document.removeEventListener('change', switched, true)
  }, [live])
  const dialogPreview: PreviewDialogPreview | undefined = previewing
    ? {
        begin: () => preview.show(settledNow.current),
        update: () => preview.show(settledNow.current),
        end: () => preview.end(),
        draft: [settled, rests.current],
      }
    : undefined
  return {
    preview: dialogPreview,
    // Apply first confirms the previews' leases are still this session's (L2): when one was lost
    // (it expired while the connection was down and someone else took it), the preview is taken
    // away, nothing is written, and the dialog stays open with why.
    ok: async () => {
      if (held.current && !(await held.current.confirm())) {
        await preview.drop().finally(release)
        throw new Error(t('lease.dialogLost'))
      }
      return preview.commit(paramsNow.current).finally(release)
    },
    // Cancel answers once the preview's step has left the history (a run still going finishes
    // first), so the dialog closes on the history as it was.
    cancel: async () => {
      await preview.drop().catch(() => undefined)
      await release()
    },
  }
}

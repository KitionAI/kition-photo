/** What the person's hands do in the page, for work that waits until they rest. */

let held = false
let touched = -Infinity
const releases = new Set<() => void>()
if (typeof window !== 'undefined') {
  window.addEventListener('pointerdown', () => (held = true), true)
  for (const type of ['pointerup', 'pointercancel', 'blur'])
    window.addEventListener(type, (event) => {
      // A field losing the focus is heard here too; the page losing it ends the press.
      if (type === 'blur' && event.target !== window) return
      held = false
      for (const release of [...releases]) release()
    }, true)
  for (const type of ['pointerdown', 'pointermove', 'pointerup', 'wheel', 'keydown']) window.addEventListener(type, () => (touched = performance.now()), { capture: true, passive: true })
}

/** Whether a pointer is held down in the page. */
export const pointerHeld = () => held

/** Whether nothing is held, and nothing in the page has been touched for `ms`. */
export const resting = (ms: number) => !held && performance.now() - touched >= ms

/** Calls `then` once no pointer is held; answers how to call that off. */
export function whenReleased(then: () => void): () => void {
  const release = () => {
    releases.delete(release)
    then()
  }
  releases.add(release)
  return () => releases.delete(release)
}

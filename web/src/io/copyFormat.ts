/**
 * The image's other format (H6): an image opened from a PSD or PSB is saved as Kition's own
 * `.kphoto` (File › Save as Kition Image…), one opened from a `.kphoto` exports a PSD (File ›
 * Export as PSD…). Each writes beside the document, under its name with the other extension.
 */
export function copyFormat(path: string): 'kphoto' | 'psd' | null {
  const ext = path.slice(path.lastIndexOf('.') + 1).toLowerCase()
  if (ext === 'psd' || ext === 'psb') return 'kphoto'
  if (ext === 'kphoto') return 'psd'
  return null
}

/** `path` with `extension` for its own: `art/Poster.psd` → `art/Poster.kphoto`. */
export function copyPath(path: string, extension: string): string {
  const slash = path.lastIndexOf('/')
  const dot = path.lastIndexOf('.')
  const stem = dot > slash ? path.slice(0, dot) : path
  return `${stem}.${extension}`
}

/**
 * The copies File writes of the image: Save As, and its other format beside it (Save as Kition
 * Image, Export as PSD). What a copy leaves out, by the format that copy is written in, is told
 * before it is written, and a Kition Image is written once the host keeps the pixels it names. The
 * engine and the host come in as plain functions, so `node --test` checks it.
 */
import { saveAsFile } from './files.ts'
import type { Loss } from './lossNotice.ts'

/** The engine and the host, as a copy needs them. */
export type CopyDesk = {
  /** The image as the bytes of a file named `name`, in that name's format. */
  bytesAs(name: string): Promise<Uint8Array>
  /** What a file named `name` leaves out of the image. */
  lossesIn(name: string): Promise<Loss[]>
  /** Resolves once the host keeps the pixels a Kition Image names and does not hold. */
  keep(file: Uint8Array): Promise<void>
  /** Tells the person what the copy leaves out. */
  tell(losses: Loss[]): void
  /** The name of a copy of the file named `stem`, without its extension. */
  copyName(stem: string): string
  /** Writes beside the document, under another name when `path` is taken; answers where. */
  beside(path: string, bytes: Uint8Array): Promise<string>
  /** The host's Save As: it asks where and writes; `null` when the person chose no place. */
  saveAs(file: { name: string; format: string; bytes: Uint8Array }): Promise<string | null>
}

/** The image as a file named `name`, with what it leaves out told. */
async function written(desk: CopyDesk, name: string): Promise<Uint8Array> {
  const bytes = await desk.bytesAs(name)
  if (/\.kphoto$/i.test(name)) await desk.keep(bytes)
  const losses = await desk.lossesIn(name)
  if (losses.length) desk.tell(losses)
  return bytes
}

/** Writes the image beside its file as `path`, never over a file; answers where. */
export async function writeBeside(desk: CopyDesk, path: string): Promise<string> {
  return desk.beside(path, await written(desk, path.slice(path.lastIndexOf('/') + 1)))
}

/**
 * Save As for the image of the file at `path`; answers where it is written, and whether that is
 * beside the file and not a place the host asked for. The host asks only once it has the bytes, and
 * lets the person choose this very file: one that was not read whole (`unread`) must not be written
 * over under any spelling of its name, so its copy goes beside it, under a copy's name.
 */
export async function saveAs(desk: CopyDesk, path: string, unread: boolean): Promise<{ path: string; beside: boolean } | null> {
  const { name, format } = saveAsFile(path)
  if (unread) {
    const stem = name.slice(0, -(format.length + 1))
    return { path: await writeBeside(desk, `${path.slice(0, path.lastIndexOf('/') + 1)}${desk.copyName(stem)}.${format}`), beside: true }
  }
  const chosen = await desk.saveAs({ name, format, bytes: await written(desk, name) })
  return chosen ? { path: chosen, beside: false } : null
}

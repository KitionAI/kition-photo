/**
 * Commands that make a document of their own (`makesDocument`: Image › Duplicate…, Calculations into a new
 * document). Run in the editor's engine they would put that document in place of the one the host
 * opened, history and all, and the next save would write it over the person's file. So they run in
 * a second engine, over a copy of the document, and the host is given what comes out: in a new tab
 * where it opens documents, else as a file beside this one.
 */
import { KitEngine, type HostConnection } from '@kition/base/editor'
import { engineManifest } from '../engine'

/** `name` without characters a file system refuses, in the format of the document it comes from. */
export function madeFileName(name: string, from: string) {
  const extension = /\.(kphoto|psd|psb)$/i.exec(from)?.[1]?.toLowerCase() ?? 'psd'
  return `${name.replace(/[\\/:*?"<>|]+/g, ' ').trim().replace(/\.(kphoto|psd|psb)$/i, '')}.${extension}`
}

/** The document's bytes with every picture in them: a `.kphoto` file alone leaves those to its host's store. */
const wholeBytes = (doc: Pick<KitEngine, 'invoke'>, file: string) => (file.endsWith('.kphoto') ? doc.invoke<Uint8Array<ArrayBuffer>>('savePackage') : doc.invoke<Uint8Array<ArrayBuffer>>('bytesAs', file))

/**
 * Runs `command` on a copy of `doc` and hands the document it makes to the host as `name`. Answers
 * where it is: in a new tab, or the path of the file written.
 */
export async function makeDocument(doc: Pick<KitEngine, 'invoke'>, host: HostConnection, command: string, params: Record<string, unknown>, name: string): Promise<{ tab: true } | { path: string }> {
  const file = madeFileName(name, host.init.document.name)
  const copy = await wholeBytes(doc, 'copy.kphoto')
  const engine = await KitEngine.open(engineManifest(), 'copy.kphoto', copy.slice().buffer)
  try {
    await engine.execute(command, params)
    const bytes = await wholeBytes(engine, file)
    if (host.init.capabilities.includes('files-open') && (await host.kitFiles.openDocument({ bytes, name: file }, { placement: 'tab' }))) return { tab: true }
    return { path: await host.exportFile(file, bytes) }
  } finally {
    engine.dispose()
  }
}

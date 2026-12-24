/**
 * An upstream catalog (`context`, English, translation; tab-separated) with its lines for one
 * context first. The editor's phrases are looked up by the English alone and a later line replaces
 * an earlier one, so a word that also has a meaning of its own somewhere ("Black", the weight of a
 * typeface) would else stand for the word itself ("Black", the colour). The plain meaning wins;
 * a word that has only a context keeps that one.
 */
export function plainLast(catalog: string): string {
  const lines = catalog.split('\n')
  const inContext = (line: string) => !line.startsWith('#') && !line.startsWith('\t') && line.includes('\t')
  return [...lines.filter(inContext), ...lines.filter((line) => !inContext(line))].join('\n')
}

/** The catalogs as `loadPhrases` takes them, each read through `plainLast`. */
export function plainCatalogs(catalogs: Readonly<Record<string, () => Promise<unknown>>>): Record<string, () => Promise<unknown>> {
  return Object.fromEntries(Object.entries(catalogs).map(([path, load]) => [path, async () => plainLast(String(await load()))]))
}

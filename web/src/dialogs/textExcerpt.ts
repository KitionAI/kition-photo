/**
 * A place found in a type layer's text, as the Find and Spelling dialogs show it: the words around
 * it on one line, and the found part apart. Pure, so it is tested without a browser.
 */
export type Excerpt = { before: string; hit: string; after: string }

const AROUND = 24
const oneLine = (text: string) => text.replace(/\s+/g, ' ')

/** The characters `start` to `end` of `text` (counted as people count them, an emoji being one) with a little of the line around them. */
export function excerpt(text: string, start: number, end: number): Excerpt {
  const chars = Array.from(text)
  const before = chars.slice(Math.max(0, start - AROUND), start).join('')
  const after = chars.slice(end, end + AROUND).join('')
  return {
    before: (start > AROUND ? '…' : '') + oneLine(before),
    hit: oneLine(chars.slice(start, end).join('')),
    after: oneLine(after) + (end + AROUND < chars.length ? '…' : ''),
  }
}

/** A place `edit.findAndReplaceText` answers, which counts the text's UTF-8 bytes, in characters. */
export function inCharacters(text: string, start: number, end: number): [number, number] {
  const bytes = new TextEncoder().encode(text)
  const count = (to: number) => Array.from(new TextDecoder().decode(bytes.subarray(0, to))).length
  return [count(start), count(end)]
}

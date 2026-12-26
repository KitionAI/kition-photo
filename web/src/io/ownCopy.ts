import { samePicture, type Picture } from './files.ts'

/** An image file's pixels: `raw` as they are in it, `converted` from the colour profile it names. */
export type Decode = (png: Uint8Array, colors: 'raw' | 'converted') => Promise<Picture | null>

/**
 * The PNG this editor put on the system clipboard last, to know it again when it is pasted: then the
 * engine's own copy is pasted, in its place and with what a PNG does not hold. Any other image on the
 * clipboard, of whatever size, is someone else's. `decode` answers an image's pixels, so this module
 * runs without a browser.
 */
export class OwnCopy {
  private png: Uint8Array | null = null
  private turn = 0
  private readonly decode: Decode

  constructor(decode: Decode) {
    this.decode = decode
  }

  /** A copy begins: until it is on the clipboard, nothing there is the editor's. Answers the call to make when it is. */
  begin(): (png: Uint8Array) => void {
    this.png = null
    this.turn += 1
    const turn = this.turn
    return (png) => {
      if (turn === this.turn) this.png = png
    }
  }

  /**
   * Whether `image`, from the clipboard, is that copy. A browser may write the PNG anew on the way,
   * with its colour profile or converted from it, so where its bytes differ its pixels tell.
   */
  async is(image: Uint8Array): Promise<boolean> {
    const own = this.png
    if (!own) return false
    if (own.length === image.length && own.every((byte, at) => byte === image[at])) return true
    for (const colors of ['raw', 'converted'] as const) {
      const [mine, theirs] = await Promise.all([this.decode(own, colors), this.decode(image, colors)])
      if (mine && theirs && samePicture(mine, theirs)) return true
    }
    return false
  }
}

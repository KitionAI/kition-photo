import type { KitModuleManifest } from '@kition/sdk/editor'

/** The commands that write only comment threads (kit.json `collaboration.comments.commands`): a commenter runs them. */
export const COMMENT_COMMANDS = ['comment.add', 'comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'] as const

/** The engine, from this package's own folder. */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: 'kit.photo',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_photo_kit',
    documentClass: 'PhotoDocument',
    // Layout measures poster type during the agent command, before a type layer
    // exists that could trigger the document's on-demand font loader. NanumGothic is last: it
    // draws Korean, which none of the others has, and nothing they draw changes.
    fonts: [
      './fonts/DroidSansFallbackFull.ttf',
      './fonts/smiley-sans/SmileySans-Oblique.otf',
      './fonts/noto-sans-sc/NotoSansSC-Regular.otf',
      './fonts/nanum-gothic/NanumGothic-Regular.ttf',
    ].map((file) => new URL(file, document.baseURI).href),
    commentCommands: COMMENT_COMMANDS,
  }
}

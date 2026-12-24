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
    // Where the engine's own fonts are that the web build does not embed (build-engine.sh copies them
    // from kition-fonts): Droid Sans Fallback, Smiley Sans, Noto Sans SC and, for Korean, NanumGothic.
    // It asks for one once type needs it, before it measures that type.
    packageFonts: new URL('./fonts/', document.baseURI).href,
    commentCommands: COMMENT_COMMANDS,
  }
}

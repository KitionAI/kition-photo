import type { KitModuleManifest } from '@kition/base/editor'

/** The commands that write only comment threads (kit.json `collaboration.comments.commands`): a commenter runs them. */
export const COMMENT_COMMANDS = ['comment.add', 'comment.reply', 'comment.edit', 'comment.resolve', 'comment.move', 'comment.delete'] as const

/** The engine, from this package's own folder. Its fonts are files the kit brings (`resources.lock.json`), each read once an image's type needs it. */
export function engineManifest(): KitModuleManifest {
  return {
    kitId: 'kit.photo',
    base: new URL('./engine/', document.baseURI).href,
    module: 'kition_photo_kit',
    documentClass: 'PhotoDocument',
    commentCommands: COMMENT_COMMANDS,
    // They are kition-sdk's shared ones: the editor names a comment by its own `comment:…` id.
    sharedComments: true,
  }
}

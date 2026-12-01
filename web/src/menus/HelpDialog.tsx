import { Button, Dialog, ShortcutsDialog, useKitEditor, type KitShortcutRow } from '@kition/sdk/editor'

export type HelpTopic = 'about' | 'shortcuts'

/**
 * Help's dialogs: About (name and version), and Keyboard Shortcuts, the SDK's list (KitCommon
 * CM-S8; the frame's More menu opens it too): the engine's commands with keys, and Photo's own rows
 * (`shortcuts`: its tool letters and the rows the editor answers).
 */
export function HelpDialog({ topic, version, shortcuts, onClose }: { topic: HelpTopic; version: string; shortcuts: readonly KitShortcutRow[]; onClose: () => void }) {
  const { t, phrase, testId } = useKitEditor()
  if (topic === 'shortcuts') return <ShortcutsDialog frame={[]} kit={shortcuts} onClose={onClose} />
  const close = (
    <Button variant="primary" onClick={onClose} data-testid={`${testId}-help-close`}>
      {t('close')}
    </Button>
  )
  return (
    <Dialog title={phrase('About Kition Photo')} actions={close} onClose={onClose}>
      <div data-testid={`${testId}-about`}>
        <p>
          <strong>Kition Photo</strong>
        </p>
        <p>{t('help.version', { version })}</p>
      </div>
    </Dialog>
  )
}

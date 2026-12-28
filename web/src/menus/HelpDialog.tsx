import { Button, Dialog, useKitEditor } from '@kition/base/editor'

export function AboutDialog({ version, onClose }: { version: string; onClose: () => void }) {
  const { t, phrase, testId } = useKitEditor()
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

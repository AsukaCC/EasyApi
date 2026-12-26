import Icon from '@/components/icons/Icon'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import * as ui from '@/ui/view'

export default ui.view(
  'AccountBulkActionsBar',
  ['hasSelection', 'busy'],
  ['onArchive', 'onEditSelected', 'onExportOriginal', 'onExportConfig', 'onImport'],
  ['hasSelection', 'busy'],
  (ctx) => {
    const { t } = useI18n()
    const props = ctx.inputs<{ hasSelection: boolean; busy: boolean }>()
    const actions = [
      ['archive', 'inbox', 'archive'],
      ['edit', 'edit', 'edit-selected'],
      ['exportOriginal', 'key', 'export-original'],
      ['exportConfig', 'download', 'export-config'],
      ['import', 'upload', 'import'],
    ] as const

    return () => (
      <div role="group" aria-label={t('admin.accounts.bulkActions.toggle')}
        className="account-batch grid w-full min-w-0 grid-cols-2 gap-2 bg-card sm:flex sm:flex-wrap sm:justify-end">
        {actions.map(([name, icon, event]) => (
          <LiquidButton key={name} type="button" size="sm"
            className={'max-sm:gap-1 max-sm:px-1.5 ' +
              (name === 'import' ? 'col-span-2' : name === 'archive' ? 'text-destructive' : '')}
            variant={name === 'import' ? 'default' : 'outline'}
            disabled={props.busy || (!props.hasSelection && name !== 'import')}
            onClick={() => ctx.emit(event)}>
            <Icon name={icon} size="sm" />
            {t(`admin.accounts.bulkActions.${name}`)}
          </LiquidButton>
        ))}
      </div>
    )
  },
)

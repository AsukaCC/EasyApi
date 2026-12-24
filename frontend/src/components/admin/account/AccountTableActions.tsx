import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import './AccountTableActions.css'

import * as ui from '@/ui/view'

export default ui.view('AccountTableActions', ['loading'], ['onRefresh', 'onCreate'], [], (ctx) => {
  const { t } = useI18n()
  return () => (
    <div className="account-table-actions">
      {ctx.slot('before', {})}
      <LiquidButton type="button" variant="outline" size="icon-sm" disabled={ctx.props.loading}
        aria-label={t('common.refresh')} title={t('common.refresh')} onClick={() => ctx.emit('refresh')}>
        <Icon name="refresh" size="sm" />
      </LiquidButton>
      {ctx.slot('after', {})}
      {ctx.slot('beforeCreate', {})}
      <LiquidButton type="button" onClick={() => ctx.emit('create')}>
        {t('admin.accounts.createAccount')}
      </LiquidButton>
      {ctx.slot('afterCreate', {})}
    </div>
  )
})

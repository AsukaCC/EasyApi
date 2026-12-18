import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import './AccountTableActions.css'

import * as ui from '@/ui/view'

export default ui.view('AccountTableActions', ['loading'], ['onRefresh', 'onCreate'], [], (ctx) => {
  ctx.inputs()
  ctx.emit

  const { t } = useI18n()

  const $ = ui.bindings({ t })
  return () => (
    <div data-s-83e9cb8d5="" className="account-table-actions">
      {ctx.slot('before', { 'data-s-83e9cb8d5': '' })}
      {
        <LiquidButton
          {...ui.props({
            'data-s-83e9cb8d5': '',
            variant: 'outline',
            onClick: () => {
              ctx.emit('refresh')
            },
            disabled: ctx.props.loading,
            'aria-label': $.t('common.refresh'),
            title: $.t('common.refresh'),
            className: 'btn btn-secondary',
          })}
        >
          {<Icon {...ui.props({ 'data-s-83e9cb8d5': '', name: 'refresh', size: 'md' })} />}
        </LiquidButton>
      }
      {ctx.slot('after', { 'data-s-83e9cb8d5': '' })}
      {ctx.slot('beforeCreate', { 'data-s-83e9cb8d5': '' })}
      {
        <LiquidButton
          {...ui.props({
            'data-s-83e9cb8d5': '',
            onClick: () => {
              ctx.emit('create')
            },
            className: 'btn btn-primary',
          })}
        >
          {ui.text($.t('admin.accounts.createAccount'))}
        </LiquidButton>
      }
      {ctx.slot('afterCreate', { 'data-s-83e9cb8d5': '' })}
    </div>
  )
})

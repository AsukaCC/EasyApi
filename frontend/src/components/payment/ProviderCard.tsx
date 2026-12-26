import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import ToggleSwitch from './ToggleSwitch'
import type { ProviderInstance } from '@/types/payment'
import type { TypeOption } from './providerConfig'
import { PAYMENT_MODE_QRCODE, PAYMENT_MODE_POPUP, PAYMENT_MODE_REDIRECT } from './providerConfig'

import * as ui from '@/ui/view'

export default ui.view(
  'ProviderCard',
  ['provider', 'enabled', 'availableTypes'],
  ['onToggleField', 'onToggleType', 'onEdit', 'onDelete'],
  ['enabled'],
  (ctx) => {
    const PROVIDER_KEY_LABELS: Record<string, string> = {
      easypay: 'admin.settings.payment.providerEasypay',
      alipay: 'admin.settings.payment.providerAlipay',
      wxpay: 'admin.settings.payment.providerWxpay',
      stripe: 'admin.settings.payment.providerStripe',
      airwallex: 'admin.settings.payment.providerAirwallex',
    }

    const props = ctx.inputs<{
      provider: ProviderInstance
      enabled: boolean
      availableTypes: TypeOption[]
    }>()

    const emit = ctx.events<{
      toggleField: [field: 'enabled' | 'refund_enabled' | 'allow_user_refund']
      toggleType: [type: string]
      edit: []
      delete: []
    }>()

    const { t } = useI18n()

    const keyLabel = computed(() =>
      t(PROVIDER_KEY_LABELS[props.provider.provider_key] || props.provider.provider_key),
    )

    const modeLabel = computed(() => {
      if (props.provider.payment_mode === PAYMENT_MODE_QRCODE) return t('admin.settings.payment.modeQRCode')
      if (props.provider.payment_mode === PAYMENT_MODE_POPUP) return t('admin.settings.payment.modePopup')
      if (props.provider.payment_mode === PAYMENT_MODE_REDIRECT)
        return t('admin.settings.payment.modeRedirect')
      return ''
    })

    function isSelected(type: string): boolean {
      return Array.isArray(props.provider.supported_types) && props.provider.supported_types.includes(type)
    }

    const $ = ui.bindings({ t, keyLabel, modeLabel, emit, isSelected })
    return () => (
      <div
        className={'flex min-w-0 flex-wrap items-center justify-between gap-3 rounded-lg border border-border p-3 ' +
          (props.enabled ? 'bg-card' : 'bg-muted/40')}
        title={props.enabled ? undefined : $.t('admin.settings.payment.typeDisabled') + ' — ' +
          $.t('admin.settings.payment.enableTypesFirst')}
      >
        <div className="flex min-w-0 flex-1 basis-48 flex-wrap items-center gap-2">
          <Icon name="server" size="sm" className={props.provider.enabled && props.enabled ? 'text-primary' : 'text-muted-foreground'} />
          <span className="min-w-0 truncate text-sm font-medium" title={props.provider.name}>{props.provider.name}</span>
          <span className="text-xs text-muted-foreground">
            {$.keyLabel}{$.modeLabel ? ' · ' + $.modeLabel : ''}
          </span>
          {props.enabled && props.availableTypes.length > 0 && (
            <div className="flex min-w-0 flex-wrap gap-1">
              {ui.list(props.availableTypes, (pt) => (
                <LiquidButton key={pt.value} type="button" size="sm"
                  variant={$.isSelected(pt.value) ? 'default' : 'outline'}
                  aria-pressed={$.isSelected(pt.value)} onClick={() => $.emit('toggleType', pt.value)}>
                  {pt.label}
                </LiquidButton>
              ))}
            </div>
          )}
        </div>
        <div inert={!props.enabled} className={'flex min-w-0 flex-wrap items-center gap-3' +
          (props.enabled ? '' : ' opacity-50')}>
          <ToggleSwitch label={$.t('common.enabled')} checked={props.provider.enabled}
            onToggle={() => $.emit('toggleField', 'enabled')} />
          <ToggleSwitch label={$.t('admin.settings.payment.refundEnabled')} checked={props.provider.refund_enabled}
            onToggle={() => $.emit('toggleField', 'refund_enabled')} />
          {props.provider.refund_enabled && (
            <ToggleSwitch label={$.t('admin.settings.payment.allowUserRefund')} checked={props.provider.allow_user_refund}
              onToggle={() => $.emit('toggleField', 'allow_user_refund')} />
          )}
          <div className="flex shrink-0 items-center gap-1">
            <LiquidButton type="button" variant="ghost" size="icon-sm" disabled={!props.enabled}
              aria-label={$.t('common.edit')} title={$.t('common.edit')} onClick={() => $.emit('edit')}>
              <Icon name="edit" size="sm" />
            </LiquidButton>
            <LiquidButton type="button" variant="ghost" size="icon-sm" disabled={!props.enabled}
              aria-label={$.t('common.delete')} title={$.t('common.delete')} onClick={() => $.emit('delete')}>
              <Icon name="trash" size="sm" className="text-destructive" />
            </LiquidButton>
          </div>
        </div>
      </div>
    )
  },
)

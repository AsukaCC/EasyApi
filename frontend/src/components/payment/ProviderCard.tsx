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
        {...ui.dom({
          className: [
            'components-payment-provider-card__panel-5',
            ctx.props.enabled
              ? 'components-payment-provider-card__panel-6'
              : 'components-payment-provider-card__panel-7',
          ],
          title: !ctx.props.enabled
            ? $.t('admin.settings.payment.typeDisabled') +
              ' — ' +
              $.t('admin.settings.payment.enableTypesFirst')
            : undefined,
        })}
      >
        {
          <div
            {...ui.dom({
              className: [
                'components-payment-provider-card__panel-8',
                !ctx.props.enabled && 'components-payment-provider-card__panel-9',
              ],
            })}
          >
            {
              <div className="components-payment-provider-card__panel">
                {
                  <div
                    {...ui.dom({
                      className: [
                        'components-payment-provider-card__panel-10',
                        ctx.props.provider.enabled && ctx.props.enabled
                          ? 'components-payment-provider-card__panel-11'
                          : 'components-payment-provider-card__panel-12',
                      ],
                    })}
                  >
                    {
                      <Icon
                        {...ui.props({
                          name: 'server',
                          size: 'sm',
                          className:
                            ctx.props.provider.enabled && ctx.props.enabled
                              ? 'components-payment-provider-card__icon'
                              : 'components-payment-provider-card__icon-2',
                        })}
                      />
                    }
                  </div>
                }
                {
                  <span className="components-payment-provider-card__text">
                    {ui.text(ctx.props.provider.name)}
                  </span>
                }
                {<span className="components-payment-provider-card__text-2">{ui.text($.keyLabel)}</span>}
                {ctx.props.provider.payment_mode ? (
                  <span className="components-payment-provider-card__text-2">
                    {'· '}
                    {ui.text($.modeLabel)}
                  </span>
                ) : null}
                {ctx.props.enabled && ctx.props.availableTypes.length ? (
                  <span className="components-payment-provider-card__text-3">{'|'}</span>
                ) : null}
                {ctx.props.enabled ? (
                  <div className="components-payment-provider-card__panel-2">
                    {ui.list(ctx.props.availableTypes, (pt) => (
                      <LiquidButton
                        key={pt.value}
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.emit('toggleType', pt.value)
                          },
                          className: [
                            'components-payment-provider-card__action-3',
                            $.isSelected(pt.value)
                              ? 'components-payment-provider-card__action-4'
                              : 'components-payment-provider-card__action-5',
                          ],
                        })}
                      >
                        {ui.text(pt.label)}
                      </LiquidButton>
                    ))}
                  </div>
                ) : null}
              </div>
            }
            {
              <div className="components-payment-provider-card__panel-3">
                {
                  <ToggleSwitch
                    {...ui.props({
                      label: $.t('common.enabled'),
                      checked: ctx.props.provider.enabled,
                      onToggle: () => {
                        $.emit('toggleField', 'enabled')
                      },
                    })}
                  />
                }
                {
                  <ToggleSwitch
                    {...ui.props({
                      label: $.t('admin.settings.payment.refundEnabled'),
                      checked: ctx.props.provider.refund_enabled,
                      onToggle: () => {
                        $.emit('toggleField', 'refund_enabled')
                      },
                    })}
                  />
                }
                {ctx.props.provider.refund_enabled ? (
                  <ToggleSwitch
                    {...ui.props({
                      label: $.t('admin.settings.payment.allowUserRefund'),
                      checked: ctx.props.provider.allow_user_refund,
                      onToggle: () => {
                        $.emit('toggleField', 'allow_user_refund')
                      },
                    })}
                  />
                ) : null}
                {
                  <div className="components-payment-provider-card__panel-4">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.emit('edit')
                          },
                          className: 'components-payment-provider-card__action',
                        })}
                      >
                        {<Icon {...ui.props({ name: 'edit', size: 'sm' })} />}
                        {
                          <span className="components-payment-provider-card__text-4">
                            {ui.text($.t('common.edit'))}
                          </span>
                        }
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'ghost',
                          type: 'button',
                          onClick: () => {
                            $.emit('delete')
                          },
                          className: 'components-payment-provider-card__action-2',
                        })}
                      >
                        {<Icon {...ui.props({ name: 'trash', size: 'sm' })} />}
                        {
                          <span className="components-payment-provider-card__text-4">
                            {ui.text($.t('common.delete'))}
                          </span>
                        }
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            }
          </div>
        }
      </div>
    )
  },
)

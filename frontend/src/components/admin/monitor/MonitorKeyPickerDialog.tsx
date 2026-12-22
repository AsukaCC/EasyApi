import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { ApiKey } from '@/types'
import type { Provider } from '@/api/admin/channelMonitor'
import BaseDialog from '@/components/common/BaseDialog'
import GroupBadge from '@/components/common/GroupBadge'
import { maskApiKey } from '@/utils/maskApiKey'

import * as ui from '@/ui/view'

export default ui.view(
  'MonitorKeyPickerDialog',
  ['show', 'loading', 'keys', 'provider', 'userGroupRates'],
  ['onClose', 'onPick'],
  ['show', 'loading'],
  (ctx) => {
    const props = ctx.defaults<{
      show: boolean
      loading: boolean
      keys: ApiKey[]
      provider: Provider
      userGroupRates?: Record<string, number>
    }>({
      userGroupRates: () => ({}),
    })

    ctx.events<{
      (e: 'close'): void
      (e: 'pick', key: ApiKey): void
    }>()

    const { t } = useI18n()

    const search = ref('')

    watch(
      () => props.show,
      (shown) => {
        if (!shown) search.value = ''
      },
    )

    const filteredKeys = computed<ApiKey[]>(() => {
      const q = search.value.trim().toLowerCase()
      return props.keys.filter((k) => {
        if (k.group?.platform !== props.provider) return false
        if (!q) return true
        return (
          k.name.toLowerCase().includes(q) ||
          k.key.toLowerCase().includes(q) ||
          (k.group?.name || '').toLowerCase().includes(q)
        )
      })
    })

    const $ = ui.bindings({ t, search, filteredKeys, maskApiKey })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.channelMonitor.form.selectKeyTitle'),
          width: 'wide',
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div className="components-admin-monitor-monitor-key-picker-dialog__panel-5">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      onClick: () => {
                        ctx.emit('close')
                      },
                      className: '',
                    })}
                  >
                    {ui.text($.t('common.cancel'))}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {
          <div className="components-admin-monitor-monitor-key-picker-dialog__panel">
            {
              <p className="components-admin-monitor-monitor-key-picker-dialog__description">
                {ui.text($.t('admin.channelMonitor.form.selectKeyHint'))}
              </p>
            }
            {
              <div className="components-admin-monitor-monitor-key-picker-dialog__panel-2">
                {
                  <LiquidInput
                    {...ui.dom(
                      {
                        type: 'text',
                        className: 'components-admin-monitor-monitor-key-picker-dialog__field input',
                        placeholder: $.t('keys.searchPlaceholder'),
                      },
                      ui.control(
                        'input',
                        'text',
                        $.search,
                        ($next: any) => {
                          $.search = $next
                        },
                        [],
                        undefined,
                      ),
                    )}
                  />
                }
                {
                  <svg
                    {...ui.dom({
                      className: 'components-admin-monitor-monitor-key-picker-dialog__icon',
                      viewBox: '0 0 24 24',
                      fill: 'none',
                      stroke: 'currentColor',
                      strokeWidth: '2',
                    })}
                  >
                    {<circle {...ui.dom({ cx: '11', cy: '11', r: '8' })} />}
                    {<path d="m21 21-4.35-4.35" />}
                  </svg>
                }
              </div>
            }
            {ctx.props.loading ? (
              <div className="components-admin-monitor-monitor-key-picker-dialog__panel-3">
                {ui.text($.t('common.loading'))}
              </div>
            ) : $.filteredKeys.length === 0 ? (
              <div className="components-admin-monitor-monitor-key-picker-dialog__panel-3">
                {ui.text($.t('admin.channelMonitor.form.noActiveKey'))}
              </div>
            ) : (
              <div className="components-admin-monitor-monitor-key-picker-dialog__panel-4">
                {
                  <table className="components-admin-monitor-monitor-key-picker-dialog__table">
                    {
                      <thead className="components-admin-monitor-monitor-key-picker-dialog__header">
                        {
                          <tr className="components-admin-monitor-monitor-key-picker-dialog__row">
                            {
                              <th className="components-admin-monitor-monitor-key-picker-dialog__heading">
                                {ui.text($.t('common.name'))}
                              </th>
                            }
                            {
                              <th className="components-admin-monitor-monitor-key-picker-dialog__heading">
                                {ui.text($.t('keys.apiKey'))}
                              </th>
                            }
                            {
                              <th className="components-admin-monitor-monitor-key-picker-dialog__heading">
                                {ui.text($.t('keys.group'))}
                              </th>
                            }
                          </tr>
                        }
                      </thead>
                    }
                    {
                      <tbody className="components-admin-monitor-monitor-key-picker-dialog__body">
                        {ui.list($.filteredKeys, (k) => (
                          <tr
                            key={k.id}
                            {...ui.dom({
                              className: 'components-admin-monitor-monitor-key-picker-dialog__row-2',
                              onClick: () => {
                                ctx.emit('pick', k)
                              },
                            })}
                          >
                            {
                              <td className="components-admin-monitor-monitor-key-picker-dialog__cell">
                                {ui.text(k.name)}
                              </td>
                            }
                            {
                              <td className="components-admin-monitor-monitor-key-picker-dialog__cell-2">
                                {ui.text($.maskApiKey(k.key))}
                              </td>
                            }
                            {
                              <td className="components-admin-monitor-monitor-key-picker-dialog__heading">
                                {k.group ? (
                                  <GroupBadge
                                    {...ui.props({
                                      name: k.group.name,
                                      platform: k.group.platform,
                                      subscriptionType: k.group.subscription_type,
                                      rateMultiplier: k.group.rate_multiplier,
                                      userRateMultiplier: ctx.props.userGroupRates[k.group.id],
                                    })}
                                  />
                                ) : (
                                  <span className="components-admin-monitor-monitor-key-picker-dialog__text">
                                    {'—'}
                                  </span>
                                )}
                              </td>
                            }
                          </tr>
                        ))}
                      </tbody>
                    }
                  </table>
                }
              </div>
            )}
          </div>
        }
      </BaseDialog>
    )
  },
)

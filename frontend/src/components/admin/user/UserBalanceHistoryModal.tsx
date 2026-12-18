import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { ref, computed, watch, onBeforeUnmount } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI, type BalanceHistoryItem } from '@/api/admin'
import { formatDateTime, formatPoints } from '@/utils/format'
import type { AdminUser } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view(
  'UserBalanceHistoryModal',
  ['show', 'user', 'hideActions'],
  ['onClose', 'onDeposit', 'onWithdraw'],
  ['show', 'hideActions'],
  (ctx) => {
    let requestVersion = 0

    const props = ctx.inputs<{ show: boolean; user: AdminUser | null; hideActions?: boolean }>()
    const emit = ctx.emit
    const { t } = useI18n()

    const history = ref<BalanceHistoryItem[]>([])
    const loading = ref(false)
    const currentPage = ref(1)
    const total = ref(0)
    const totalRecharged = ref<number | null>(null)
    const loadFailed = ref(false)
    const pageSize = 15

    const totalPages = computed(() => Math.ceil(total.value / pageSize) || 1)

    // Watch modal open
    watch(
      () => [props.show, props.user?.id] as const,
      ([v]) => {
        requestVersion++
        totalRecharged.value = null
        history.value = []
        total.value = 0
        if (v && props.user) {
          loadHistory(1)
        }
      },
    )
    onBeforeUnmount(() => {
      requestVersion++
    })

    const loadHistory = async (page: number) => {
      if (!props.user) return
      const version = ++requestVersion
      loading.value = true
      loadFailed.value = false
      currentPage.value = page
      try {
        const res = await adminAPI.users.getUserBalanceHistory(props.user.id, page, pageSize)
        if (version !== requestVersion) return
        history.value = res.items || []
        total.value = res.total || 0
        totalRecharged.value = res.total_recharged || 0
      } catch {
        if (version !== requestVersion) return
        loadFailed.value = true
        history.value = []
        total.value = 0
        totalRecharged.value = null
      } finally {
        if (version === requestVersion) loading.value = false
      }
    }

    // Helper: check if admin type
    const isAdminType = (type: string) => type === 'admin_balance' || type === 'admin_concurrency'

    // Helper: check if balance type (includes admin_balance)
    const isBalanceType = (type: string) =>
      !isSubscriptionType(type) && type !== 'concurrency' && type !== 'admin_concurrency'

    // Helper: check if subscription type
    const isSubscriptionType = (type: string) => type === 'subscription'

    // Icon name based on type
    const getIconName = (item: BalanceHistoryItem) => {
      if (isBalanceType(item.type)) return 'sparkles'
      if (isSubscriptionType(item.type)) return 'badge'
      return 'bolt' // concurrency
    }

    // Icon background color
    const getIconBg = (item: BalanceHistoryItem) => {
      if (isBalanceType(item.type)) {
        return item.value >= 0
          ? 'components-admin-user-user-balance-history-modal__state'
          : 'components-admin-user-user-balance-history-modal__state-2'
      }
      if (isSubscriptionType(item.type)) return 'components-admin-user-user-balance-history-modal__state-3'
      return item.value >= 0
        ? 'components-admin-user-user-balance-history-modal__state-4'
        : 'components-admin-user-user-balance-history-modal__state-5'
    }

    // Icon text color
    const getIconColor = (item: BalanceHistoryItem) => {
      if (isBalanceType(item.type)) {
        return item.value >= 0
          ? 'components-admin-user-user-balance-history-modal__state-6'
          : 'components-admin-user-user-balance-history-modal__state-7'
      }
      if (isSubscriptionType(item.type)) return 'components-admin-user-user-balance-history-modal__state-8'
      return item.value >= 0
        ? 'components-admin-user-user-balance-history-modal__state-9'
        : 'components-admin-user-user-balance-history-modal__state-10'
    }

    // Value text color
    const getValueColor = (item: BalanceHistoryItem) => {
      if (isBalanceType(item.type)) {
        return item.value >= 0
          ? 'components-admin-user-user-balance-history-modal__state-6'
          : 'components-admin-user-user-balance-history-modal__state-7'
      }
      if (isSubscriptionType(item.type)) return 'components-admin-user-user-balance-history-modal__state-8'
      return item.value >= 0
        ? 'components-admin-user-user-balance-history-modal__state-9'
        : 'components-admin-user-user-balance-history-modal__state-10'
    }

    // Item title
    const getItemTitle = (item: BalanceHistoryItem) => {
      switch (item.type) {
        case 'balance':
          return t('redeem.balanceAddedRedeem')
        case 'affiliate_balance':
          return t('redeem.balanceAddedAffiliate')
        case 'admin_balance':
          return item.value >= 0 ? t('redeem.balanceAddedAdmin') : t('redeem.balanceDeductedAdmin')
        case 'concurrency':
          return t('redeem.concurrencyAddedRedeem')
        case 'admin_concurrency':
          return item.value >= 0 ? t('redeem.concurrencyAddedAdmin') : t('redeem.concurrencyReducedAdmin')
        case 'subscription':
          return t('redeem.subscriptionAssigned')
        default:
          return t(`admin.users.walletActions.${item.type}`)
      }
    }

    // Format display value
    const formatValue = (item: BalanceHistoryItem) => {
      if (isBalanceType(item.type)) {
        const sign = item.value >= 0 ? '+' : ''
        return `${sign}${formatPoints(item.value)}`
      }
      if (isSubscriptionType(item.type)) {
        const days = item.validity_days || Math.round(item.value)
        const groupName = item.group?.name || ''
        return groupName ? `${days}d - ${groupName}` : `${days}d`
      }
      // concurrency types
      const sign = item.value >= 0 ? '+' : ''
      return `${sign}${item.value}`
    }

    const $ = ui.bindings({
      t,
      formatDateTime,
      formatPoints,
      totalRecharged,
      emit,
      loading,
      loadFailed,
      history,
      getIconBg,
      getIconName,
      getIconColor,
      getItemTitle,
      getValueColor,
      formatValue,
      isAdminType,
      currentPage,
      loadHistory,
      totalPages,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.users.balanceHistoryTitle'),
          width: 'wide',
          closeOnClickOutside: true,
          zIndex: 40,
          onClose: () => {
            ctx.emit('close')
          },
        })}
      >
        {ctx.props.user ? (
          <div className="components-admin-user-user-balance-history-modal__panel">
            {
              <div className="components-admin-user-user-balance-history-modal__panel-2">
                {
                  <div className="components-admin-user-user-balance-history-modal__panel-3">
                    {
                      <div className="components-admin-user-user-balance-history-modal__panel-4">
                        {
                          <span className="components-admin-user-user-balance-history-modal__text">
                            {ui.text(ctx.props.user.email.charAt(0).toUpperCase())}
                          </span>
                        }
                      </div>
                    }
                    {
                      <div className="components-admin-user-user-balance-history-modal__panel-5">
                        {
                          <div className="components-admin-user-user-balance-history-modal__panel-6">
                            {
                              <p className="components-admin-user-user-balance-history-modal__description">
                                {ui.text(ctx.props.user.email)}
                              </p>
                            }
                            {ctx.props.user.deleted_at ? (
                              <span className="components-admin-user-user-balance-history-modal__text-2">
                                {ui.text($.t('admin.usage.userDeletedBadge'))}
                              </span>
                            ) : null}
                            {ctx.props.user.username ? (
                              <span className="components-admin-user-user-balance-history-modal__text-3">
                                {ui.text(ctx.props.user.username)}
                              </span>
                            ) : null}
                          </div>
                        }
                        {
                          <p className="components-admin-user-user-balance-history-modal__description-2">
                            {ui.text($.t('admin.users.createdAt'))}
                            {': '}
                            {ui.text($.formatDateTime(ctx.props.user.created_at))}
                          </p>
                        }
                      </div>
                    }
                    {
                      <div className="components-admin-user-user-balance-history-modal__panel-7">
                        {
                          <p className="components-admin-user-user-balance-history-modal__description-3">
                            {ui.text($.t('admin.users.currentBalance'))}
                          </p>
                        }
                        {
                          <p className="components-admin-user-user-balance-history-modal__description-4">
                            {ui.text($.formatPoints(ctx.props.user.available_balance ?? 0))}
                          </p>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div className="components-admin-user-user-balance-history-modal__panel-8">
                    {
                      <p
                        {...ui.dom({
                          className: 'components-admin-user-user-balance-history-modal__description-5',
                          title: ctx.props.user.notes || '',
                        })}
                      >
                        {ctx.props.user.notes ? (
                          <>
                            {ui.text($.t('admin.users.notes'))}
                            {': '}
                            {ui.text(ctx.props.user.notes)}
                          </>
                        ) : (
                          ' '
                        )}
                      </p>
                    }
                    {
                      <p className="components-admin-user-user-balance-history-modal__description-6">
                        {ui.text($.t('admin.users.totalRecharged'))}
                        {': '}
                        {
                          <span className="components-admin-user-user-balance-history-modal__text-4">
                            {ui.text($.totalRecharged === null ? '—' : $.formatPoints($.totalRecharged))}
                          </span>
                        }
                      </p>
                    }
                  </div>
                }
              </div>
            }
            {
              <div className="components-admin-user-user-balance-history-modal__panel-3">
                {!ctx.props.hideActions ? (
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      onClick: () => {
                        $.emit('deposit')
                      },
                      className: 'components-admin-user-user-balance-history-modal__action',
                    })}
                  >
                    {
                      <Icon
                        {...ui.props({
                          name: 'plus',
                          size: 'sm',
                          className: 'components-admin-user-user-balance-history-modal__icon',
                          strokeWidth: 2,
                        })}
                      />
                    }{' '}
                    {ui.text($.t('admin.users.deposit'))}
                  </LiquidButton>
                ) : null}
                {!ctx.props.hideActions ? (
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      onClick: () => {
                        $.emit('withdraw')
                      },
                      className: 'components-admin-user-user-balance-history-modal__action',
                    })}
                  >
                    {
                      <svg
                        className="components-admin-user-user-balance-history-modal__icon-2"
                        fill="none"
                        viewBox="0 0 24 24"
                        stroke="currentColor"
                      >
                        {
                          <path
                            {...ui.dom({
                              strokeLinecap: 'round',
                              strokeLinejoin: 'round',
                              strokeWidth: '2',
                              d: 'M20 12H4',
                            })}
                          />
                        }
                      </svg>
                    }{' '}
                    {ui.text($.t('admin.users.withdraw'))}
                  </LiquidButton>
                ) : null}
              </div>
            }
            {$.loading ? (
              <LoadingState
                {...ui.props({
                  variant: 'section',
                  size: 'sm',
                  className: 'components-admin-user-user-balance-history-modal__panel-9',
                })}
              />
            ) : $.loadFailed ? (
              <div role="alert" className="components-admin-user-user-balance-history-modal__panel-10">
                {
                  <p className="components-admin-user-user-balance-history-modal__description-7">
                    {ui.text($.t('admin.users.failedToLoadBalanceHistory'))}
                  </p>
                }
              </div>
            ) : $.history.length === 0 ? (
              <div className="components-admin-user-user-balance-history-modal__panel-10">
                {
                  <p className="components-admin-user-user-balance-history-modal__description-7">
                    {ui.text($.t('admin.users.noBalanceHistory'))}
                  </p>
                }
              </div>
            ) : (
              <div className="components-admin-user-user-balance-history-modal__panel-11">
                {ui.list($.history, (item) => (
                  <div key={item.id} className="components-admin-user-user-balance-history-modal__panel-12">
                    {
                      <div className="components-admin-user-user-balance-history-modal__panel-13">
                        {
                          <div className="components-admin-user-user-balance-history-modal__panel-14">
                            {
                              <div
                                {...ui.dom({
                                  className: [
                                    'components-admin-user-user-balance-history-modal__panel-17',
                                    $.getIconBg(item),
                                  ],
                                })}
                              >
                                {
                                  <Icon
                                    {...ui.props({
                                      name: $.getIconName(item),
                                      size: 'sm',
                                      className: $.getIconColor(item),
                                    })}
                                  />
                                }
                              </div>
                            }
                            {
                              <div>
                                {
                                  <p className="components-admin-user-user-balance-history-modal__description-8">
                                    {ui.text($.getItemTitle(item))}
                                  </p>
                                }
                                {item.notes ? (
                                  <p
                                    {...ui.dom({
                                      className:
                                        'components-admin-user-user-balance-history-modal__description-9',
                                      title: item.notes,
                                    })}
                                  >
                                    {ui.text(
                                      item.notes.length > 60
                                        ? item.notes.substring(0, 55) + '...'
                                        : item.notes,
                                    )}
                                  </p>
                                ) : null}
                                {
                                  <p className="components-admin-user-user-balance-history-modal__description-10">
                                    {ui.text($.formatDateTime(item.used_at || item.created_at))}
                                  </p>
                                }
                              </div>
                            }
                          </div>
                        }
                        {
                          <div className="components-admin-user-user-balance-history-modal__panel-15">
                            {
                              <p
                                {...ui.dom({
                                  className: [
                                    'components-admin-user-user-balance-history-modal__description-12',
                                    $.getValueColor(item),
                                  ],
                                })}
                              >
                                {ui.text($.formatValue(item))}
                              </p>
                            }
                            {$.isAdminType(item.type) ? (
                              <p className="components-admin-user-user-balance-history-modal__description-2">
                                {ui.text($.t('redeem.adminAdjustment'))}
                              </p>
                            ) : (
                              <p className="components-admin-user-user-balance-history-modal__description-11">
                                {ui.text(item.code.slice(0, 8))}
                                {'... '}
                              </p>
                            )}
                          </div>
                        }
                      </div>
                    }
                  </div>
                ))}
              </div>
            )}
            {$.totalPages > 1 ? (
              <div className="components-admin-user-user-balance-history-modal__panel-16">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      disabled: $.currentPage <= 1,
                      className:
                        'components-admin-user-user-balance-history-modal__element btn btn-secondary',
                      onClick: () => {
                        $.loadHistory($.currentPage - 1)
                      },
                    })}
                  >
                    {ui.text($.t('pagination.previous'))}
                  </LiquidButton>
                }
                {
                  <span className="components-admin-user-user-balance-history-modal__text-5">
                    {ui.text($.currentPage)}
                    {' / '}
                    {ui.text($.totalPages)}
                  </span>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      disabled: $.currentPage >= $.totalPages,
                      className:
                        'components-admin-user-user-balance-history-modal__element btn btn-secondary',
                      onClick: () => {
                        $.loadHistory($.currentPage + 1)
                      },
                    })}
                  >
                    {ui.text($.t('pagination.next'))}
                  </LiquidButton>
                }
              </div>
            ) : null}
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)

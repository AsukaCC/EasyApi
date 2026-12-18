import { LiquidButton } from '@/components/liquid'
import { ref, watch, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminPaymentAPI } from '@/api/admin/payment'
import { extractI18nErrorMessage } from '@/utils/apiError'
import type { CurrencyAmounts, DashboardStats, TopUserPaymentStats } from '@/types/payment'
import AppLayout from '@/components/layout/AppLayout'
import LoadingState from '@/components/common/LoadingState'
import Icon from '@/components/icons/Icon'
import OrderStatsCards from '@/components/admin/payment/OrderStatsCards'
import DailyRevenueChart from '@/components/admin/payment/DailyRevenueChart'

import * as ui from '@/ui/view'

export default ui.view('AdminPaymentDashboardView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const DAYS_OPTIONS = [7, 30, 90] as const
  const days = ref<number>(30)
  const loading = ref(false)
  const stats = ref<DashboardStats | null>(null)

  function methodColor(type: string): string {
    const c: Record<string, string> = {
      alipay: 'status-fill--info',
      wxpay: 'status-fill--success',
      alipay_direct: 'status-fill--info',
      wxpay_direct: 'status-fill--success',
      stripe: 'status-fill--accent',
    }
    return c[type] || 'status-fill--neutral'
  }

  function rankClass(idx: number): string {
    if (idx === 0) return 'views-admin-orders-admin-payment-dashboard-view__state'
    if (idx === 1) return 'views-admin-orders-admin-payment-dashboard-view__state-2'
    if (idx === 2) return 'views-admin-orders-admin-payment-dashboard-view__state-3'
    return 'views-admin-orders-admin-payment-dashboard-view__state-4'
  }

  function sortedAmounts(amounts: CurrencyAmounts): [string, number][] {
    return Object.entries(amounts).sort(([left], [right]) => left.localeCompare(right))
  }

  function sortedTopUsers(
    usersByCurrency: Record<string, TopUserPaymentStats[]>,
  ): [string, TopUserPaymentStats[]][] {
    return Object.entries(usersByCurrency).sort(([left], [right]) => left.localeCompare(right))
  }

  function hasTopUsers(usersByCurrency: Record<string, TopUserPaymentStats[]>): boolean {
    return Object.values(usersByCurrency).some((users) => users.length > 0)
  }

  function formatMoney(currency: string, amount: number): string {
    return new Intl.NumberFormat(undefined, { style: 'currency', currency }).format(amount)
  }

  async function loadDashboard() {
    loading.value = true
    try {
      const res = await adminPaymentAPI.getDashboard(days.value)
      stats.value = res.data
    } catch (err: unknown) {
      appStore.showError(extractI18nErrorMessage(err, t, 'payment.errors', t('common.error')))
    } finally {
      loading.value = false
    }
  }

  watch(days, () => loadDashboard())
  onMounted(() => loadDashboard())

  const $ = ui.bindings({
    DAYS_OPTIONS,
    days,
    t,
    loadDashboard,
    loading,
    stats,
    methodColor,
    sortedAmounts,
    formatMoney,
    hasTopUsers,
    sortedTopUsers,
    rankClass,
  })
  return () => (
    <AppLayout
      {...ui.props({
        slots: {
          'header-actions': () => (
            <>
              {
                <div className="views-admin-orders-admin-payment-dashboard-view__panel-4">
                  {ui.list($.DAYS_OPTIONS, (d) => (
                    <LiquidButton
                      key={d}
                      {...ui.props({
                        variant: 'ghost',
                        type: 'button',
                        className: [
                          'views-admin-orders-admin-payment-dashboard-view__action',
                          $.days === d
                            ? 'views-admin-orders-admin-payment-dashboard-view__action-2'
                            : 'views-admin-orders-admin-payment-dashboard-view__action-3',
                        ],
                        onClick: () => {
                          $.days = d
                        },
                      })}
                    >
                      {ui.text(d)}
                      {ui.text($.t('payment.admin.daySuffix'))}
                    </LiquidButton>
                  ))}
                </div>
              }
              {
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    onClick: $.loadDashboard,
                    disabled: $.loading,
                    className: 'btn btn-secondary',
                    title: $.t('common.refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-admin-orders-admin-payment-dashboard-view__icon' : '',
                      })}
                    />
                  }
                </LiquidButton>
              }
            </>
          ),
        },
      })}
    >
      {
        <div className="views-admin-orders-admin-payment-dashboard-view__panel page-stack">
          {$.loading ? (
            <LoadingState {...ui.props({ variant: 'page' })} />
          ) : $.stats ? (
            <>
              {<OrderStatsCards {...ui.props({ stats: $.stats })} />}
              {<DailyRevenueChart {...ui.props({ data: $.stats.daily_series || [], loading: $.loading })} />}
              {
                <div className="views-admin-orders-admin-payment-dashboard-view__panel-6">
                  {
                    <div className="views-admin-orders-admin-payment-dashboard-view__panel-7 card">
                      {
                        <h3 className="views-admin-orders-admin-payment-dashboard-view__heading">
                          {ui.text($.t('payment.admin.paymentDistribution'))}
                        </h3>
                      }
                      {!$.stats.payment_methods?.length ? (
                        <div className="views-admin-orders-admin-payment-dashboard-view__panel-8">
                          {ui.text($.t('payment.admin.noData'))}
                        </div>
                      ) : (
                        <div className="views-admin-orders-admin-payment-dashboard-view__panel-9">
                          {ui.list($.stats.payment_methods, (method) => (
                            <div
                              key={method.type}
                              className="views-admin-orders-admin-payment-dashboard-view__panel-10"
                            >
                              {
                                <div className="views-admin-orders-admin-payment-dashboard-view__panel-3">
                                  {
                                    <span
                                      {...ui.dom({
                                        className: [
                                          'views-admin-orders-admin-payment-dashboard-view__text-5',
                                          $.methodColor(method.type),
                                        ],
                                      })}
                                    />
                                  }
                                  {
                                    <span className="views-admin-orders-admin-payment-dashboard-view__text">
                                      {ui.text($.t('payment.methods.' + method.type, method.type))}
                                    </span>
                                  }
                                </div>
                              }
                              {
                                <div className="views-admin-orders-admin-payment-dashboard-view__panel-11">
                                  {ui.list($.sortedAmounts(method.amount), ([currency, amount]) => (
                                    <span
                                      key={currency}
                                      className="views-admin-orders-admin-payment-dashboard-view__text-2"
                                    >
                                      {ui.text($.formatMoney(currency, amount))}
                                    </span>
                                  ))}
                                  {
                                    <span className="views-admin-orders-admin-payment-dashboard-view__text-3">
                                      {'('}
                                      {ui.text(method.count)}
                                      {')'}
                                    </span>
                                  }
                                </div>
                              }
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  }
                  {
                    <div className="views-admin-orders-admin-payment-dashboard-view__panel-7 card">
                      {
                        <h3 className="views-admin-orders-admin-payment-dashboard-view__heading">
                          {ui.text($.t('payment.admin.topUsers'))}
                        </h3>
                      }
                      {!$.hasTopUsers($.stats.top_users) ? (
                        <div className="views-admin-orders-admin-payment-dashboard-view__panel-8">
                          {ui.text($.t('payment.admin.noData'))}
                        </div>
                      ) : (
                        <div className="views-admin-orders-admin-payment-dashboard-view__panel-12">
                          {ui.list($.sortedTopUsers($.stats.top_users), ([currency, users]) => (
                            <div
                              key={currency}
                              className="views-admin-orders-admin-payment-dashboard-view__panel-12"
                            >
                              {
                                <p className="views-admin-orders-admin-payment-dashboard-view__description">
                                  {ui.text(currency)}
                                </p>
                              }
                              {ui.list(users, (user, idx) => (
                                <div
                                  key={user.user_id}
                                  className="views-admin-orders-admin-payment-dashboard-view__panel-13"
                                >
                                  {
                                    <div className="views-admin-orders-admin-payment-dashboard-view__panel-14">
                                      {
                                        <span
                                          {...ui.dom({
                                            className: [
                                              'views-admin-orders-admin-payment-dashboard-view__text-6',
                                              $.rankClass(idx),
                                            ],
                                          })}
                                        >
                                          {ui.text(idx + 1)}
                                        </span>
                                      }
                                      {
                                        <span className="views-admin-orders-admin-payment-dashboard-view__text">
                                          {ui.text(user.email)}
                                        </span>
                                      }
                                    </div>
                                  }
                                  {
                                    <span className="views-admin-orders-admin-payment-dashboard-view__text-4">
                                      {ui.text($.formatMoney(currency, user.amount))}
                                    </span>
                                  }
                                </div>
                              ))}
                            </div>
                          ))}
                        </div>
                      )}
                    </div>
                  }
                </div>
              }
            </>
          ) : null}
        </div>
      }
    </AppLayout>
  )
})

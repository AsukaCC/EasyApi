import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import { ref, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAuthStore } from '@/stores/auth'
import { useAppStore } from '@/stores/app'
import { useSubscriptionStore } from '@/stores/subscriptions'
import { redeemAPI, type RedeemHistoryItem } from '@/api'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import { formatDateTime, formatPoints } from '@/utils/format'
import './RedeemView.css'

import * as ui from '@/ui/view'

export default ui.view('RedeemView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const authStore = useAuthStore()
  const appStore = useAppStore()
  const subscriptionStore = useSubscriptionStore()

  const redeemCode = ref('')
  const submitting = ref(false)

  // History data
  const history = ref<RedeemHistoryItem[]>([])
  const loadingHistory = ref(false)

  // Helper functions for history display
  const isBalanceType = (type: string) => {
    return type === 'balance'
  }

  const isSubscriptionType = (type: string) => {
    return type === 'subscription'
  }

  // 条目语义色:余额 = success/danger、订阅 = purple、并发 = info/warning
  const historyTone = (item: RedeemHistoryItem) => {
    if (isBalanceType(item.type)) return item.value >= 0 ? 'success' : 'danger'
    if (isSubscriptionType(item.type)) return 'purple'
    return item.value >= 0 ? 'info' : 'warning'
  }

  const getHistoryItemTitle = (item: RedeemHistoryItem) => {
    if (item.type === 'balance') {
      return t('redeem.balanceAddedRedeem')
    } else if (item.type === 'concurrency') {
      return t('redeem.concurrencyAddedRedeem')
    } else if (item.type === 'subscription') {
      return t('redeem.subscriptionAssigned')
    }
    return t('common.unknown')
  }

  const formatHistoryValue = (item: RedeemHistoryItem) => {
    if (isBalanceType(item.type)) {
      const sign = item.value >= 0 ? '+' : ''
      return `${sign}${formatPoints(item.value)}`
    } else if (isSubscriptionType(item.type)) {
      // 订阅类型显示有效天数和分组名称
      const days = item.validity_days || Math.round(item.value)
      const groupName = item.group?.name || ''
      return groupName ? `${days}${t('redeem.days')} - ${groupName}` : `${days}${t('redeem.days')}`
    } else {
      const sign = item.value >= 0 ? '+' : ''
      return `${sign}${item.value} ${t('redeem.requests')}`
    }
  }

  const fetchHistory = async () => {
    loadingHistory.value = true
    try {
      history.value = (await redeemAPI.getHistory()).filter((item) =>
        ['balance', 'concurrency', 'subscription'].includes(item.type),
      )
    } catch (error) {
      console.error('Failed to fetch history:', error)
    } finally {
      loadingHistory.value = false
    }
  }

  const handleRedeem = async () => {
    if (!redeemCode.value.trim()) {
      appStore.showError(t('redeem.pleaseEnterCode'))
      return
    }

    submitting.value = true

    try {
      const result = await redeemAPI.redeem(redeemCode.value.trim())

      // Refresh user data to get updated balance/concurrency
      await authStore.refreshUser()

      // If subscription type, immediately refresh subscription status
      if (result.type === 'subscription') {
        try {
          await subscriptionStore.fetchActiveSubscriptions(true) // force refresh
        } catch (error) {
          console.error('Failed to refresh subscriptions after redeem:', error)
          appStore.showWarning(t('redeem.subscriptionRefreshFailed'))
        }
      }

      // Clear the input
      redeemCode.value = ''

      // Refresh history
      await fetchHistory()

      // Show success toast
      appStore.showSuccess(t('redeem.codeRedeemSuccess'))
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('redeem.failedToRedeem'))
    } finally {
      submitting.value = false
    }
  }

  onMounted(() => {
    fetchHistory()
  })

  const $ = ui.bindings({
    t,
    handleRedeem,
    submitting,
    redeemCode,
    history,
    loadingHistory,
    historyTone,
    isBalanceType,
    isSubscriptionType,
    getHistoryItemTitle,
    formatDateTime,
    formatHistoryValue,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-a468a293d': '' })}>
      {
        <div data-s-a468a293d="" className="redeem-page">
          {
            <section
              {...ui.dom({
                'data-s-a468a293d': '',
                className: 'redeem-card card',
                'aria-label': $.t('redeem.title'),
              })}
            >
              {
                <header data-s-a468a293d="" className="redeem-card__header">
                  {
                    <div data-s-a468a293d="" className="redeem-card__title-group">
                      {
                        <span data-s-a468a293d="" className="redeem-card__icon redeem-card__icon--primary">
                          {<Icon {...ui.props({ 'data-s-a468a293d': '', name: 'gift', size: 'md' })} />}
                        </span>
                      }
                      {
                        <div data-s-a468a293d="">
                          {
                            <h2 data-s-a468a293d="" className="redeem-card__title">
                              {ui.text($.t('redeem.title'))}
                            </h2>
                          }
                          {
                            <p data-s-a468a293d="" className="redeem-card__description">
                              {ui.text($.t('redeem.description'))}
                            </p>
                          }
                        </div>
                      }
                    </div>
                  }
                </header>
              }
              {
                <form
                  {...ui.dom({
                    'data-s-a468a293d': '',
                    className: 'redeem-form',
                    onSubmit: ui.event(['prevent'], $.handleRedeem),
                  })}
                >
                  {
                    <label data-s-a468a293d="" htmlFor="code" className="input-label">
                      {ui.text($.t('redeem.redeemCodeLabel'))}
                    </label>
                  }
                  {
                    <div data-s-a468a293d="" className="redeem-form__row">
                      {
                        <div data-s-a468a293d="" className="redeem-form__field">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-a468a293d': '',
                                name: 'gift',
                                size: 'md',
                                className: 'redeem-form__field-icon',
                              })}
                            />
                          }
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-a468a293d': '',
                                  id: 'code',
                                  type: 'text',
                                  required: true,
                                  placeholder: $.t('redeem.redeemCodePlaceholder'),
                                  disabled: $.submitting,
                                  className: 'redeem-form__input input',
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.redeemCode,
                                  ($next: any) => {
                                    $.redeemCode = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-a468a293d': '',
                            'aria-busy': $.submitting,
                            type: 'submit',
                            disabled: !$.redeemCode || $.submitting,
                            className: 'redeem-form__submit btn btn-primary',
                          })}
                        >
                          {
                            <LoadingButtonContent
                              {...ui.props({
                                'data-s-a468a293d': '',
                                loading: $.submitting,
                                loadingText: $.t('redeem.redeeming'),
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({ 'data-s-a468a293d': '', name: 'checkCircle', size: 'md' })}
                                />
                              }{' '}
                              {ui.text($.t('redeem.redeemButton'))}
                            </LoadingButtonContent>
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <p data-s-a468a293d="" className="input-hint">
                      {ui.text($.t('redeem.redeemCodeHint'))}
                    </p>
                  }
                </form>
              }
            </section>
          }
          {
            <section
              {...ui.dom({
                'data-s-a468a293d': '',
                className: 'redeem-card card',
                'aria-label': $.t('redeem.recentActivity'),
              })}
            >
              {
                <header data-s-a468a293d="" className="redeem-card__header">
                  {
                    <div data-s-a468a293d="" className="redeem-card__title-group">
                      {
                        <span data-s-a468a293d="" className="redeem-card__icon redeem-card__icon--neutral">
                          {<Icon {...ui.props({ 'data-s-a468a293d': '', name: 'clock', size: 'md' })} />}
                        </span>
                      }
                      {
                        <h2 data-s-a468a293d="" className="redeem-card__title">
                          {ui.text($.t('redeem.recentActivity'))}
                        </h2>
                      }
                    </div>
                  }
                  {$.history.length > 0 ? (
                    <span data-s-a468a293d="" className="badge badge-gray">
                      {ui.text($.history.length)}
                    </span>
                  ) : null}
                </header>
              }
              {
                <div data-s-a468a293d="" className="redeem-card__body">
                  {$.loadingHistory ? (
                    <LoadingState
                      {...ui.props({
                        'data-s-a468a293d': '',
                        variant: 'section',
                        size: 'md',
                        className: 'redeem-history__state',
                      })}
                    />
                  ) : $.history.length > 0 ? (
                    <div data-s-a468a293d="" className="redeem-history">
                      {ui.list($.history, (item) => (
                        <div key={item.id} data-s-a468a293d="" className="redeem-history__item">
                          {
                            <div data-s-a468a293d="" className="redeem-history__main">
                              {
                                <span
                                  {...ui.dom({
                                    'data-s-a468a293d': '',
                                    className: [
                                      'redeem-history__chip',
                                      `redeem-history__chip--${$.historyTone(item)}`,
                                    ],
                                  })}
                                >
                                  {$.isBalanceType(item.type) ? (
                                    <Icon
                                      {...ui.props({ 'data-s-a468a293d': '', name: 'sparkles', size: 'md' })}
                                    />
                                  ) : $.isSubscriptionType(item.type) ? (
                                    <Icon
                                      {...ui.props({ 'data-s-a468a293d': '', name: 'badge', size: 'md' })}
                                    />
                                  ) : (
                                    <Icon
                                      {...ui.props({ 'data-s-a468a293d': '', name: 'bolt', size: 'md' })}
                                    />
                                  )}
                                </span>
                              }
                              {
                                <div data-s-a468a293d="" className="redeem-history__text">
                                  {
                                    <p data-s-a468a293d="" className="redeem-history__title">
                                      {ui.text($.getHistoryItemTitle(item))}
                                    </p>
                                  }
                                  {
                                    <p data-s-a468a293d="" className="redeem-history__time">
                                      {ui.text($.formatDateTime(item.used_at))}
                                    </p>
                                  }
                                </div>
                              }
                            </div>
                          }
                          {
                            <div data-s-a468a293d="" className="redeem-history__meta">
                              {
                                <p
                                  {...ui.dom({
                                    'data-s-a468a293d': '',
                                    className: [
                                      'redeem-history__value',
                                      `redeem-history__value--${$.historyTone(item)}`,
                                    ],
                                  })}
                                >
                                  {ui.text($.formatHistoryValue(item))}
                                </p>
                              }
                              {
                                <p data-s-a468a293d="" className="redeem-history__code">
                                  {ui.text(item.code.slice(0, 8))}
                                  {'...'}
                                </p>
                              }
                            </div>
                          }
                        </div>
                      ))}
                    </div>
                  ) : (
                    <div data-s-a468a293d="" className="empty-state">
                      {
                        <Icon
                          {...ui.props({
                            'data-s-a468a293d': '',
                            name: 'clock',
                            size: 'xl',
                            className: 'empty-state-icon',
                          })}
                        />
                      }
                      {
                        <p data-s-a468a293d="" className="empty-state-description">
                          {ui.text($.t('redeem.historyWillAppear'))}
                        </p>
                      }
                    </div>
                  )}
                </div>
              }
            </section>
          }
        </div>
      }
    </AppLayout>
  )
})

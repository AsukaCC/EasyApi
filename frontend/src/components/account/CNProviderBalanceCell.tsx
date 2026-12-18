import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type { CNProviderBalanceEntry, CNProviderBalanceResult } from '@/api/admin/cnProviders'
import type { Account } from '@/types'
import { platformTextClass } from '@/utils/platformColors'
import { cnBalanceCellVisible } from './credentialsBuilder'

import * as ui from '@/ui/view'

export default ui.view('CNProviderBalanceCell', ['account'], [], [], (ctx) => {
  const props = ctx.inputs<{
    account: Account
  }>()

  const { t } = useI18n()

  const readMode = (): string => {
    const mode = props.account.credentials?.account_mode
    return typeof mode === 'string' ? mode : ''
  }

  // 仅 kimi / deepseek payg 账号有公开余额端点（智谱 payg 无）。
  const visible = computed(() => cnBalanceCellVisible(props.account.platform, readMode()))

  const loading = ref(false)
  const error = ref<string | null>(null)
  const data = ref<CNProviderBalanceResult | null>(null)

  const extraKey = (suffix: string) => `${props.account.platform}_${suffix}`

  // 落库快照（后端周期探测/响应式写入 account.Extra）。
  const snapshotBalance = computed(() => {
    const v = props.account.extra?.[extraKey('balance')]
    return typeof v === 'number' ? v : null
  })
  const snapshotCurrency = computed(() => {
    const v = props.account.extra?.[extraKey('balance_currency')]
    return typeof v === 'string' ? v : ''
  })
  // 多币种快照（后端写 <platform>_balances：[{currency, balance}]，deepseek CNY+USD）。
  const snapshotBalances = computed<CNProviderBalanceEntry[]>(() => {
    const v = props.account.extra?.[extraKey('balances')]
    if (!Array.isArray(v)) return []
    return v.flatMap((item): CNProviderBalanceEntry[] => {
      if (!item || typeof item !== 'object') return []
      const { currency, balance } = item as Record<string, unknown>
      if (typeof currency !== 'string' || typeof balance !== 'number') return []
      return [{ currency, balance }]
    })
  })
  const balanceLow = computed(() => props.account.extra?.[extraKey('balance_low')] === true)

  // 优先用探测结果，其次落库快照。多币种返回全部明细，否则主币种单条。
  const currentEntries = computed<CNProviderBalanceEntry[]>(() => {
    if (data.value && data.value.success) {
      if (data.value.balances && data.value.balances.length > 0) return data.value.balances
      return [{ currency: data.value.currency || '', balance: data.value.balance }]
    }
    if (snapshotBalances.value.length > 0) return snapshotBalances.value
    if (snapshotBalance.value != null) {
      return [{ currency: snapshotCurrency.value, balance: snapshotBalance.value }]
    }
    return []
  })

  const formatEntry = (entry: CNProviderBalanceEntry): string => {
    const fixed = entry.balance >= 100 ? entry.balance.toFixed(0) : entry.balance.toFixed(2)
    return `${entry.currency || '¥'} ${fixed}`
  }

  const balanceLabel = computed(() => {
    if (currentEntries.value.length === 0) {
      // 修复:此前误引 admin.accounts.grokBalance(实际嵌套在 usageWindow 下),
      // 未命中时渲染原始 key。CN 供应商使用自己的占位键。
      return t('admin.accounts.cnProviders.balance')
    }
    return currentEntries.value.map(formatEntry).join(' · ')
  })

  const extractErrorMessage = (e: unknown): string => {
    const err = e as {
      message?: string
      reason?: string
      response?: { data?: { message?: string; error?: string } }
    }
    return (
      err?.message ||
      err?.reason ||
      err?.response?.data?.message ||
      err?.response?.data?.error ||
      t('common.error')
    )
  }

  const truncatedError = computed(() => {
    if (!error.value) return ''
    return error.value.length > 80 ? `${error.value.slice(0, 80)}...` : error.value
  })

  const handleProbe = async () => {
    if (loading.value) return
    loading.value = true
    error.value = null
    try {
      const result = await adminAPI.cnProviders.queryBalance(props.account.id)
      // 失败时保留快照展示（仅显示错误行），成功才覆盖。
      if (result.success) {
        data.value = result
      } else {
        error.value = result.error || t('common.error')
      }
    } catch (e) {
      error.value = extractErrorMessage(e)
    } finally {
      loading.value = false
    }
  }

  watch(
    () => props.account.id,
    () => {
      data.value = null
      error.value = null
      loading.value = false
    },
  )

  const $ = ui.bindings({
    platformTextClass,
    loading,
    handleProbe,
    balanceLabel,
    t,
    balanceLow,
    error,
    truncatedError,
    visible,
  })
  return () =>
    $.visible ? (
      <div className="components-account-cnprovider-balance-cell__panel">
        {
          <div className="components-account-cnprovider-balance-cell__panel-2">
            {
              <LiquidButton
                {...ui.props({
                  variant: 'ghost',
                  type: 'button',
                  className: [
                    'components-account-cnprovider-balance-cell__action',
                    $.platformTextClass(ctx.props.account.platform),
                  ],
                  disabled: $.loading,
                  onClick: $.handleProbe,
                })}
              >
                {
                  <svg
                    {...ui.dom({
                      className: [
                        'components-account-cnprovider-balance-cell__icon',
                        {
                          'components-account-cnprovider-balance-cell__icon-2': $.loading,
                        },
                      ],
                      fill: 'none',
                      stroke: 'currentColor',
                      viewBox: '0 0 24 24',
                    })}
                  >
                    {
                      <path
                        {...ui.dom({
                          strokeLinecap: 'round',
                          strokeLinejoin: 'round',
                          strokeWidth: '2',
                          d: 'M4 4v5h.582m15.356 2A8.001 8.001 0 004.582 9m0 0H9m11 11v-5h-.581m0 0a8.003 8.003 0 01-15.357-2m15.357 2H15',
                        })}
                      />
                    }
                  </svg>
                }{' '}
                {ui.text($.balanceLabel)}
              </LiquidButton>
            }
            {$.balanceLow ? (
              <span className="components-account-cnprovider-balance-cell__text">
                {ui.text($.t('admin.accounts.cnProviders.balanceLow'))}
              </span>
            ) : null}
          </div>
        }
        {$.error ? (
          <div
            {...ui.dom({ className: 'components-account-cnprovider-balance-cell__panel-3', title: $.error })}
          >
            {ui.text($.truncatedError)}
          </div>
        ) : null}
      </div>
    ) : null
})

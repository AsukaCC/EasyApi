import { LiquidButton } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import HelpTooltip from '@/components/common/HelpTooltip'
import Icon from '@/components/icons/Icon'
import { formatMultiplier } from '@/utils/formatters'
import type { Account, UpstreamBillingProbeSnapshot } from '@/types'

import * as ui from '@/ui/view'

export default ui.view(
  'UpstreamBillingRateCell',
  ['account', 'now', 'probing', 'globalProbeEnabled'],
  ['onProbe'],
  ['probing'],
  (ctx) => {
    const props = ctx.defaults<{
      account: Account
      now: number
      probing?: boolean
      globalProbeEnabled?: boolean
    }>({
      globalProbeEnabled: true,
    })

    ctx.events<{
      (event: 'probe'): void
    }>()

    const { t } = useI18n()
    const CLOCK_SKEW_TOLERANCE_MS = 5 * 60 * 1000
    // 探测资格已放宽到全部 API-key 平台（上游是 EasySub2api 即可应答）。
    const eligible = computed(() => props.account.type === 'apikey')
    const snapshot = computed<UpstreamBillingProbeSnapshot | undefined>(
      () => props.account.extra?.upstream_billing_probe,
    )
    const data = computed(() => snapshot.value?.data)
    const probeEnabled = computed(() => props.account.extra?.upstream_billing_probe_enabled === true)
    const nextProbeAt = computed(() => {
      const value = snapshot.value?.next_probe_at
      return typeof value === 'string' && Number.isFinite(Date.parse(value)) ? value : ''
    })
    const receivedAt = computed(() =>
      typeof snapshot.value?.received_at === 'string' ? Date.parse(snapshot.value.received_at) : Number.NaN,
    )
    const freshUntil = computed(() => {
      if (typeof snapshot.value?.fresh_until === 'string') return Date.parse(snapshot.value.fresh_until)
      if (snapshot.value?.status !== 'ok' || typeof snapshot.value.next_probe_at !== 'string')
        return Number.NaN
      const nextProbeAt = Date.parse(snapshot.value.next_probe_at)
      return Number.isFinite(nextProbeAt) && nextProbeAt > receivedAt.value
        ? receivedAt.value + 2 * (nextProbeAt - receivedAt.value)
        : Number.NaN
    })
    const validTimestamps = computed(() => {
      if (!Number.isFinite(receivedAt.value) || receivedAt.value > props.now + CLOCK_SKEW_TOLERANCE_MS)
        return false
      return Number.isFinite(freshUntil.value) && freshUntil.value > receivedAt.value
    })
    const stale = computed(() => {
      if (!snapshot.value) return false
      if (!Number.isFinite(receivedAt.value)) return snapshot.value.status === 'ok'
      if (!validTimestamps.value) return true
      return props.now > freshUntil.value
    })
    const currentEffectiveRate = computed(() => {
      const billing = data.value
      if (!billing) return null
      if (billing.billing_scope !== 'token') return null
      const base = billing.resolved_rate_multiplier
      if (typeof base !== 'number' || !Number.isFinite(base) || base < 0) return null
      // Peak and legacy independent media multipliers are configuration-only.
      // User billing is group x user, with any time-window discount applied by
      // the transactional billing snapshot rather than this display helper.
      return base
    })
    const lastDetectedRate = computed(() => {
      const value = data.value?.effective_rate_multiplier
      return typeof value === 'number' && Number.isFinite(value) && value >= 0
        ? Number(value.toPrecision(12))
        : null
    })
    const elapsedSinceLastSuccess = computed(() => {
      if (!Number.isFinite(receivedAt.value)) return '-'
      const elapsedMinutes = Math.max(0, Math.floor((props.now - receivedAt.value) / 60_000))
      if (elapsedMinutes < 1) return t('admin.accounts.upstreamBilling.justNow')
      if (elapsedMinutes < 60)
        return t('admin.accounts.upstreamBilling.minutesAgo', { count: elapsedMinutes })
      const elapsedHours = Math.floor(elapsedMinutes / 60)
      if (elapsedHours < 24) return t('admin.accounts.upstreamBilling.hoursAgo', { count: elapsedHours })
      return t('admin.accounts.upstreamBilling.daysAgo', { count: Math.floor(elapsedHours / 24) })
    })
    const effectiveRate = computed(() => {
      if (!validTimestamps.value || stale.value || !['ok', 'failed'].includes(snapshot.value?.status ?? ''))
        return '-'
      const value = currentEffectiveRate.value
      return value == null ? '-' : `${formatMultiplier(value)}x`
    })
    const statusLabel = computed(() => {
      if (!snapshot.value) return t('admin.accounts.upstreamBilling.notProbed')
      if (snapshot.value.status === 'unsupported') return t('admin.accounts.upstreamBilling.unsupported')
      if (stale.value) return t('admin.accounts.upstreamBilling.stale')
      if (snapshot.value.status === 'failed') return t('admin.accounts.upstreamBilling.failed')
      return ''
    })
    const statusClass = computed(() => {
      if (!snapshot.value) return 'components-account-upstream-billing-rate-cell__text-6'
      if (snapshot.value.status === 'unsupported')
        return 'components-account-upstream-billing-rate-cell__state-2'
      if (stale.value) return 'components-account-upstream-billing-rate-cell__state-3'
      if (snapshot.value.status === 'failed') return 'components-account-upstream-billing-rate-cell__state-4'
      return ''
    })
    const hasEffectiveRate = computed(() => effectiveRate.value !== '-')
    const primaryValue = computed(() =>
      hasEffectiveRate.value ? effectiveRate.value : statusLabel.value || '-',
    )
    const formatDate = (value?: string) =>
      value
        ? formatDateWithOptions(
            new Date(value),
            {
              month: '2-digit',
              day: '2-digit',
              hour: '2-digit',
              minute: '2-digit',
            },
            undefined,
          )
        : '-'

    const $ = ui.bindings({
      hasEffectiveRate,
      statusClass,
      primaryValue,
      t,
      data,
      currentEffectiveRate,
      formatDate,
      snapshot,
      lastDetectedRate,
      elapsedSinceLastSuccess,
      stale,
      statusLabel,
      nextProbeAt,
      probeEnabled,
      eligible,
    })
    return () =>
      $.eligible ? (
        <div className="components-account-upstream-billing-rate-cell__panel">
          {
            <HelpTooltip
              {...ui.props({
                className: 'components-account-upstream-billing-rate-cell__help-tooltip',
                widthClass: 'components-account-upstream-billing-rate-cell__state',
                'data-testid': 'upstream-billing-details',
                slots: {
                  trigger: () => (
                    <span
                      {...ui.dom({
                        className: [
                          'components-account-upstream-billing-rate-cell__text',
                          $.hasEffectiveRate
                            ? 'components-account-upstream-billing-rate-cell__text-5'
                            : $.statusClass || 'components-account-upstream-billing-rate-cell__text-6',
                        ],
                        'data-testid': 'upstream-billing-rate',
                      })}
                    >
                      {ui.text($.primaryValue)}
                    </span>
                  ),
                },
              })}
            >
              {
                <div className="components-account-upstream-billing-rate-cell__panel-2">
                  {$.hasEffectiveRate && $.data ? (
                    <>
                      {
                        <p>
                          {ui.text(
                            $.t('admin.accounts.upstreamBilling.groupRate', {
                              value: $.data.group_rate_multiplier,
                            }),
                          )}
                        </p>
                      }
                      {$.data.user_rate_multiplier != null ? (
                        <p>
                          {ui.text(
                            $.t('admin.accounts.upstreamBilling.userRate', {
                              value: $.data.user_rate_multiplier,
                            }),
                          )}
                        </p>
                      ) : null}
                      {
                        <p>
                          {ui.text(
                            $.data.peak_rate_enabled
                              ? $.t('admin.accounts.upstreamBilling.peakRate', {
                                  start: $.data.peak_start,
                                  end: $.data.peak_end,
                                  value: $.data.peak_rate_multiplier,
                                  timezone: $.data.timezone,
                                })
                              : $.t('admin.accounts.upstreamBilling.noPeakRate'),
                          )}
                        </p>
                      }
                      {
                        <p>
                          {ui.text(
                            $.t('admin.accounts.upstreamBilling.effectiveRate', {
                              value: $.currentEffectiveRate ?? '-',
                            }),
                          )}
                        </p>
                      }
                      {
                        <p>
                          {ui.text(
                            $.t('admin.accounts.upstreamBilling.updatedAt', {
                              value: $.formatDate($.snapshot?.received_at),
                            }),
                          )}
                        </p>
                      }
                    </>
                  ) : $.stale && $.lastDetectedRate != null ? (
                    <>
                      {
                        <p data-testid="upstream-billing-last-rate">
                          {ui.text(
                            $.t('admin.accounts.upstreamBilling.lastDetectedRate', {
                              value: $.lastDetectedRate,
                            }),
                          )}
                        </p>
                      }
                      {
                        <p data-testid="upstream-billing-last-time">
                          {ui.text(
                            $.t('admin.accounts.upstreamBilling.lastDetectedAt', {
                              value: $.formatDate($.snapshot?.received_at),
                            }),
                          )}
                        </p>
                      }
                      {
                        <p data-testid="upstream-billing-elapsed">
                          {ui.text(
                            $.t('admin.accounts.upstreamBilling.elapsedSince', {
                              value: $.elapsedSinceLastSuccess,
                            }),
                          )}
                        </p>
                      }
                    </>
                  ) : (
                    <p>{ui.text($.statusLabel || '-')}</p>
                  )}
                  {$.probeEnabled && ctx.props.globalProbeEnabled !== false && $.nextProbeAt ? (
                    <p data-testid="upstream-billing-next-probe">
                      {ui.text(
                        $.t('admin.accounts.upstreamBilling.nextProbeAt', {
                          value: $.formatDate($.nextProbeAt),
                        }),
                      )}
                    </p>
                  ) : null}
                  {
                    <p
                      className="components-account-upstream-billing-rate-cell__description"
                      data-testid="upstream-billing-probe-state"
                    >
                      {ui.text($.t('admin.accounts.upstreamBilling.accountProbeState'))}{' '}
                      {
                        <span
                          {...ui.dom({
                            className: $.probeEnabled
                              ? 'status-text--success'
                              : 'components-account-upstream-billing-rate-cell__text-2',
                          })}
                        >
                          {ui.text(
                            $.probeEnabled
                              ? $.t('admin.accounts.upstreamBilling.enabled')
                              : $.t('admin.accounts.upstreamBilling.disabled'),
                          )}
                        </span>
                      }
                    </p>
                  }
                  {ctx.props.globalProbeEnabled === false ? (
                    <p
                      className="components-account-upstream-billing-rate-cell__description-2"
                      data-testid="upstream-billing-global-probe-state"
                    >
                      {ui.text($.t('admin.accounts.upstreamBilling.globalProbeState'))}{' '}
                      {
                        <span className="components-account-upstream-billing-rate-cell__text-2">
                          {ui.text($.t('admin.accounts.upstreamBilling.disabled'))}
                        </span>
                      }
                    </p>
                  ) : null}
                </div>
              }
            </HelpTooltip>
          }
          {$.hasEffectiveRate && $.statusLabel ? (
            <span
              {...ui.dom({
                className: [$.statusClass, 'components-account-upstream-billing-rate-cell__text-3'],
              })}
            >
              {ui.text($.statusLabel)}
            </span>
          ) : null}
          {
            <LiquidButton
              {...ui.props({
                variant: 'ghost',
                type: 'button',
                className: 'components-account-upstream-billing-rate-cell__action',
                disabled: ctx.props.probing,
                'aria-label': $.t('admin.accounts.upstreamBilling.manualProbe'),
                title: $.t('admin.accounts.upstreamBilling.manualProbe'),
                'data-testid': 'upstream-billing-probe',
                onClick: () => {
                  ctx.emit('probe')
                },
              })}
            >
              {
                <Icon
                  {...ui.props({
                    name: 'refresh',
                    size: 'xs',
                    className: {
                      'components-account-upstream-billing-rate-cell__icon': ctx.props.probing,
                    },
                  })}
                />
              }
            </LiquidButton>
          }
        </div>
      ) : (
        <span className="components-account-upstream-billing-rate-cell__text-4">{'-'}</span>
      )
  },
)

import { LiquidBadge } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { formatDateValue } from '@/utils/datetime'
import Icon from '@/components/icons/Icon'
import HelpTooltip from '@/components/common/HelpTooltip'
import type { Account } from '@/types'
import {
  formatCountdown,
  formatDateTime,
  formatDateTimeToMinute,
  formatCountdownWithSuffix,
  formatTime,
} from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view('AccountStatusIndicator', ['account', 'compact'], ['onShowTempUnsched'], [], (ctx) => {
  const { t } = useI18n()

  const props = ctx.inputs<{
    account: Account
    compact?: boolean
  }>()

  const emit = ctx.events<{
    (e: 'show-temp-unsched', account: Account): void
  }>()

  // Computed: is rate limited (429)
  const isRateLimited = computed(() => {
    if (!props.account.rate_limit_reset_at) return false
    return new Date(props.account.rate_limit_reset_at) > new Date()
  })

  type AccountModelStatusItem = {
    kind: 'rate_limit' | 'credits_exhausted' | 'credits_active'
    model: string
    reset_at: string
  }

  // Computed: active model statuses (普通模型限流 + 积分耗尽 + 走积分中)
  const activeModelStatuses = computed<AccountModelStatusItem[]>(() => {
    const extra = props.account.extra as Record<string, unknown> | undefined
    const modelLimits = extra?.model_rate_limits as
      Record<string, { rate_limited_at: string; rate_limit_reset_at: string }> | undefined
    const now = new Date()
    const items: AccountModelStatusItem[] = []

    if (!modelLimits) return items

    // 检查 AICredits key 是否生效（积分是否耗尽）
    const aiCreditsEntry = modelLimits['AICredits']
    const hasActiveAICredits = aiCreditsEntry && new Date(aiCreditsEntry.rate_limit_reset_at) > now
    const allowOverages = !!extra?.allow_overages

    for (const [model, info] of Object.entries(modelLimits)) {
      if (new Date(info.rate_limit_reset_at) <= now) continue

      if (model === 'AICredits') {
        // AICredits key → 积分已用尽
        items.push({ kind: 'credits_exhausted', model, reset_at: info.rate_limit_reset_at })
      } else if (allowOverages && !hasActiveAICredits) {
        // 普通模型限流 + overages 启用 + 积分可用 → 正在走积分
        items.push({ kind: 'credits_active', model, reset_at: info.rate_limit_reset_at })
      } else {
        // 普通模型限流
        items.push({ kind: 'rate_limit', model, reset_at: info.rate_limit_reset_at })
      }
    }

    return items
  })

  const formatScopeName = (scope: string): string => {
    const aliases: Record<string, string> = {
      // Claude 系列
      'claude-fable-5-2': 'CFable52',
      'claude-mythos-5-2': 'CMythos52',
      'claude-fable-5-1': 'CFable51',
      'claude-fable-5': 'CFable5',
      'claude-opus-4-6': 'COpus46',
      'claude-opus-4-6-thinking': 'COpus46T',
      'claude-opus-4-7': 'COpus47',
      'claude-opus-4-8': 'COpus48',
      'claude-opus-5': 'COpus5',
      'claude-sonnet-4-6': 'CSon46',
      'claude-sonnet-4-5': 'CSon45',
      'claude-sonnet-4-5-thinking': 'CSon45T',
      'claude-sonnet-5': 'CSon5',
      // 其他
      'gpt-oss-120b-medium': 'GPT120',
      tab_flash_lite_preview: 'TabFL',
      // 旧版 scope 别名（兼容）
      claude: 'Claude',
      claude_sonnet: 'CSon',
      claude_opus: 'COpus',
      claude_haiku: 'CHaiku',
    }
    return aliases[scope] || scope
  }

  // Computed: is overloaded (529)
  const isOverloaded = computed(() => {
    if (!props.account.overload_until) return false
    return new Date(props.account.overload_until) > new Date()
  })

  // Computed: is temp unschedulable
  const isTempUnschedulable = computed(() => {
    if (!props.account.temp_unschedulable_until) return false
    return new Date(props.account.temp_unschedulable_until) > new Date()
  })

  // Computed: has error status
  const hasError = computed(() => {
    return props.account.status === 'error'
  })

  const isQuotaExceeded = computed(() => {
    const exceeded = (used?: number | null, limit?: number | null) =>
      typeof limit === 'number' && limit > 0 && typeof used === 'number' && used >= limit
    return (
      exceeded(props.account.quota_used, props.account.quota_limit) ||
      exceeded(props.account.quota_daily_used, props.account.quota_daily_limit) ||
      exceeded(props.account.quota_weekly_used, props.account.quota_weekly_limit)
    )
  })

  // Computed: countdown text for rate limit (429)
  const rateLimitCountdown = computed(() => {
    return formatCountdown(props.account.rate_limit_reset_at)
  })

  const rateLimitResumeText = computed(() => {
    if (!rateLimitCountdown.value) return ''
    return t('admin.accounts.status.rateLimitedAutoResume', { time: rateLimitCountdown.value })
  })

  // Computed: countdown text for overload (529)
  const overloadCountdown = computed(() => {
    return formatCountdownWithSuffix(props.account.overload_until)
  })

  const tempUnschedRecoveryText = computed(() => {
    if (!isTempUnschedulable.value || !props.account.temp_unschedulable_until) return ''
    return t('admin.accounts.status.tempUnschedulableUntil', {
      time: formatDateTime(props.account.temp_unschedulable_until),
    })
  })

  // Computed: status badge variant
  const statusVariant = computed<'destructive' | 'warning' | 'secondary' | 'success'>(() => {
    if (hasError.value) {
      return 'destructive'
    }
    if (isTempUnschedulable.value) {
      return 'warning'
    }
    if (props.account.status !== 'active') {
      return props.account.status === 'error' ? 'destructive' : 'secondary'
    }
    if (isQuotaExceeded.value) {
      return 'warning'
    }
    if (!props.account.schedulable) {
      return 'secondary'
    }
    return 'success'
  })

  // Computed: status text
  const statusText = computed(() => {
    if (hasError.value) {
      return t('admin.accounts.status.error')
    }
    if (isTempUnschedulable.value) {
      return t('admin.accounts.status.tempUnschedulable')
    }
    if (props.account.status !== 'active') {
      return t(`admin.accounts.status.${props.account.status}`)
    }
    if (isQuotaExceeded.value) {
      return t('admin.accounts.status.quotaExceeded')
    }
    if (!props.account.schedulable) {
      return t('admin.accounts.status.paused')
    }
    return t(`admin.accounts.status.${props.account.status}`)
  })

  const handleTempUnschedClick = () => {
    if (!isTempUnschedulable.value) return
    emit('show-temp-unsched', props.account)
  }

  const $ = ui.bindings({
    t,
    rateLimitResumeText,
    isRateLimited,
    overloadCountdown,
    isOverloaded,
    statusVariant,
    handleTempUnschedClick,
    statusText,
    tempUnschedRecoveryText,
    isTempUnschedulable,
    hasError,
    formatDateTime,
    activeModelStatuses,
    formatCountdown,
    formatScopeName,
    formatDateTimeToMinute,
    formatTime,
  })
  const compactStatus = () => {
    const variant = $.isRateLimited ? 'warning' : $.isOverloaded ? 'destructive' : $.statusVariant
    const label = $.isRateLimited ? t('admin.accounts.status.rateLimited')
      : $.isOverloaded ? t('admin.accounts.status.overloaded') : $.statusText
    return (
      <span className={'account-list__status account-list__status--' + variant}>
        <span aria-hidden="true" className="size-1.5 rounded-full bg-current" />
        {label}
      </span>
    )
  }

  const cooldownStatus = (state: NonNullable<Account['fingerprint_cooldown']>) => {
    const reason = t(state.reason === 'timeout' ? 'admin.accounts.monitor.timeout' : 'admin.accounts.monitor.mismatch')
    const next = state.retesting ? t('admin.accounts.monitor.retesting')
      : Date.parse(state.until) <= Date.now() ? t('admin.accounts.monitor.awaitingRetest')
      : t('admin.accounts.monitor.retestAt', { time: formatDateValue(state.until, 'MM-DD HH:mm') })
    return (
      <div className="flex flex-col items-start gap-1 whitespace-nowrap" title={t('admin.accounts.monitor.testsPaused')}>
        <LiquidBadge size="sm" variant="warning">{t('admin.accounts.monitor.cooldown')} · {reason}</LiquidBadge>
        <time dateTime={state.until} className="text-xs text-muted-foreground tabular-nums">{next}</time>
      </div>
    )
  }

  return () => props.account.fingerprint_cooldown ? cooldownStatus(props.account.fingerprint_cooldown)
    : props.compact && !$.isTempUnschedulable && !$.activeModelStatuses.length ? compactStatus() : (
    <div className="components-account-account-status-indicator__panel">
      {$.isRateLimited ? (
        <div className="components-account-account-status-indicator__panel-2">
          {
            <LiquidBadge size="sm" variant="warning" className="components-account-account-status-indicator__text">
              {ui.text($.t('admin.accounts.status.rateLimited'))}
            </LiquidBadge>
          }
          {
            <span className="components-account-account-status-indicator__text-2">
              {ui.text($.rateLimitResumeText)}
            </span>
          }
        </div>
      ) : $.isOverloaded ? (
        <div className="components-account-account-status-indicator__panel-2">
          {
            <LiquidBadge size="sm" variant="destructive" className="components-account-account-status-indicator__text">
              {ui.text($.t('admin.accounts.status.overloaded'))}
            </LiquidBadge>
          }
          {
            <span className="components-account-account-status-indicator__text-2">
              {ui.text($.overloadCountdown)}
            </span>
          }
        </div>
      ) : $.isTempUnschedulable ? (
        <div className="components-account-account-status-indicator__panel-2">
          {
            <LiquidBadge
              size="sm"
              variant={$.statusVariant}
              className="components-account-account-status-indicator__text components-account-account-status-indicator__action cursor-pointer"
              render={
                <button
                  type="button"
                  title={$.t('admin.accounts.status.viewTempUnschedDetails')}
                  onClick={$.handleTempUnschedClick}
                />
              }
            >
              {ui.text($.statusText)}
            </LiquidBadge>
          }
          {
            <span className="components-account-account-status-indicator__text-3">
              {ui.text($.tempUnschedRecoveryText)}
            </span>
          }
        </div>
      ) : (
        <LiquidBadge
          size="sm"
          variant={$.statusVariant}
          className="components-account-account-status-indicator__text"
        >
          {ui.text($.statusText)}
        </LiquidBadge>
      )}
      {$.hasError && ctx.props.account.error_message ? (
        <div className="components-account-account-status-indicator__panel-3">
          {
            <HelpTooltip
              {...ui.props({
                widthClass: 'w-72',
                slots: {
                  trigger: () => (
                    <svg
                      {...ui.dom({
                        className: 'components-account-account-status-indicator__icon',
                        fill: 'none',
                        viewBox: '0 0 24 24',
                        stroke: 'currentColor',
                        strokeWidth: '2',
                      })}
                    >
                      {
                        <path
                          strokeLinecap="round"
                          strokeLinejoin="round"
                          d="M9.879 7.519c1.171-1.025 3.071-1.025 4.242 0 1.172 1.025 1.172 2.687 0 3.712-.203.179-.43.326-.67.442-.745.361-1.45.999-1.45 1.827v.75M21 12a9 9 0 11-18 0 9 9 0 0118 0zm-9 5.25h.008v.008H12v-.008z"
                        />
                      }
                    </svg>
                  ),
                },
              })}
            >
              {
                <div className="components-account-account-status-indicator__panel-5">
                  {ui.text(ctx.props.account.error_message)}
                </div>
              }
            </HelpTooltip>
          }
        </div>
      ) : null}
      {$.isRateLimited ? (
        <div className="components-account-account-status-indicator__panel-7">
          {
            <span className="components-account-account-status-indicator__text-4">
              {<Icon {...ui.props({ name: 'exclamationTriangle', size: 'xs', strokeWidth: 2 })} />}
              {' 429 '}
            </span>
          }
          {
            <div className="components-account-account-status-indicator__panel-8">
              {ui.text(
                $.t('admin.accounts.status.rateLimitedUntil', {
                  time: $.formatDateTime(ctx.props.account.rate_limit_reset_at),
                }),
              )}{' '}
              {<div className="components-account-account-status-indicator__panel-9" />}
            </div>
          }
        </div>
      ) : null}
      {$.activeModelStatuses.length > 0 ? (
        <div
          {...ui.dom({
            className: [
              $.activeModelStatuses.length <= 4
                ? 'components-account-account-status-indicator__panel-12'
                : $.activeModelStatuses.length <= 8
                  ? 'components-account-account-status-indicator__panel-13'
                  : 'components-account-account-status-indicator__panel-14',
            ],
          })}
        >
          {ui.list($.activeModelStatuses, (item) => (
            <div
              key={`${item.kind}-${item.model}`}
              className="components-account-account-status-indicator__panel-10"
            >
              {item.kind === 'credits_exhausted' ? (
                <span className="components-account-account-status-indicator__text-5">
                  {<Icon {...ui.props({ name: 'exclamationTriangle', size: 'xs', strokeWidth: 2 })} />}{' '}
                  {ui.text($.t('admin.accounts.status.creditsExhausted'))}{' '}
                  {
                    <span className="components-account-account-status-indicator__text-6">
                      {ui.text($.formatCountdown(item.reset_at))}
                    </span>
                  }
                </span>
              ) : item.kind === 'credits_active' ? (
                <span className="components-account-account-status-indicator__text-4">
                  {<span>{'⚡'}</span>} {ui.text($.formatScopeName(item.model))}{' '}
                  {
                    <span className="components-account-account-status-indicator__text-6">
                      {ui.text($.formatCountdown(item.reset_at))}
                    </span>
                  }
                </span>
              ) : (
                <span className="components-account-account-status-indicator__text-7">
                  {<Icon {...ui.props({ name: 'exclamationTriangle', size: 'xs', strokeWidth: 2 })} />}{' '}
                  {ui.text($.formatScopeName(item.model))}{' '}
                  {
                    <span className="components-account-account-status-indicator__text-6">
                      {ui.text($.formatCountdown(item.reset_at))}
                    </span>
                  }
                </span>
              )}
              {
                <div className="components-account-account-status-indicator__panel-11">
                  {ui.text(
                    item.kind === 'credits_exhausted'
                      ? $.t('admin.accounts.status.creditsExhaustedUntil', {
                          time: $.formatDateTimeToMinute(item.reset_at),
                        })
                      : item.kind === 'credits_active'
                        ? $.t('admin.accounts.status.modelCreditOveragesUntil', {
                            model: $.formatScopeName(item.model),
                            time: $.formatDateTimeToMinute(item.reset_at),
                          })
                        : $.t('admin.accounts.status.modelRateLimitedUntil', {
                            model: $.formatScopeName(item.model),
                            time: $.formatDateTimeToMinute(item.reset_at),
                          }),
                  )}{' '}
                  {<div className="components-account-account-status-indicator__panel-9" />}
                </div>
              }
            </div>
          ))}
        </div>
      ) : null}
      {$.isOverloaded ? (
        <div className="components-account-account-status-indicator__panel-7">
          {
            <span className="components-account-account-status-indicator__text-5">
              {<Icon {...ui.props({ name: 'exclamationTriangle', size: 'xs', strokeWidth: 2 })} />}
              {' 529 '}
            </span>
          }
          {
            <div className="components-account-account-status-indicator__panel-8">
              {ui.text(
                $.t('admin.accounts.status.overloadedUntil', {
                  time: $.formatTime(ctx.props.account.overload_until),
                }),
              )}{' '}
              {<div className="components-account-account-status-indicator__panel-9" />}
            </div>
          }
        </div>
      ) : null}
    </div>
  )
})

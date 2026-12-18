import { LiquidButton } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import HelpTooltip from '@/components/common/HelpTooltip'
import Icon from '@/components/icons/Icon'
import type { UserLevelDashboard } from '@/api/userLevel'
import { formatPoints } from '@/utils/format'
import { formatMultiplier } from '@/utils/formatters'
import './UserDashboardLevel.css'

import * as ui from '@/ui/view'

export default ui.view('UserDashboardLevel', ['profile', 'loading'], [], ['loading'], (ctx) => {
  const props = ctx.inputs<{
    profile: UserLevelDashboard | null
    loading: boolean
  }>()

  const { t } = useI18n()

  const showFullDialog = ref(false)

  type TierStatus = 'achieved' | 'inProgress' | 'locked'

  type TierView = {
    key: string
    ruleName: string
    id: string
    name: string
    threshold: number
    status: TierStatus
    progress: number
  }

  const primaryRule = computed(() => {
    const rules = props.profile?.rules ?? []
    return (
      rules.slice().sort((a, b) => {
        if (a.window_days === 7 && b.window_days !== 7) return -1
        if (b.window_days === 7 && a.window_days !== 7) return 1
        if (a.enabled !== b.enabled) return a.enabled ? -1 : 1
        return a.rule_name.localeCompare(b.rule_name)
      })[0] ?? null
    )
  })

  const currentTierLabel = computed(() => {
    const rule = primaryRule.value
    if (!rule) return t('dashboard.level.unconfigured')
    return rule.current_tier_name || t('dashboard.level.unconfigured')
  })

  const currentLevelMultiplier = computed(
    () => props.profile?.user_level_multiplier ?? primaryRule.value?.default_multiplier ?? 1,
  )

  const sortedPrimaryTiers = computed(() =>
    (primaryRule.value?.tiers ?? []).slice().sort((a, b) => a.sort_order - b.sort_order),
  )

  const nextTier = computed(() => {
    const rule = primaryRule.value
    if (!rule) return null
    const currentOrder = rule.current_tier_order
    const tier = sortedPrimaryTiers.value.find((item) => item.sort_order > currentOrder)
    if (!tier) return null
    return {
      name: tier.name,
      minSpend: tier.min_spend,
      remaining: Math.max(0, tier.min_spend - Math.max(0, rule.spend)),
      multiplier: tier.default_multiplier ?? null,
    }
  })

  // 弹窗内的完整阶梯:每级门槛、状态与到达该级的进度
  const ladder = computed(() => {
    const p = props.profile
    if (!p) return []
    return p.rules.flatMap((rule) => {
      const tiers = (rule.tiers ?? []).slice().sort((a, b) => a.sort_order - b.sort_order)
      const spend = Math.max(0, rule.spend)
      return tiers.map((tier, index) => {
        const previous = tiers[index - 1]?.min_spend ?? 0
        const reached = tier.sort_order <= rule.current_tier_order
        const isNext = !reached && tier.sort_order === rule.current_tier_order + 1
        const span = tier.min_spend - previous
        const progress = reached
          ? 100
          : isNext && span > 0
            ? Math.min(100, Math.max(0, ((spend - previous) / span) * 100))
            : 0
        return {
          key: `${rule.rule_id}:${tier.id}`,
          ruleName: rule.rule_name,
          id: tier.id,
          name: tier.name,
          threshold: tier.min_spend,
          status: reached ? 'achieved' : isNext ? 'inProgress' : 'locked',
          progress,
        } satisfies TierView
      })
    })
  })

  const progress = computed(() => {
    const rule = primaryRule.value
    const next = nextTier.value
    if (!rule || !next) return 100
    const current = rule.min_spend
    const span = next.minSpend - current
    return span > 0 ? Math.min(100, Math.max(0, ((rule.spend - current) / span) * 100)) : 0
  })

  const $ = ui.bindings({
    t,
    currentTierLabel,
    showFullDialog,
    progress,
    primaryRule,
    formatPoints,
    nextTier,
    formatMultiplier,
    currentLevelMultiplier,
    ladder,
  })
  return () => (
    <section
      {...ui.dom({
        'data-s-43d22a8fe': '',
        className: 'dashboard-level card',
        'aria-label': $.t('dashboard.level.title'),
      })}
    >
      {
        <header data-s-43d22a8fe="" className="dashboard-level__header">
          {
            <div data-s-43d22a8fe="" className="dashboard-level__title-group">
              {
                <span data-s-43d22a8fe="" className="dashboard-level__icon">
                  {<Icon {...ui.props({ 'data-s-43d22a8fe': '', name: 'chart', size: 'md' })} />}
                </span>
              }
              {
                <div data-s-43d22a8fe="">
                  {
                    <h2 data-s-43d22a8fe="" className="dashboard-level__title">
                      {ui.text($.t('dashboard.level.title'))}
                    </h2>
                  }
                  {
                    <p data-s-43d22a8fe="" className="dashboard-level__description">
                      {ui.text($.t('dashboard.level.description'))}
                    </p>
                  }
                </div>
              }
            </div>
          }
          {
            <div data-s-43d22a8fe="" className="dashboard-level__header-actions">
              {ctx.props.profile ? (
                <span data-s-43d22a8fe="" className="dashboard-level__badge">
                  {ui.text(
                    ctx.props.profile.configured ? $.currentTierLabel : $.t('dashboard.level.unconfigured'),
                  )}
                </span>
              ) : null}
              {ctx.props.profile ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-43d22a8fe': '',
                    variant: 'ghost',
                    type: 'button',
                    className: 'dashboard-level__view-full',
                    onClick: () => {
                      $.showFullDialog = true
                    },
                  })}
                >
                  {ui.text($.t('dashboard.level.viewFull'))}
                </LiquidButton>
              ) : null}
            </div>
          }
        </header>
      }
      {ctx.props.loading ? (
        <LoadingState
          {...ui.props({
            'data-s-43d22a8fe': '',
            variant: 'section',
            size: 'md',
            className: 'dashboard-level__state',
          })}
        />
      ) : ctx.props.profile && ctx.props.profile.configured && $.primaryRule ? (
        <div data-s-43d22a8fe="" className="dashboard-level__body">
          {
            <div
              {...ui.dom({
                'data-s-43d22a8fe': '',
                className: 'dashboard-level__progress',
                'aria-hidden': false,
              })}
            >
              {
                <div data-s-43d22a8fe="" className="dashboard-level__progress-track">
                  {
                    <span
                      {...ui.dom({
                        'data-s-43d22a8fe': '',
                        className: 'dashboard-level__progress-fill',
                        style: {
                          width: `${$.progress}%`,
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-43d22a8fe="" className="dashboard-level__progress-labels">
                  {
                    <span data-s-43d22a8fe="">
                      {ui.text($.primaryRule.rule_name)}
                      {' / '}
                      {ui.text($.currentTierLabel)}
                      {' · '}
                      {ui.text($.formatPoints($.primaryRule.spend))}
                    </span>
                  }
                  {$.nextTier ? (
                    <span data-s-43d22a8fe="">
                      {ui.text($.primaryRule.rule_name)}
                      {' / '}
                      {ui.text($.nextTier.name)}
                      {' · ≥ '}
                      {ui.text($.formatPoints($.nextTier.minSpend))}
                    </span>
                  ) : (
                    <span data-s-43d22a8fe="">{ui.text($.t('dashboard.level.maxLevel'))}</span>
                  )}
                </div>
              }
            </div>
          }
          {
            <p data-s-43d22a8fe="" className="dashboard-level__caption">
              {$.nextTier
                ? ui.text(
                    $.t('dashboard.level.toNext', {
                      level: $.nextTier.name,
                      amount: $.formatPoints($.nextTier.remaining),
                    }),
                  )
                : ui.text($.t('dashboard.level.maxLevel'))}
            </p>
          }
          {
            <HelpTooltip
              {...ui.props({
                'data-s-43d22a8fe': '',
                className: 'dashboard-level__current-rate',
                content: $.t('dashboard.level.multiplierFormula'),
                slots: {
                  trigger: () => (
                    <>
                      {
                        <span data-s-43d22a8fe="" className="dashboard-level__label">
                          {ui.text($.t('dashboard.level.currentMultiplier'))}
                        </span>
                      }
                      {
                        <strong data-s-43d22a8fe="" className="dashboard-level__current-rate-value">
                          {'×'}
                          {ui.text($.formatMultiplier($.currentLevelMultiplier))}
                        </strong>
                      }
                    </>
                  ),
                },
              })}
            />
          }
        </div>
      ) : (
        <div data-s-43d22a8fe="" className="dashboard-level__state dashboard-level__muted">
          {ui.text(
            ctx.props.profile?.configured
              ? $.t('dashboard.level.unavailable')
              : $.t('dashboard.level.unconfigured'),
          )}
        </div>
      )}
      {
        <BaseDialog
          {...ui.props({
            'data-s-43d22a8fe': '',
            show: $.showFullDialog,
            title: $.t('dashboard.level.fullTitle'),
            width: 'normal',
            onClose: () => {
              $.showFullDialog = false
            },
          })}
        >
          {ctx.props.profile ? (
            <div data-s-43d22a8fe="" className="dashboard-level__full">
              {
                <div data-s-43d22a8fe="" className="dashboard-level__summary">
                  {
                    <div data-s-43d22a8fe="">
                      {
                        <span data-s-43d22a8fe="" className="dashboard-level__label">
                          {ui.text($.t('dashboard.level.current'))}
                        </span>
                      }
                      {
                        <strong data-s-43d22a8fe="" className="dashboard-level__level">
                          {ui.text(
                            ctx.props.profile.configured
                              ? $.currentTierLabel
                              : $.t('dashboard.level.unconfigured'),
                          )}
                        </strong>
                      }
                    </div>
                  }
                  {
                    <div data-s-43d22a8fe="">
                      {
                        <span data-s-43d22a8fe="" className="dashboard-level__label">
                          {ui.text($.t('dashboard.level.spend7d'))}
                        </span>
                      }
                      {
                        <strong data-s-43d22a8fe="" className="dashboard-level__value">
                          {ui.text($.formatPoints(ctx.props.profile.usage_7d))}
                        </strong>
                      }
                    </div>
                  }
                  {
                    <div data-s-43d22a8fe="">
                      {
                        <span data-s-43d22a8fe="" className="dashboard-level__label">
                          {ui.text($.t('dashboard.level.userMultiplier'))}
                        </span>
                      }
                      {ctx.props.profile.configured ? (
                        <strong data-s-43d22a8fe="" className="dashboard-level__value">
                          {'×'}
                          {ui.text($.formatMultiplier($.currentLevelMultiplier))}
                        </strong>
                      ) : (
                        <strong data-s-43d22a8fe="" className="dashboard-level__value dashboard-level__muted">
                          {'—'}
                        </strong>
                      )}
                    </div>
                  }
                  {$.nextTier && $.nextTier.multiplier != null ? (
                    <div data-s-43d22a8fe="">
                      {
                        <span data-s-43d22a8fe="" className="dashboard-level__label">
                          {ui.text(
                            $.t('dashboard.level.nextMultiplier', {
                              level: $.nextTier.name,
                            }),
                          )}
                        </span>
                      }
                      {
                        <strong data-s-43d22a8fe="" className="dashboard-level__value">
                          {'×'}
                          {ui.text($.formatMultiplier($.nextTier.multiplier))}
                        </strong>
                      }
                    </div>
                  ) : null}
                </div>
              }
              {
                <div data-s-43d22a8fe="" className="dashboard-level__ladder">
                  {
                    <h4 data-s-43d22a8fe="" className="dashboard-level__ladder-title">
                      {ui.text($.t('dashboard.level.ladder'))}
                    </h4>
                  }
                  {ui.list($.ladder, (tier) => (
                    <div key={tier.key} data-s-43d22a8fe="" className="dashboard-level__tier">
                      {
                        <div data-s-43d22a8fe="" className="dashboard-level__tier-head">
                          {
                            <span data-s-43d22a8fe="" className="dashboard-level__tier-name">
                              {ui.text(tier.ruleName)}
                              {' / '}
                              {ui.text(tier.name)}
                            </span>
                          }
                          {
                            <span data-s-43d22a8fe="" className="dashboard-level__tier-threshold">
                              {'≥ '}
                              {ui.text($.formatPoints(tier.threshold))}
                            </span>
                          }
                          {
                            <span
                              {...ui.dom({
                                'data-s-43d22a8fe': '',
                                className: [
                                  'dashboard-level__tier-status',
                                  `dashboard-level__tier-status--${tier.status}`,
                                ],
                              })}
                            >
                              {ui.text($.t(`dashboard.level.${tier.status}`))}
                            </span>
                          }
                        </div>
                      }
                      {
                        <div data-s-43d22a8fe="" className="dashboard-level__progress-track">
                          {
                            <span
                              {...ui.dom({
                                'data-s-43d22a8fe': '',
                                className: 'dashboard-level__progress-fill',
                                style: {
                                  width: `${tier.progress}%`,
                                },
                              })}
                            />
                          }
                        </div>
                      }
                    </div>
                  ))}
                </div>
              }
            </div>
          ) : null}
        </BaseDialog>
      }
    </section>
  )
})

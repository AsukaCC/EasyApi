import { LiquidButton, LiquidInput } from '@/components/liquid'
import FeatureClosed from '@/components/common/FeatureClosed'
import { useAdminSettingsStore } from '@/stores/adminSettings'
import LoadingState from '@/components/common/LoadingState'
import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import userAPI from '@/api/user'
import type { UserAffiliateDetail } from '@/types'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { useClipboard } from '@/composables/useClipboard'
import { formatDateTime, formatPoints } from '@/utils/format'
import { extractApiErrorMessage } from '@/utils/apiError'
import './AffiliateView.css'

import * as ui from '@/ui/view'

export default ui.view('AffiliateView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const authStore = useAuthStore()
  const { copyToClipboard } = useClipboard()

  const adminSettings = useAdminSettingsStore()
  const closed = ref(false)
  const loading = ref(true)
  const transferring = ref(false)
  const regenerating = ref(false)
  const binding = ref(false)
  const inviteCode = ref('')
  const showBindConfirm = ref(false)
  const showRegenerateConfirm = ref(false)
  const detail = ref<UserAffiliateDetail | null>(null)

  const canSubmitInviteCode = computed(() => {
    const length = inviteCode.value.trim().length
    return length >= 4 && length <= 32
  })

  const inviteLink = computed(() => {
    if (!detail.value) return ''
    if (typeof window === 'undefined') return `/register?aff=${encodeURIComponent(detail.value.aff_code)}`
    return `${window.location.origin}/register?aff=${encodeURIComponent(detail.value.aff_code)}`
  })

  // Rebate rate is a percentage in the range [0, 100]; backend already clamps it.
  // We trim trailing zeros (e.g. 20.00 → "20", 12.50 → "12.5") for a cleaner UI.
  const formattedRebateRate = computed(() => {
    const v = detail.value?.effective_rebate_rate_percent ?? 0
    const rounded = Math.round(v * 100) / 100
    return Number.isInteger(rounded) ? String(rounded) : rounded.toString()
  })

  function formatCount(value: number): string {
    return value.toLocaleString()
  }

  function normalizeInviteCode(event: Event): void {
    inviteCode.value = (event.target as HTMLInputElement).value.toUpperCase()
  }

  function openBindConfirm(): void {
    if (!canSubmitInviteCode.value || binding.value) return
    showBindConfirm.value = true
  }

  async function bindInviteCode(): Promise<void> {
    if (!canSubmitInviteCode.value || binding.value) return
    showBindConfirm.value = false
    binding.value = true
    try {
      const response = await userAPI.bindAffiliateCode(inviteCode.value)
      detail.value = response.detail
      inviteCode.value = ''
      const reward = response.binding.invitee_reward
      appStore.showSuccess(
        reward.applied
          ? t('affiliate.binding.successWithReward', {
              points: formatPoints(reward.points),
              expiresAt: reward.expires_at ? formatDateTime(reward.expires_at) : '-',
            })
          : t('affiliate.binding.success'),
      )
      await authStore.refreshUser().catch(() => undefined)
    } catch (error) {
      appStore.showError(
        extractApiErrorMessage(error, t('affiliate.binding.failed'), {
          AFFILIATE_CODE_INVALID: t('affiliate.binding.errors.invalid'),
          AFFILIATE_ALREADY_BOUND: t('affiliate.binding.errors.alreadyBound'),
          AFFILIATE_INVITE_CYCLE: t('affiliate.binding.errors.cycle'),
          AFFILIATE_INVITER_UNAVAILABLE: t('affiliate.binding.errors.unavailable'),
          FEATURE_DISABLED: t('affiliate.binding.errors.disabled'),
        }),
      )
    } finally {
      binding.value = false
    }
  }

  async function loadAffiliateDetail(silent = false): Promise<void> {
    if (!silent) {
      loading.value = true
    }
    try {
      detail.value = await userAPI.getAffiliateDetail()
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('affiliate.loadFailed')))
    } finally {
      if (!silent) {
        loading.value = false
      }
    }
  }

  async function copyCode(): Promise<void> {
    if (!detail.value?.aff_code) return
    await copyToClipboard(detail.value.aff_code, t('affiliate.codeCopied'))
  }

  async function copyInviteLink(): Promise<void> {
    if (!inviteLink.value) return
    await copyToClipboard(inviteLink.value, t('affiliate.linkCopied'))
  }

  async function regenerateCode(): Promise<void> {
    if (!detail.value || regenerating.value || detail.value.code_regeneration_remaining <= 0) return
    showRegenerateConfirm.value = false
    regenerating.value = true
    try {
      const result = await userAPI.regenerateAffiliateCode()
      detail.value.aff_code = result.aff_code
      detail.value.code_regeneration_limit = result.limit
      detail.value.code_regeneration_used = result.used
      detail.value.code_regeneration_remaining = result.remaining
      detail.value.code_regeneration_reset_at = result.reset_at
      appStore.showSuccess(t('affiliate.regenerate.success'))
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('affiliate.regenerate.failed')))
      await loadAffiliateDetail(true)
    } finally {
      regenerating.value = false
    }
  }

  async function transferQuota(): Promise<void> {
    if (!detail.value || detail.value.aff_quota <= 0 || transferring.value) return
    transferring.value = true
    try {
      const resp = await userAPI.transferAffiliateQuota()
      appStore.showSuccess(t('affiliate.transfer.success', { amount: formatPoints(resp.transferred_quota) }))
      await Promise.all([loadAffiliateDetail(true), authStore.refreshUser().catch(() => undefined)])
    } catch (error) {
      appStore.showError(extractApiErrorMessage(error, t('affiliate.transferFailed')))
    } finally {
      transferring.value = false
    }
  }

  onMounted(async () => {
    if (authStore.isAdmin) {
      await adminSettings.fetch()
      closed.value = adminSettings.loaded && !adminSettings.affiliateEnabled
    } else {
      const settings = await appStore.fetchPublicSettings()
      closed.value = settings?.affiliate_enabled === false
    }
    if (closed.value) {
      loading.value = false
      return
    }
    await loadAffiliateDetail()
  })

  const $ = ui.bindings({
    closed,
    loading,
    t,
    binding,
    normalizeInviteCode,
    openBindConfirm,
    inviteCode,
    canSubmitInviteCode,
    detail,
    formatPoints,
    formattedRebateRate,
    formatCount,
    copyCode,
    regenerating,
    showRegenerateConfirm,
    formatDateTime,
    inviteLink,
    copyInviteLink,
    transferring,
    transferQuota,
    showBindConfirm,
    bindInviteCode,
    regenerateCode,
  })
  return () => (
    <AppLayout {...ui.props({ 'data-s-e66f84f34': '' })}>
      {
        <div data-s-e66f84f34="" className="page-stack">
          {$.closed ? (
            <FeatureClosed />
          ) : $.loading ? (
            <LoadingState {...ui.props({ 'data-s-e66f84f34': '', variant: 'page' })} />
          ) : $.detail ? (
            <>
              {$.detail.can_bind_inviter ? (
                <section data-s-e66f84f34="" className="affiliate-bind card card-body">
                  {
                    <div data-s-e66f84f34="" className="affiliate-bind__intro">
                      {
                        <div data-s-e66f84f34="">
                          {
                            <h3 data-s-e66f84f34="" className="affiliate-bind__title">
                              {ui.text($.t('affiliate.binding.title'))}
                            </h3>
                          }
                          {
                            <p data-s-e66f84f34="" className="affiliate-bind__description">
                              {ui.text($.t('affiliate.binding.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <span data-s-e66f84f34="" className="affiliate-bind__status">
                          {ui.text($.t('affiliate.binding.unbound'))}
                        </span>
                      }
                    </div>
                  }
                  {
                    <div data-s-e66f84f34="" className="affiliate-bind__form">
                      {
                        <label data-s-e66f84f34="" className="affiliate-bind__field">
                          {
                            <span data-s-e66f84f34="" className="input-label">
                              {ui.text($.t('affiliate.binding.label'))}
                            </span>
                          }
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-e66f84f34': '',
                                  className: 'input affiliate-bind__input',
                                  type: 'text',
                                  maxLength: '32',
                                  autoComplete: 'off',
                                  disabled: $.binding,
                                  placeholder: $.t('affiliate.binding.placeholder'),
                                  onInput: $.normalizeInviteCode,
                                  onKeyUp: ui.event(['enter'], $.openBindConfirm),
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.inviteCode,
                                  ($next: any) => {
                                    $.inviteCode = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                        </label>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-e66f84f34': '',
                            type: 'button',
                            className: 'affiliate-bind__action',
                            disabled: $.binding || !$.canSubmitInviteCode,
                            onClick: $.openBindConfirm,
                          })}
                        >
                          {
                            <Icon
                              {...ui.props({
                                'data-s-e66f84f34': '',
                                name: $.binding ? 'refresh' : 'link',
                                size: 'sm',
                                className: {
                                  'affiliate-bind__spinner': $.binding,
                                },
                              })}
                            />
                          }
                          {
                            <span data-s-e66f84f34="">
                              {ui.text(
                                $.binding
                                  ? $.t('affiliate.binding.binding')
                                  : $.t('affiliate.binding.action'),
                              )}
                            </span>
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {
                    <div data-s-e66f84f34="" className="affiliate-bind__notice">
                      {<Icon {...ui.props({ 'data-s-e66f84f34': '', name: 'infoCircle', size: 'sm' })} />}
                      {
                        <p data-s-e66f84f34="">
                          {ui.text(
                            $.detail.invitee_binding_reward_points > 0
                              ? $.t('affiliate.binding.reward', {
                                  points: $.formatPoints($.detail.invitee_binding_reward_points),
                                  days: $.detail.invitee_binding_reward_validity_days,
                                })
                              : $.t('affiliate.binding.noReward'),
                          )}{' '}
                          {ui.text($.t('affiliate.binding.locked'))}
                        </p>
                      }
                    </div>
                  }
                </section>
              ) : $.detail.inviter_id ? (
                <div data-s-e66f84f34="" className="affiliate-bound card-body card">
                  {<Icon {...ui.props({ 'data-s-e66f84f34': '', name: 'checkCircle', size: 'sm' })} />}
                  {<span data-s-e66f84f34="">{ui.text($.t('affiliate.binding.bound'))}</span>}
                </div>
              ) : null}
              {
                <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-4">
                  {
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-5 card">
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description">
                          {
                            <Icon
                              {...ui.props({
                                'data-s-e66f84f34': '',
                                name: 'sparkles',
                                size: 'sm',
                                className: 'views-user-affiliate-view__icon',
                              })}
                            />
                          }{' '}
                          {ui.text($.t('affiliate.stats.rebateRate'))}
                        </p>
                      }
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-2">
                          {ui.text($.formattedRebateRate)}
                          {
                            <span data-s-e66f84f34="" className="views-user-affiliate-view__text">
                              {'%'}
                            </span>
                          }
                        </p>
                      }
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-3">
                          {ui.text(
                            $.t(
                              $.detail.rebate_recipient === 'invitee'
                                ? 'affiliate.stats.rebateRateHintInvitee'
                                : 'affiliate.stats.rebateRateHintInviter',
                            ),
                          )}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-5 card">
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-4">
                          {ui.text($.t('affiliate.stats.invitedUsers'))}
                        </p>
                      }
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-5">
                          {ui.text($.formatCount($.detail.aff_count))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-5 card">
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-4">
                          {ui.text($.t('affiliate.stats.availableQuota'))}
                        </p>
                      }
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-6">
                          {ui.text($.formatPoints($.detail.aff_quota))}
                        </p>
                      }
                    </div>
                  }
                  {
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-5 card">
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-4">
                          {ui.text($.t('affiliate.stats.totalQuota'))}
                        </p>
                      }
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-5">
                          {ui.text($.formatPoints($.detail.aff_history_quota))}
                        </p>
                      }
                      {$.detail.aff_frozen_quota > 0 ? (
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-7">
                          {ui.text($.t('affiliate.stats.frozenQuota'))}
                          {': '}
                          {ui.text($.formatPoints($.detail.aff_frozen_quota))}
                        </p>
                      ) : null}
                    </div>
                  }
                </div>
              }
              {
                <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-6 card-body card">
                  {
                    <h3 data-s-e66f84f34="" className="views-user-affiliate-view__heading">
                      {ui.text($.t('affiliate.title'))}
                    </h3>
                  }
                  {
                    <p data-s-e66f84f34="" className="views-user-affiliate-view__description-8">
                      {ui.text($.t('affiliate.description'))}
                    </p>
                  }
                  {
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-7">
                      {
                        <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-8">
                          {
                            <p data-s-e66f84f34="" className="views-user-affiliate-view__description-9">
                              {ui.text($.t('affiliate.yourCode'))}
                            </p>
                          }
                          {
                            <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-9">
                              {
                                <code data-s-e66f84f34="" className="views-user-affiliate-view__code">
                                  {ui.text($.detail.aff_code)}
                                </code>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-e66f84f34': '',
                                    variant: 'outline',
                                    size: 'sm',
                                    className: 'views-user-affiliate-view__action',
                                    onClick: $.copyCode,
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-e66f84f34': '', name: 'copy', size: 'sm' })}
                                    />
                                  }
                                  {<span data-s-e66f84f34="">{ui.text($.t('affiliate.copyCode'))}</span>}
                                </LiquidButton>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-e66f84f34': '',
                                    variant: 'outline',
                                    size: 'sm',
                                    className: 'views-user-affiliate-view__action',
                                    disabled: $.regenerating || $.detail.code_regeneration_remaining <= 0,
                                    onClick: () => {
                                      $.showRegenerateConfirm = true
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-e66f84f34': '', name: 'refresh', size: 'sm' })}
                                    />
                                  }
                                  {
                                    <span data-s-e66f84f34="">
                                      {ui.text($.t('affiliate.regenerate.button'))}
                                    </span>
                                  }
                                </LiquidButton>
                              }
                            </div>
                          }
                          {
                            <p data-s-e66f84f34="" className="views-user-affiliate-view__description-3">
                              {ui.text(
                                $.t('affiliate.regenerate.remaining', {
                                  remaining: $.detail.code_regeneration_remaining,
                                  limit: $.detail.code_regeneration_limit,
                                  resetAt: $.formatDateTime($.detail.code_regeneration_reset_at),
                                }),
                              )}
                            </p>
                          }
                        </div>
                      }
                      {
                        <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-8">
                          {
                            <p data-s-e66f84f34="" className="views-user-affiliate-view__description-9">
                              {ui.text($.t('affiliate.inviteLink'))}
                            </p>
                          }
                          {
                            <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-9">
                              {
                                <code data-s-e66f84f34="" className="views-user-affiliate-view__code-2">
                                  {ui.text($.inviteLink)}
                                </code>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-e66f84f34': '',
                                    variant: 'outline',
                                    size: 'sm',
                                    className: 'views-user-affiliate-view__action',
                                    onClick: $.copyInviteLink,
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-e66f84f34': '', name: 'copy', size: 'sm' })}
                                    />
                                  }
                                  {<span data-s-e66f84f34="">{ui.text($.t('affiliate.copyLink'))}</span>}
                                </LiquidButton>
                              }
                            </div>
                          }
                        </div>
                      }
                    </div>
                  }
                  {
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-10">
                      {
                        <p data-s-e66f84f34="" className="views-user-affiliate-view__description-10">
                          {ui.text($.t('affiliate.tips.title'))}
                        </p>
                      }
                      {
                        <ul data-s-e66f84f34="" className="views-user-affiliate-view__list">
                          {
                            <li data-s-e66f84f34="">
                              {'1. '}
                              {ui.text($.t('affiliate.tips.line1'))}
                            </li>
                          }
                          {
                            <li data-s-e66f84f34="">
                              {'2. '}
                              {ui.text(
                                $.t(
                                  $.detail.rebate_recipient === 'invitee'
                                    ? 'affiliate.tips.line2Invitee'
                                    : 'affiliate.tips.line2Inviter',
                                  {
                                    rate: `${$.formattedRebateRate}%`,
                                  },
                                ),
                              )}
                            </li>
                          }
                          {
                            <li data-s-e66f84f34="">
                              {'3. '}
                              {ui.text($.t('affiliate.tips.line3'))}
                            </li>
                          }
                          {$.detail.aff_frozen_quota > 0 ? (
                            <li data-s-e66f84f34="">
                              {'4. '}
                              {ui.text($.t('affiliate.tips.line4'))}
                            </li>
                          ) : null}
                        </ul>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-6 card-body card">
                  {
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-11">
                      {
                        <div data-s-e66f84f34="">
                          {
                            <h3 data-s-e66f84f34="" className="views-user-affiliate-view__heading">
                              {ui.text($.t('affiliate.transfer.title'))}
                            </h3>
                          }
                          {
                            <p data-s-e66f84f34="" className="views-user-affiliate-view__description-8">
                              {ui.text($.t('affiliate.transfer.description'))}
                            </p>
                          }
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-e66f84f34': '',
                            className: '',
                            disabled: $.transferring || $.detail.aff_quota <= 0,
                            onClick: $.transferQuota,
                          })}
                        >
                          {$.transferring ? (
                            <Icon
                              {...ui.props({
                                'data-s-e66f84f34': '',
                                name: 'refresh',
                                size: 'sm',
                                className: 'views-user-affiliate-view__icon-2',
                              })}
                            />
                          ) : (
                            <Icon {...ui.props({ 'data-s-e66f84f34': '', name: 'sparkles', size: 'sm' })} />
                          )}
                          {
                            <span data-s-e66f84f34="">
                              {ui.text(
                                $.transferring
                                  ? $.t('affiliate.transfer.transferring')
                                  : $.t('affiliate.transfer.button'),
                              )}
                            </span>
                          }
                        </LiquidButton>
                      }
                    </div>
                  }
                  {$.detail.aff_quota <= 0 ? (
                    <p data-s-e66f84f34="" className="views-user-affiliate-view__element">
                      {ui.text($.t('affiliate.transfer.empty'))}
                    </p>
                  ) : null}
                </div>
              }
              {
                <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-6 card-body card">
                  {
                    <h3 data-s-e66f84f34="" className="views-user-affiliate-view__heading">
                      {ui.text($.t('affiliate.invitees.title'))}
                    </h3>
                  }
                  {$.detail.invitees.length === 0 ? (
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-12 card-body">
                      {ui.text($.t('affiliate.invitees.empty'))}
                    </div>
                  ) : (
                    <div data-s-e66f84f34="" className="views-user-affiliate-view__panel-13">
                      {
                        <table data-s-e66f84f34="" className="views-user-affiliate-view__table">
                          {
                            <thead data-s-e66f84f34="">
                              {
                                <tr data-s-e66f84f34="" className="views-user-affiliate-view__row">
                                  {
                                    <th data-s-e66f84f34="" className="views-user-affiliate-view__heading-2">
                                      {ui.text($.t('affiliate.invitees.columns.email'))}
                                    </th>
                                  }
                                  {
                                    <th data-s-e66f84f34="" className="views-user-affiliate-view__heading-2">
                                      {ui.text($.t('affiliate.invitees.columns.username'))}
                                    </th>
                                  }
                                  {
                                    <th data-s-e66f84f34="" className="views-user-affiliate-view__heading-3">
                                      {ui.text($.t('affiliate.invitees.columns.rebate'))}
                                    </th>
                                  }
                                  {
                                    <th data-s-e66f84f34="" className="views-user-affiliate-view__heading-2">
                                      {ui.text($.t('affiliate.invitees.columns.joinedAt'))}
                                    </th>
                                  }
                                </tr>
                              }
                            </thead>
                          }
                          {
                            <tbody data-s-e66f84f34="">
                              {ui.list($.detail.invitees, (item) => (
                                <tr
                                  key={item.user_id}
                                  data-s-e66f84f34=""
                                  className="views-user-affiliate-view__row-2"
                                >
                                  {
                                    <td data-s-e66f84f34="" className="views-user-affiliate-view__cell">
                                      {ui.text(item.email || '-')}
                                    </td>
                                  }
                                  {
                                    <td data-s-e66f84f34="" className="views-user-affiliate-view__cell-2">
                                      {ui.text(item.username || '-')}
                                    </td>
                                  }
                                  {
                                    <td data-s-e66f84f34="" className="views-user-affiliate-view__cell-3">
                                      {ui.text($.formatPoints(item.total_rebate))}
                                    </td>
                                  }
                                  {
                                    <td data-s-e66f84f34="" className="views-user-affiliate-view__cell-2">
                                      {ui.text($.formatDateTime(item.created_at) || '-')}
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
            </>
          ) : null}
        </div>
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-e66f84f34': '',
            show: $.showBindConfirm,
            title: $.t('affiliate.binding.confirmTitle'),
            message: $.t('affiliate.binding.confirmMessage', {
              code: $.inviteCode,
            }),
            confirmText: $.t('affiliate.binding.confirmButton'),
            onConfirm: $.bindInviteCode,
            onCancel: () => {
              $.showBindConfirm = false
            },
          })}
        />
      }
      {
        <ConfirmDialog
          {...ui.props({
            'data-s-e66f84f34': '',
            show: $.showRegenerateConfirm,
            title: $.t('affiliate.regenerate.confirmTitle'),
            message: $.t('affiliate.regenerate.confirmMessage', {
              remaining: $.detail?.code_regeneration_remaining ?? 0,
            }),
            confirmText: $.t('affiliate.regenerate.confirmButton'),
            danger: true,
            onConfirm: $.regenerateCode,
            onCancel: () => {
              $.showRegenerateConfirm = false
            },
          })}
        />
      }
    </AppLayout>
  )
})

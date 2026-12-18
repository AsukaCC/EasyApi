import { LiquidButton } from '@/components/liquid'
import { ref, reactive, watch, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { AdminUser, PlatformQuotaItem, PlatformQuotaPlatform, PlatformQuotaWindow } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import { formatPoints } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'UserPlatformQuotaModal',
  ['show', 'user'],
  ['onClose', 'onSuccess'],
  ['show'],
  (ctx) => {
    const props = ctx.inputs<{ show: boolean; user: AdminUser | null }>()
    const emit = ctx.emit

    const { t } = useI18n()
    const appStore = useAppStore()

    const PLATFORMS: PlatformQuotaPlatform[] = ['openai']

    interface QuotaRow {
      platform: PlatformQuotaPlatform
      daily_limit_points: number | null
      weekly_limit_points: number | null
      monthly_limit_points: number | null
      daily_usage_points: number
      weekly_usage_points: number
      monthly_usage_points: number
    }

    const hasActiveSubscription = computed(
      () => props.user?.subscriptions?.some((s) => s.status === 'active') ?? false,
    )

    const loading = ref(false)
    const submitting = ref(false)
    const resetting = reactive<Record<string, boolean>>({})
    const quotas = ref<QuotaRow[]>([])

    function emptyRow(p: PlatformQuotaPlatform): QuotaRow {
      return {
        platform: p,
        daily_limit_points: null,
        weekly_limit_points: null,
        monthly_limit_points: null,
        daily_usage_points: 0,
        weekly_usage_points: 0,
        monthly_usage_points: 0,
      }
    }

    function normalize(items: PlatformQuotaItem[]): QuotaRow[] {
      const byPlatform = new Map<PlatformQuotaPlatform, PlatformQuotaItem>()
      for (const it of items) byPlatform.set(it.platform, it)
      return PLATFORMS.map((p) => {
        const it = byPlatform.get(p)
        if (!it) return emptyRow(p)
        return {
          platform: p,
          daily_limit_points: it.daily_limit_points ?? it.daily_limit_usd ?? null,
          weekly_limit_points: it.weekly_limit_points ?? it.weekly_limit_usd ?? null,
          monthly_limit_points: it.monthly_limit_points ?? it.monthly_limit_usd ?? null,
          daily_usage_points: it.daily_usage_points ?? it.daily_usage_usd ?? 0,
          weekly_usage_points: it.weekly_usage_points ?? it.weekly_usage_usd ?? 0,
          monthly_usage_points: it.monthly_usage_points ?? it.monthly_usage_usd ?? 0,
        }
      })
    }

    function formatUsage(n: number): string {
      if (n == null || Number.isNaN(n)) return '-'
      return formatPoints(n)
    }

    async function load() {
      if (!props.user) return
      loading.value = true
      try {
        const data = await adminAPI.users.getPlatformQuotas(props.user.id)
        quotas.value = normalize(data.platform_quotas || [])
      } catch {
        appStore.showError(t('admin.users.platformQuota.loadFailed'))
        quotas.value = PLATFORMS.map(emptyRow)
      } finally {
        loading.value = false
      }
    }

    watch(
      () => props.show,
      (s) => {
        if (s && props.user) load()
      },
    )

    function onClearAll() {
      // 二次确认：一键清空全部平台的 daily/weekly/monthly 限额属于高风险批量操作，
      // 误点后所有平台变为"无限额"，且本地无 undo 机制（需要逐个手动重填或取消保存）。
      const confirmed = window.confirm(t('admin.users.platformQuota.clearAllConfirm'))
      if (!confirmed) return
      for (const row of quotas.value) {
        row.daily_limit_points = null
        row.weekly_limit_points = null
        row.monthly_limit_points = null
      }
    }

    async function onSave() {
      if (!props.user) return
      // 校验所有 input：v-model.number 在用户输入"0."等中间状态时会写回 NaN，
      // 之前的 normalizeLimit(NaN) 静默返回 null（"无限制"），把"有限额"配置悄悄改成"无限制"。
      // 这里在 save 前显式检测 NaN，提示用户修正后再提交。
      const invalid: string[] = []
      for (const row of quotas.value) {
        for (const win of ['daily', 'weekly', 'monthly'] as const) {
          const v = row[`${win}_limit_points` as const]
          if (typeof v === 'number' && Number.isNaN(v)) {
            invalid.push(`${row.platform}.${win}`)
          }
        }
      }
      if (invalid.length > 0) {
        appStore.showError(t('admin.users.platformQuota.invalidNumber', { fields: invalid.join(', ') }))
        return
      }

      submitting.value = true
      try {
        const payload = quotas.value.map((r) => ({
          platform: r.platform,
          daily_limit_points: normalizeLimit(r.daily_limit_points),
          weekly_limit_points: normalizeLimit(r.weekly_limit_points),
          monthly_limit_points: normalizeLimit(r.monthly_limit_points),
        }))
        await adminAPI.users.updatePlatformQuotas(props.user.id, payload)
        appStore.showSuccess(t('admin.users.platformQuota.updateSuccess'))
        emit('success')
        emit('close')
      } catch (e: any) {
        appStore.showError(e?.response?.data?.message || t('admin.users.platformQuota.updateFailed'))
      } finally {
        submitting.value = false
      }
    }

    // 仅在合法输入下返回数字：null/undefined/NaN/±Inf/负数 → null（视为"无限额"）。
    // 调用方负责在 NaN 路径上做单独的用户提示（见 onSave）。
    function normalizeLimit(v: number | null | undefined): number | null {
      if (v === null || v === undefined) return null
      if (typeof v === 'number' && Number.isFinite(v) && v >= 0) return v
      return null
    }

    async function onReset(platform: PlatformQuotaPlatform, quotaWindow: PlatformQuotaWindow) {
      if (!props.user) return
      const windowLabel = t(
        `admin.users.platformQuota.window${quotaWindow.charAt(0).toUpperCase() + quotaWindow.slice(1)}`,
      )
      const confirmed = window.confirm(
        t('admin.users.platformQuota.reset.confirm', { platform, window: windowLabel }),
      )
      if (!confirmed) return
      const key = `${platform}.${quotaWindow}`
      resetting[key] = true
      try {
        const data = await adminAPI.users.resetPlatformQuotaWindow(props.user.id, platform, quotaWindow)
        quotas.value = normalize(data.platform_quotas || [])
        appStore.showSuccess(t('admin.users.platformQuota.reset.success', { platform, window: windowLabel }))
      } catch (e: any) {
        appStore.showError(e?.response?.data?.message || t('admin.users.platformQuota.reset.failed'))
      } finally {
        resetting[key] = false
      }
    }

    const $ = ui.bindings({
      t,
      submitting,
      loading,
      onSave,
      hasActiveSubscription,
      quotas,
      resetting,
      onReset,
      formatUsage,
      onClearAll,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.t('admin.users.platformQuota.title'),
          width: 'wide',
          onClose: () => {
            ctx.emit('close')
          },
          slots: {
            footer: () => (
              <div className="components-admin-user-user-platform-quota-modal__panel-7">
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      onClick: () => {
                        ctx.emit('close')
                      },
                    })}
                  >
                    {ui.text($.t('admin.users.platformQuota.cancel'))}
                  </LiquidButton>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      type: 'button',
                      className: 'btn btn-primary',
                      disabled: $.submitting || $.loading,
                      onClick: $.onSave,
                    })}
                  >
                    {ui.text(
                      $.submitting
                        ? $.t('admin.users.platformQuota.saving')
                        : $.t('admin.users.platformQuota.save'),
                    )}
                  </LiquidButton>
                }
              </div>
            ),
          },
        })}
      >
        {ctx.props.user ? (
          <div className="components-admin-user-user-platform-quota-modal__panel">
            {$.hasActiveSubscription ? (
              <div className="components-admin-user-user-platform-quota-modal__panel-2">
                {ui.text($.t('admin.users.platformQuota.subscriptionWarning'))}
              </div>
            ) : null}
            {
              <p className="components-admin-user-user-platform-quota-modal__description">
                {ui.text(
                  $.t('admin.users.platformQuota.subtitle', {
                    email: ctx.props.user.email,
                  }),
                )}
              </p>
            }
            {$.loading ? (
              <div className="components-admin-user-user-platform-quota-modal__panel-3">
                {ui.text($.t('common.loading'))}
              </div>
            ) : (
              <div className="components-admin-user-user-platform-quota-modal__panel-4">
                {
                  <table className="components-admin-user-user-platform-quota-modal__table">
                    {
                      <thead>
                        {
                          <tr className="components-admin-user-user-platform-quota-modal__row">
                            {
                              <th className="components-admin-user-user-platform-quota-modal__heading">
                                {ui.text($.t('admin.users.platformQuota.columns.platform'))}
                              </th>
                            }
                            {
                              <th className="components-admin-user-user-platform-quota-modal__heading">
                                {ui.text($.t('admin.users.platformQuota.columns.daily'))}
                              </th>
                            }
                            {
                              <th className="components-admin-user-user-platform-quota-modal__heading">
                                {ui.text($.t('admin.users.platformQuota.columns.weekly'))}
                              </th>
                            }
                            {
                              <th className="components-admin-user-user-platform-quota-modal__heading">
                                {ui.text($.t('admin.users.platformQuota.columns.monthly'))}
                              </th>
                            }
                            {
                              <th className="components-admin-user-user-platform-quota-modal__heading">
                                {ui.text($.t('admin.users.platformQuota.columns.usage'))}
                              </th>
                            }
                          </tr>
                        }
                      </thead>
                    }
                    {
                      <tbody>
                        {ui.list($.quotas, (row) => (
                          <tr
                            key={row.platform}
                            className="components-admin-user-user-platform-quota-modal__row-2"
                          >
                            {
                              <td className="components-admin-user-user-platform-quota-modal__cell">
                                {ui.text(row.platform)}
                              </td>
                            }
                            {
                              <td className="components-admin-user-user-platform-quota-modal__cell-2">
                                {
                                  <div className="components-admin-user-user-platform-quota-modal__panel-5">
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'number',
                                            min: '0',
                                            step: '0.01',
                                            className:
                                              'components-admin-user-user-platform-quota-modal__field input',
                                            placeholder: $.t('admin.users.platformQuota.placeholder'),
                                          },
                                          ui.control(
                                            'input',
                                            'number',
                                            row.daily_limit_points,
                                            ($next: any) => {
                                              row.daily_limit_points = $next
                                            },
                                            ['number'],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          className:
                                            'components-admin-user-user-platform-quota-modal__action',
                                          disabled: !!$.resetting[`${row.platform}.daily`],
                                          title: $.t('admin.users.platformQuota.reset.button'),
                                          onClick: () => {
                                            $.onReset(row.platform, 'daily')
                                          },
                                        })}
                                      >
                                        {'↻'}
                                      </LiquidButton>
                                    }
                                  </div>
                                }
                              </td>
                            }
                            {
                              <td className="components-admin-user-user-platform-quota-modal__cell-2">
                                {
                                  <div className="components-admin-user-user-platform-quota-modal__panel-5">
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'number',
                                            min: '0',
                                            step: '0.01',
                                            className:
                                              'components-admin-user-user-platform-quota-modal__field input',
                                            placeholder: $.t('admin.users.platformQuota.placeholder'),
                                          },
                                          ui.control(
                                            'input',
                                            'number',
                                            row.weekly_limit_points,
                                            ($next: any) => {
                                              row.weekly_limit_points = $next
                                            },
                                            ['number'],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          className:
                                            'components-admin-user-user-platform-quota-modal__action',
                                          disabled: !!$.resetting[`${row.platform}.weekly`],
                                          title: $.t('admin.users.platformQuota.reset.button'),
                                          onClick: () => {
                                            $.onReset(row.platform, 'weekly')
                                          },
                                        })}
                                      >
                                        {'↻'}
                                      </LiquidButton>
                                    }
                                  </div>
                                }
                              </td>
                            }
                            {
                              <td className="components-admin-user-user-platform-quota-modal__cell-2">
                                {
                                  <div className="components-admin-user-user-platform-quota-modal__panel-5">
                                    {
                                      <input
                                        {...ui.dom(
                                          {
                                            type: 'number',
                                            min: '0',
                                            step: '0.01',
                                            className:
                                              'components-admin-user-user-platform-quota-modal__field input',
                                            placeholder: $.t('admin.users.platformQuota.placeholder'),
                                          },
                                          ui.control(
                                            'input',
                                            'number',
                                            row.monthly_limit_points,
                                            ($next: any) => {
                                              row.monthly_limit_points = $next
                                            },
                                            ['number'],
                                            undefined,
                                          ),
                                        )}
                                      />
                                    }
                                    {
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          type: 'button',
                                          className:
                                            'components-admin-user-user-platform-quota-modal__action',
                                          disabled: !!$.resetting[`${row.platform}.monthly`],
                                          title: $.t('admin.users.platformQuota.reset.button'),
                                          onClick: () => {
                                            $.onReset(row.platform, 'monthly')
                                          },
                                        })}
                                      >
                                        {'↻'}
                                      </LiquidButton>
                                    }
                                  </div>
                                }
                              </td>
                            }
                            {
                              <td className="components-admin-user-user-platform-quota-modal__cell-3">
                                {ui.text($.formatUsage(row.daily_usage_points))}
                                {' / '}
                                {ui.text($.formatUsage(row.weekly_usage_points))}
                                {' / '}
                                {ui.text($.formatUsage(row.monthly_usage_points))}
                              </td>
                            }
                          </tr>
                        ))}
                      </tbody>
                    }
                  </table>
                }
                {
                  <p className="components-admin-user-user-platform-quota-modal__description-2">
                    {ui.text($.t('admin.users.platformQuota.hint'))}
                  </p>
                }
                {
                  <div className="components-admin-user-user-platform-quota-modal__panel-6">
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          type: 'button',
                          className:
                            'components-admin-user-user-platform-quota-modal__action-2 btn btn-secondary',
                          onClick: $.onClearAll,
                        })}
                      >
                        {ui.text($.t('admin.users.platformQuota.clearAll'))}
                      </LiquidButton>
                    }
                  </div>
                }
              </div>
            )}
          </div>
        ) : null}
      </BaseDialog>
    )
  },
)

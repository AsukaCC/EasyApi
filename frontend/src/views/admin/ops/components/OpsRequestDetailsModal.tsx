import { LiquidButton } from '@/components/liquid'
import LoadingSpinner from '@/components/common/LoadingSpinner'
import { computed, onBeforeUnmount, ref, watch } from '@/ui/state'
import { useMediaQuery } from '@/ui/browser'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import { useClipboard } from '@/composables/useClipboard'
import { useAppStore } from '@/stores'
import { opsAPI, type OpsRequestDetailsParams, type OpsRequestDetail } from '@/api/admin/ops'
import { parseTimeRangeMinutes, formatDateTime } from '../utils/opsFormatters'
import { accountsAPI } from '@/api/admin/accounts'
export interface OpsRequestDetailsPreset {
  title: string
  kind?: OpsRequestDetailsParams['kind']
  sort?: OpsRequestDetailsParams['sort']
  min_duration_ms?: number
  max_duration_ms?: number
}

import * as ui from '@/ui/view'

export default ui.view(
  'OpsRequestDetailsModal',
  ['modelValue', 'timeRange', 'preset', 'platform', 'groupId'],
  ['onUpdateModelValue', 'onOpenErrorDetail'],
  ['modelValue'],
  (ctx) => {
    interface Props {
      modelValue: boolean
      timeRange: string
      preset: OpsRequestDetailsPreset
      platform?: string
      groupId?: string | null
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<{
      (e: 'update:modelValue', value: boolean): void
      (e: 'openErrorDetail', errorId: string): void
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()
    const { copyToClipboard } = useClipboard()

    // 与 DataTable 一致：< 768px 切换为卡片视图，避免宽表在移动端被截断。
    const isDesktopViewport = useMediaQuery('(min-width: 768px)')

    const loading = ref(false)
    const items = ref<OpsRequestDetail[]>([])
    const total = ref(0)
    const page = ref(1)
    const pageSize = ref(10)
    const accountNames = ref(new Map<string, string>())
    let requestVersion = 0
    onBeforeUnmount(() => {
      requestVersion++
    })
    const accountLabel = (id: string | null | undefined) => (id ? accountNames.value.get(id) || id : '-')

    async function loadAccountNames(version: number) {
      const names = new Map<string, string>()
      for (let accountPage = 1; ; accountPage++) {
        const res = await accountsAPI.list(accountPage, 1000, { lite: '1', include_scheduler_score: '0' })
        if (version !== requestVersion || !props.modelValue) return
        for (const item of res.items || []) names.set(item.id, item.name)
        if (!res.items?.length || accountPage * 1000 >= res.total) break
      }
      accountNames.value = names
    }

    const close = () => emit('update:modelValue', false)

    const rangeLabel = computed(() => {
      const minutes = parseTimeRangeMinutes(props.timeRange)
      if (minutes >= 60) return t('admin.ops.requestDetails.rangeHours', { n: Math.round(minutes / 60) })
      return t('admin.ops.requestDetails.rangeMinutes', { n: minutes })
    })

    function buildTimeParams(): Pick<OpsRequestDetailsParams, 'start_time' | 'end_time'> {
      const minutes = parseTimeRangeMinutes(props.timeRange)
      const endTime = new Date()
      const startTime = new Date(endTime.getTime() - minutes * 60 * 1000)
      return {
        start_time: startTime.toISOString(),
        end_time: endTime.toISOString(),
      }
    }

    const fetchData = async () => {
      if (!props.modelValue) return
      const version = ++requestVersion
      void loadAccountNames(version).catch(() => {
        /* IDs remain available when names cannot load. */
      })
      loading.value = true
      try {
        const params: OpsRequestDetailsParams = {
          ...buildTimeParams(),
          page: page.value,
          page_size: pageSize.value,
          kind: props.preset.kind ?? 'all',
          sort: props.preset.sort ?? 'created_at_desc',
        }

        const platform = (props.platform || '').trim()
        if (platform) params.platform = platform
        if (props.groupId) params.group_id = props.groupId

        if (typeof props.preset.min_duration_ms === 'number')
          params.min_duration_ms = props.preset.min_duration_ms
        if (typeof props.preset.max_duration_ms === 'number')
          params.max_duration_ms = props.preset.max_duration_ms

        const res = await opsAPI.listRequestDetails(params)
        if (version !== requestVersion || !props.modelValue) return
        items.value = res.items || []
        total.value = res.total || 0
      } catch (e: any) {
        if (version !== requestVersion || !props.modelValue) return
        console.error('[OpsRequestDetailsModal] Failed to fetch request details', e)
        appStore.showError(e?.message || t('admin.ops.requestDetails.failedToLoad'))
        items.value = []
        total.value = 0
      } finally {
        if (version === requestVersion) loading.value = false
      }
    }

    watch(
      () => props.modelValue,
      (open) => {
        if (open) {
          page.value = 1
          pageSize.value = 10
          fetchData()
        } else {
          requestVersion++
          accountNames.value = new Map()
        }
      },
    )

    watch(
      () => [
        props.timeRange,
        props.platform,
        props.groupId,
        props.preset.kind,
        props.preset.sort,
        props.preset.min_duration_ms,
        props.preset.max_duration_ms,
      ],
      () => {
        if (!props.modelValue) return
        page.value = 1
        fetchData()
      },
    )

    function handlePageChange(next: number) {
      page.value = next
      fetchData()
    }

    function handlePageSizeChange(next: number) {
      pageSize.value = next
      page.value = 1
      fetchData()
    }

    async function handleCopyRequestId(requestId: string) {
      const ok = await copyToClipboard(requestId, t('admin.ops.requestDetails.requestIdCopied'))
      if (ok) return
      // `useClipboard` already shows toast on failure; this keeps UX consistent with older ops modal.
      appStore.showWarning(t('admin.ops.requestDetails.copyFailed'))
    }

    function openErrorDetail(errorId: string | null | undefined) {
      if (!errorId) return
      close()
      emit('openErrorDetail', errorId)
    }

    const kindBadgeClass = (kind: string) => {
      if (kind === 'error') return 'views-admin-ops-components-ops-request-details-modal__state'
      return 'views-admin-ops-components-ops-request-details-modal__state-2'
    }

    const $ = ui.bindings({
      props,
      t,
      close,
      rangeLabel,
      fetchData,
      loading,
      items,
      kindBadgeClass,
      formatDateTime,
      accountLabel,
      handleCopyRequestId,
      openErrorDetail,
      isDesktopViewport,
      total,
      page,
      pageSize,
      handlePageChange,
      handlePageSizeChange,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.modelValue,
          title: $.props.preset.title || $.t('admin.ops.requestDetails.title'),
          width: 'full',
          onClose: $.close,
          slots: {
            default: () => (
              <div className="views-admin-ops-components-ops-request-details-modal__panel">
                {
                  <div className="views-admin-ops-components-ops-request-details-modal__panel-2">
                    {
                      <div className="views-admin-ops-components-ops-request-details-modal__panel-3">
                        {ui.text(
                          $.t('admin.ops.requestDetails.rangeLabel', {
                            range: $.rangeLabel,
                          }),
                        )}
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          size: 'sm',
                          type: 'button',
                          className: 'btn btn-secondary btn-sm',
                          onClick: $.fetchData,
                        })}
                      >
                        {ui.text($.t('common.refresh'))}
                      </LiquidButton>
                    }
                  </div>
                }
                {$.loading ? (
                  <div className="views-admin-ops-components-ops-request-details-modal__panel-4">
                    {
                      <div className="views-admin-ops-components-ops-request-details-modal__panel-5">
                        {<LoadingSpinner {...ui.props({ size: 'sm', color: 'inherit', decorative: true })} />}
                        {
                          <span className="views-admin-ops-components-ops-request-details-modal__text">
                            {ui.text($.t('common.loading'))}
                          </span>
                        }
                      </div>
                    }
                  </div>
                ) : (
                  <div className="views-admin-ops-components-ops-request-details-modal__panel-6">
                    {$.items.length === 0 ? (
                      <div className="views-admin-ops-components-ops-request-details-modal__panel-7">
                        {
                          <div className="views-admin-ops-components-ops-request-details-modal__panel-8">
                            {ui.text($.t('admin.ops.requestDetails.empty'))}
                          </div>
                        }
                        {
                          <div className="views-admin-ops-components-ops-request-details-modal__panel-9">
                            {ui.text($.t('admin.ops.requestDetails.emptyHint'))}
                          </div>
                        }
                      </div>
                    ) : (
                      <div className="views-admin-ops-components-ops-request-details-modal__panel-10">
                        {
                          <div className="views-admin-ops-components-ops-request-details-modal__panel-11">
                            {!$.isDesktopViewport ? (
                              <div className="views-admin-ops-components-ops-request-details-modal__panel-12">
                                {ui.list($.items, (row, idx) => (
                                  <div
                                    key={idx}
                                    className="views-admin-ops-components-ops-request-details-modal__panel-13"
                                  >
                                    {
                                      <div className="views-admin-ops-components-ops-request-details-modal__panel-14">
                                        {
                                          <span
                                            {...ui.dom({
                                              className: [
                                                'views-admin-ops-components-ops-request-details-modal__text-2',
                                                $.kindBadgeClass(row.kind),
                                              ],
                                            })}
                                          >
                                            {ui.text(
                                              row.kind === 'error'
                                                ? $.t('admin.ops.requestDetails.kind.error')
                                                : $.t('admin.ops.requestDetails.kind.success'),
                                            )}
                                          </span>
                                        }
                                        {
                                          <span className="views-admin-ops-components-ops-request-details-modal__text-3">
                                            {ui.text((row.platform || 'unknown').toUpperCase())}
                                          </span>
                                        }
                                        {
                                          <span className="views-admin-ops-components-ops-request-details-modal__text-4">
                                            {ui.text($.formatDateTime(row.created_at))}
                                          </span>
                                        }
                                      </div>
                                    }
                                    {
                                      <div className="views-admin-ops-components-ops-request-details-modal__panel-15">
                                        {ui.text(row.model || '-')}
                                      </div>
                                    }
                                    {
                                      <div
                                        {...ui.dom({
                                          className:
                                            'views-admin-ops-components-ops-request-details-modal__panel-15',
                                          title: row.account_id || '',
                                        })}
                                      >
                                        {ui.text($.accountLabel(row.account_id))}
                                      </div>
                                    }
                                    {
                                      <div className="views-admin-ops-components-ops-request-details-modal__panel-16">
                                        {
                                          <span>
                                            {ui.text(
                                              typeof row.duration_ms === 'number'
                                                ? `${row.duration_ms} ms`
                                                : '-',
                                            )}
                                          </span>
                                        }
                                        {<span>{ui.text(row.status_code ?? '-')}</span>}
                                      </div>
                                    }
                                    {row.request_id ? (
                                      <div className="views-admin-ops-components-ops-request-details-modal__panel-17">
                                        {
                                          <span
                                            {...ui.dom({
                                              className:
                                                'views-admin-ops-components-ops-request-details-modal__text-5',
                                              title: row.request_id,
                                            })}
                                          >
                                            {ui.text(row.request_id)}
                                          </span>
                                        }
                                        {
                                          <LiquidButton
                                            {...ui.props({
                                              variant: 'ghost',
                                              className:
                                                'views-admin-ops-components-ops-request-details-modal__action',
                                              onClick: () => {
                                                $.handleCopyRequestId(row.request_id)
                                              },
                                            })}
                                          >
                                            {ui.text($.t('admin.ops.requestDetails.copy'))}
                                          </LiquidButton>
                                        }
                                      </div>
                                    ) : null}
                                    {row.kind === 'error' && row.error_id ? (
                                      <LiquidButton
                                        {...ui.props({
                                          variant: 'ghost',
                                          className:
                                            'views-admin-ops-components-ops-request-details-modal__action-2',
                                          onClick: () => {
                                            $.openErrorDetail(row.error_id)
                                          },
                                        })}
                                      >
                                        {ui.text($.t('admin.ops.requestDetails.viewError'))}
                                      </LiquidButton>
                                    ) : null}
                                  </div>
                                ))}
                              </div>
                            ) : (
                              <table className="views-admin-ops-components-ops-request-details-modal__table">
                                {
                                  <thead className="views-admin-ops-components-ops-request-details-modal__header">
                                    {
                                      <tr>
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading">
                                            {ui.text($.t('admin.ops.requestDetails.table.time'))}
                                          </th>
                                        }
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading">
                                            {ui.text($.t('admin.ops.requestDetails.table.kind'))}
                                          </th>
                                        }
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading">
                                            {ui.text($.t('admin.ops.requestDetails.table.platform'))}
                                          </th>
                                        }
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading">
                                            {ui.text($.t('admin.ops.requestDetails.table.model'))}
                                          </th>
                                        }
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading">
                                            {ui.text($.t('admin.ops.requestDetails.table.duration'))}
                                          </th>
                                        }
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading">
                                            {ui.text($.t('admin.ops.requestDetails.table.status'))}
                                          </th>
                                        }
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading">
                                            {ui.text($.t('admin.ops.requestDetails.table.requestId'))}
                                          </th>
                                        }
                                        {
                                          <th className="views-admin-ops-components-ops-request-details-modal__heading-2">
                                            {ui.text($.t('admin.ops.requestDetails.table.actions'))}
                                          </th>
                                        }
                                      </tr>
                                    }
                                  </thead>
                                }
                                {
                                  <tbody className="views-admin-ops-components-ops-request-details-modal__body">
                                    {ui.list($.items, (row, idx) => (
                                      <tr
                                        key={idx}
                                        className="views-admin-ops-components-ops-request-details-modal__row"
                                      >
                                        {
                                          <td className="views-admin-ops-components-ops-request-details-modal__cell">
                                            {ui.text($.formatDateTime(row.created_at))}
                                          </td>
                                        }
                                        {
                                          <td className="views-admin-ops-components-ops-request-details-modal__cell-2">
                                            {
                                              <span
                                                {...ui.dom({
                                                  className: [
                                                    'views-admin-ops-components-ops-request-details-modal__text-2',
                                                    $.kindBadgeClass(row.kind),
                                                  ],
                                                })}
                                              >
                                                {ui.text(
                                                  row.kind === 'error'
                                                    ? $.t('admin.ops.requestDetails.kind.error')
                                                    : $.t('admin.ops.requestDetails.kind.success'),
                                                )}
                                              </span>
                                            }
                                          </td>
                                        }
                                        {
                                          <td className="views-admin-ops-components-ops-request-details-modal__cell-3">
                                            {ui.text((row.platform || 'unknown').toUpperCase())}
                                          </td>
                                        }
                                        {
                                          <td
                                            {...ui.dom({
                                              className:
                                                'views-admin-ops-components-ops-request-details-modal__cell-4',
                                              title: row.model || '',
                                            })}
                                          >
                                            {ui.text(row.model || '-')}{' '}
                                            {
                                              <div {...ui.dom({ title: row.account_id || '' })}>
                                                {ui.text($.accountLabel(row.account_id))}
                                              </div>
                                            }
                                          </td>
                                        }
                                        {
                                          <td className="views-admin-ops-components-ops-request-details-modal__cell">
                                            {ui.text(
                                              typeof row.duration_ms === 'number'
                                                ? `${row.duration_ms} ms`
                                                : '-',
                                            )}
                                          </td>
                                        }
                                        {
                                          <td className="views-admin-ops-components-ops-request-details-modal__cell">
                                            {ui.text(row.status_code ?? '-')}
                                          </td>
                                        }
                                        {
                                          <td className="views-admin-ops-components-ops-request-details-modal__cell-5">
                                            {row.request_id ? (
                                              <div className="views-admin-ops-components-ops-request-details-modal__panel-17">
                                                {
                                                  <span
                                                    {...ui.dom({
                                                      className:
                                                        'views-admin-ops-components-ops-request-details-modal__text-6',
                                                      title: row.request_id,
                                                    })}
                                                  >
                                                    {ui.text(row.request_id)}
                                                  </span>
                                                }
                                                {
                                                  <LiquidButton
                                                    {...ui.props({
                                                      variant: 'ghost',
                                                      className:
                                                        'views-admin-ops-components-ops-request-details-modal__action-3',
                                                      onClick: () => {
                                                        $.handleCopyRequestId(row.request_id)
                                                      },
                                                    })}
                                                  >
                                                    {ui.text($.t('admin.ops.requestDetails.copy'))}
                                                  </LiquidButton>
                                                }
                                              </div>
                                            ) : (
                                              <span className="views-admin-ops-components-ops-request-details-modal__text-7">
                                                {'-'}
                                              </span>
                                            )}
                                          </td>
                                        }
                                        {
                                          <td className="views-admin-ops-components-ops-request-details-modal__cell-6">
                                            {row.kind === 'error' && row.error_id ? (
                                              <LiquidButton
                                                {...ui.props({
                                                  variant: 'ghost',
                                                  className:
                                                    'views-admin-ops-components-ops-request-details-modal__action-4',
                                                  onClick: () => {
                                                    $.openErrorDetail(row.error_id)
                                                  },
                                                })}
                                              >
                                                {ui.text($.t('admin.ops.requestDetails.viewError'))}
                                              </LiquidButton>
                                            ) : (
                                              <span className="views-admin-ops-components-ops-request-details-modal__text-7">
                                                {'-'}
                                              </span>
                                            )}
                                          </td>
                                        }
                                      </tr>
                                    ))}
                                  </tbody>
                                }
                              </table>
                            )}
                          </div>
                        }
                        {
                          <Pagination
                            {...ui.props({
                              total: $.total,
                              page: $.page,
                              pageSize: $.pageSize,
                              onUpdatePage: $.handlePageChange,
                              onUpdatePageSize: $.handlePageSizeChange,
                            })}
                          />
                        }
                      </div>
                    )}
                  </div>
                )}
              </div>
            ),
          },
        })}
      />
    )
  },
)

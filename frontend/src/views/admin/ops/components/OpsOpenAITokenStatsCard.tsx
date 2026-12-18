import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useMediaQuery } from '@/ui/browser'
import { useI18n } from '@/i18n'
import Select from '@/components/common/Select'
import EmptyState from '@/components/common/EmptyState'
import { opsAPI, type OpsOpenAITokenStatsResponse, type OpsOpenAITokenStatsTimeRange } from '@/api/admin/ops'
import { formatNumber } from '@/utils/format'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsOpenAITokenStatsCard',
  ['platformFilter', 'groupIdFilter', 'refreshToken'],
  [],
  [],
  (ctx) => {
    interface Props {
      platformFilter?: string
      groupIdFilter?: string | null
      refreshToken: number
    }

    type ViewMode = 'topn' | 'pagination'

    const props = ctx.defaults<Props>({
      platformFilter: '',
      groupIdFilter: null,
    })

    const { t } = useI18n()

    // 与 DataTable 一致：< 768px 切换为卡片视图，避免宽表在移动端被截断。
    const isDesktopViewport = useMediaQuery('(min-width: 768px)')

    const loading = ref(false)
    const errorMessage = ref('')
    const response = ref<OpsOpenAITokenStatsResponse | null>(null)

    const timeRange = ref<OpsOpenAITokenStatsTimeRange>('30d')
    const viewMode = ref<ViewMode>('topn')
    const topN = ref<number>(20)
    const page = ref<number>(1)
    const pageSize = ref<number>(20)

    const items = computed(() => response.value?.items ?? [])
    const total = computed(() => response.value?.total ?? 0)
    const totalPages = computed(() => {
      if (viewMode.value !== 'pagination') return 1
      const size = pageSize.value > 0 ? pageSize.value : 20
      return Math.max(1, Math.ceil(total.value / size))
    })

    const timeRangeOptions = computed(() => [
      { value: '30m', label: t('admin.ops.timeRange.30m') },
      { value: '1h', label: t('admin.ops.timeRange.1h') },
      { value: '1d', label: t('admin.ops.timeRange.1d') },
      { value: '15d', label: t('admin.ops.timeRange.15d') },
      { value: '30d', label: t('admin.ops.timeRange.30d') },
    ])

    const viewModeOptions = computed(() => [
      { value: 'topn', label: t('admin.ops.openaiTokenStats.viewModeTopN') },
      { value: 'pagination', label: t('admin.ops.openaiTokenStats.viewModePagination') },
    ])

    const topNOptions = computed(() => [
      { value: 10, label: 'Top 10' },
      { value: 20, label: 'Top 20' },
      { value: 50, label: 'Top 50' },
      { value: 100, label: 'Top 100' },
    ])

    const pageSizeOptions = computed(() => [
      { value: 10, label: '10' },
      { value: 20, label: '20' },
      { value: 50, label: '50' },
      { value: 100, label: '100' },
    ])

    function formatRate(v?: number | null): string {
      if (typeof v !== 'number' || !Number.isFinite(v)) return '-'
      return v.toFixed(2)
    }

    function formatInt(v?: number | null): string {
      if (typeof v !== 'number' || !Number.isFinite(v)) return '-'
      return formatNumber(Math.round(v))
    }

    function buildParams() {
      const params: Record<string, any> = {
        time_range: timeRange.value,
        platform: props.platformFilter || undefined,
        group_id: props.groupIdFilter || undefined,
      }

      if (viewMode.value === 'topn') {
        params.top_n = topN.value
      } else {
        params.page = page.value
        params.page_size = pageSize.value
      }
      return params
    }

    async function loadData() {
      loading.value = true
      errorMessage.value = ''
      try {
        response.value = await opsAPI.getOpenAITokenStats(buildParams())
        // 防御：若 total 变化导致当前页超出最大页，则回退到末页并重新拉取一次。
        if (viewMode.value === 'pagination' && page.value > totalPages.value) {
          page.value = totalPages.value
          response.value = await opsAPI.getOpenAITokenStats(buildParams())
        }
      } catch (err: any) {
        console.error('[OpsOpenAITokenStatsCard] Failed to load data', err)
        response.value = null
        errorMessage.value = err?.message || t('admin.ops.openaiTokenStats.failedToLoad')
      } finally {
        loading.value = false
      }
    }

    watch(
      () => ({
        timeRange: timeRange.value,
        viewMode: viewMode.value,
        topN: topN.value,
        page: page.value,
        pageSize: pageSize.value,
        platform: props.platformFilter,
        groupId: props.groupIdFilter,
        refreshToken: props.refreshToken,
      }),
      (next, prev) => {
        // 避免“筛选变化 -> 重置页码 -> 触发两次请求”：
        // 先只重置页码，等待下一次 watch（仅 page 变化）再发起请求。
        const filtersChanged =
          !prev ||
          next.timeRange !== prev.timeRange ||
          next.viewMode !== prev.viewMode ||
          next.pageSize !== prev.pageSize ||
          next.platform !== prev.platform ||
          next.groupId !== prev.groupId

        if (next.viewMode === 'pagination' && filtersChanged && next.page !== 1) {
          page.value = 1
          return
        }

        void loadData()
      },
      { immediate: true },
    )

    function onPrevPage() {
      if (viewMode.value !== 'pagination') return
      if (page.value > 1) page.value -= 1
    }

    function onNextPage() {
      if (viewMode.value !== 'pagination') return
      if (page.value < totalPages.value) page.value += 1
    }

    const $ = ui.bindings({
      t,
      timeRangeOptions,
      timeRange,
      viewModeOptions,
      viewMode,
      topNOptions,
      topN,
      pageSizeOptions,
      pageSize,
      loading,
      page,
      onPrevPage,
      totalPages,
      onNextPage,
      errorMessage,
      items,
      formatInt,
      formatRate,
      isDesktopViewport,
      total,
    })
    return () => (
      <section className="views-admin-ops-components-ops-open-aitoken-stats-card__section card">
        {
          <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel">
            {
              <h3 className="views-admin-ops-components-ops-open-aitoken-stats-card__heading">
                {ui.text($.t('admin.ops.openaiTokenStats.title'))}
              </h3>
            }
            {
              <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-2">
                {
                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-3">
                    {
                      <Select
                        {...ui.props({
                          options: $.timeRangeOptions,
                          modelValue: $.timeRange,
                          onUpdateModelValue: ($next: any) => {
                            $.timeRange = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-3">
                    {
                      <Select
                        {...ui.props({
                          options: $.viewModeOptions,
                          modelValue: $.viewMode,
                          onUpdateModelValue: ($next: any) => {
                            $.viewMode = $next
                          },
                        })}
                      />
                    }
                  </div>
                }
                {$.viewMode === 'topn' ? (
                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-4">
                    {
                      <Select
                        {...ui.props({
                          options: $.topNOptions,
                          modelValue: $.topN,
                          onUpdateModelValue: ($next: any) => {
                            $.topN = $next
                          },
                        })}
                      />
                    }
                  </div>
                ) : (
                  <>
                    {
                      <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-5">
                        {
                          <Select
                            {...ui.props({
                              options: $.pageSizeOptions,
                              modelValue: $.pageSize,
                              onUpdateModelValue: ($next: any) => {
                                $.pageSize = $next
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          size: 'sm',
                          className: 'btn btn-secondary btn-sm',
                          disabled: $.loading || $.page <= 1,
                          onClick: $.onPrevPage,
                        })}
                      >
                        {ui.text($.t('admin.ops.openaiTokenStats.prevPage'))}
                      </LiquidButton>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          variant: 'outline',
                          size: 'sm',
                          className: 'btn btn-secondary btn-sm',
                          disabled: $.loading || $.page >= $.totalPages,
                          onClick: $.onNextPage,
                        })}
                      >
                        {ui.text($.t('admin.ops.openaiTokenStats.nextPage'))}
                      </LiquidButton>
                    }
                    {
                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text">
                        {ui.text(
                          $.t('admin.ops.openaiTokenStats.pageInfo', {
                            page: $.page,
                            total: $.totalPages,
                          }),
                        )}
                      </span>
                    }
                  </>
                )}
              </div>
            }
          </div>
        }
        {$.errorMessage ? (
          <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-6">
            {ui.text($.errorMessage)}
          </div>
        ) : null}
        {$.loading ? (
          <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-7">
            {ui.text($.t('admin.ops.loadingText'))}
          </div>
        ) : $.items.length === 0 ? (
          <EmptyState
            {...ui.props({
              title: $.t('common.noData'),
              description: $.t('admin.ops.openaiTokenStats.empty'),
            })}
          />
        ) : (
          <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-8">
            {
              <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-9">
                {
                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-10">
                    {!$.isDesktopViewport ? (
                      <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-11">
                        {ui.list($.items, (row) => (
                          <div
                            key={row.model}
                            className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-12"
                          >
                            {
                              <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-13">
                                {ui.text(row.model)}
                              </div>
                            }
                            {
                              <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-14">
                                {
                                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-15">
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-2">
                                        {ui.text($.t('admin.ops.openaiTokenStats.table.requestCount'))}
                                      </span>
                                    }
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-3">
                                        {ui.text($.formatInt(row.request_count))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-15">
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-2">
                                        {ui.text($.t('admin.ops.openaiTokenStats.table.avgTokensPerSec'))}
                                      </span>
                                    }
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-3">
                                        {ui.text($.formatRate(row.avg_tokens_per_sec))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-15">
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-2">
                                        {ui.text($.t('admin.ops.openaiTokenStats.table.avgFirstTokenMs'))}
                                      </span>
                                    }
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-3">
                                        {ui.text($.formatRate(row.avg_first_token_ms))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-15">
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-2">
                                        {ui.text($.t('admin.ops.openaiTokenStats.table.totalOutputTokens'))}
                                      </span>
                                    }
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-3">
                                        {ui.text($.formatInt(row.total_output_tokens))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-15">
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-2">
                                        {ui.text($.t('admin.ops.openaiTokenStats.table.avgDurationMs'))}
                                      </span>
                                    }
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-3">
                                        {ui.text($.formatInt(row.avg_duration_ms))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-15">
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-2">
                                        {ui.text(
                                          $.t('admin.ops.openaiTokenStats.table.requestsWithFirstToken'),
                                        )}
                                      </span>
                                    }
                                    {
                                      <span className="views-admin-ops-components-ops-open-aitoken-stats-card__text-3">
                                        {ui.text($.formatInt(row.requests_with_first_token))}
                                      </span>
                                    }
                                  </div>
                                }
                              </div>
                            }
                          </div>
                        ))}
                      </div>
                    ) : (
                      <table className="views-admin-ops-components-ops-open-aitoken-stats-card__table">
                        {
                          <thead className="views-admin-ops-components-ops-open-aitoken-stats-card__header">
                            {
                              <tr className="views-admin-ops-components-ops-open-aitoken-stats-card__row">
                                {
                                  <th className="views-admin-ops-components-ops-open-aitoken-stats-card__heading-2">
                                    {ui.text($.t('admin.ops.openaiTokenStats.table.model'))}
                                  </th>
                                }
                                {
                                  <th className="views-admin-ops-components-ops-open-aitoken-stats-card__heading-2">
                                    {ui.text($.t('admin.ops.openaiTokenStats.table.requestCount'))}
                                  </th>
                                }
                                {
                                  <th className="views-admin-ops-components-ops-open-aitoken-stats-card__heading-2">
                                    {ui.text($.t('admin.ops.openaiTokenStats.table.avgTokensPerSec'))}
                                  </th>
                                }
                                {
                                  <th className="views-admin-ops-components-ops-open-aitoken-stats-card__heading-2">
                                    {ui.text($.t('admin.ops.openaiTokenStats.table.avgFirstTokenMs'))}
                                  </th>
                                }
                                {
                                  <th className="views-admin-ops-components-ops-open-aitoken-stats-card__heading-2">
                                    {ui.text($.t('admin.ops.openaiTokenStats.table.totalOutputTokens'))}
                                  </th>
                                }
                                {
                                  <th className="views-admin-ops-components-ops-open-aitoken-stats-card__heading-2">
                                    {ui.text($.t('admin.ops.openaiTokenStats.table.avgDurationMs'))}
                                  </th>
                                }
                                {
                                  <th className="views-admin-ops-components-ops-open-aitoken-stats-card__heading-2">
                                    {ui.text($.t('admin.ops.openaiTokenStats.table.requestsWithFirstToken'))}
                                  </th>
                                }
                              </tr>
                            }
                          </thead>
                        }
                        {
                          <tbody>
                            {ui.list($.items, (row) => (
                              <tr
                                key={row.model}
                                className="views-admin-ops-components-ops-open-aitoken-stats-card__row-2"
                              >
                                {
                                  <td className="views-admin-ops-components-ops-open-aitoken-stats-card__cell">
                                    {ui.text(row.model)}
                                  </td>
                                }
                                {
                                  <td className="views-admin-ops-components-ops-open-aitoken-stats-card__cell-2">
                                    {ui.text($.formatInt(row.request_count))}
                                  </td>
                                }
                                {
                                  <td className="views-admin-ops-components-ops-open-aitoken-stats-card__cell-2">
                                    {ui.text($.formatRate(row.avg_tokens_per_sec))}
                                  </td>
                                }
                                {
                                  <td className="views-admin-ops-components-ops-open-aitoken-stats-card__cell-2">
                                    {ui.text($.formatRate(row.avg_first_token_ms))}
                                  </td>
                                }
                                {
                                  <td className="views-admin-ops-components-ops-open-aitoken-stats-card__cell-2">
                                    {ui.text($.formatInt(row.total_output_tokens))}
                                  </td>
                                }
                                {
                                  <td className="views-admin-ops-components-ops-open-aitoken-stats-card__cell-2">
                                    {ui.text($.formatInt(row.avg_duration_ms))}
                                  </td>
                                }
                                {
                                  <td className="views-admin-ops-components-ops-open-aitoken-stats-card__cell-2">
                                    {ui.text($.formatInt(row.requests_with_first_token))}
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
              </div>
            }
            {$.viewMode === 'topn' ? (
              <div className="views-admin-ops-components-ops-open-aitoken-stats-card__panel-16">
                {ui.text(
                  $.t('admin.ops.openaiTokenStats.totalModels', {
                    total: $.total,
                  }),
                )}
              </div>
            ) : null}
          </div>
        )}
      </section>
    )
  },
)

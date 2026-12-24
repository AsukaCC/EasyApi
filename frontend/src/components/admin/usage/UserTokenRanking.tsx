import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { getUserBreakdown, type UserBreakdownParams } from '@/api/admin/dashboard'
import { formatCompactNumber, formatUsagePoints } from '@/utils/format'
import type { UserBreakdownItem } from '@/types'
import Select from '@/components/common/Select'
import LoadingSpinner from '@/components/common/LoadingSpinner'

import * as ui from '@/ui/view'

export default ui.view(
  'UserTokenRanking',
  ['startDate', 'endDate', 'filters', 'model'],
  ['onSelectUser'],
  [],
  (ctx) => {
    const props = ctx.inputs<{
      startDate: string
      endDate: string
      filters: Record<string, unknown>
      model?: string
    }>()

    ctx.events<{ (e: 'select-user', userId: string, email: string): void }>()

    const { t } = useI18n()

    type SortKey = NonNullable<UserBreakdownParams['sort_by']>
    const sortableColumns: { key: SortKey; label: string }[] = [
      { key: 'requests', label: 'admin.usage.tokenRanking.columns.requests' },
      { key: 'input_tokens', label: 'admin.usage.tokenRanking.columns.inputTokens' },
      { key: 'output_tokens', label: 'admin.usage.tokenRanking.columns.outputTokens' },
      { key: 'cache_tokens', label: 'admin.usage.tokenRanking.columns.cacheTokens' },
      { key: 'total_tokens', label: 'admin.usage.tokenRanking.columns.totalTokens' },
      { key: 'actual_cost', label: 'admin.usage.tokenRanking.columns.cost' },
    ]

    const limitOptions = [
      { value: 20, label: 'Top 20' },
      { value: 50, label: 'Top 50' },
      { value: 100, label: 'Top 100' },
      { value: 200, label: 'Top 200' },
    ]

    // 前三名金/银/铜徽章
    const RANK_BADGE_CLASSES = [
      'components-admin-usage-user-token-ranking__state',
      'components-admin-usage-user-token-ranking__state-2',
      'components-admin-usage-user-token-ranking__state-3',
    ]

    const items = ref<UserBreakdownItem[]>([])
    const loading = ref(false)
    const sortBy = ref<SortKey>('total_tokens')
    const limit = ref(50)
    let reqSeq = 0

    const fmtTokens = (v: number) => formatCompactNumber(v)
    const setSort = (key: SortKey) => {
      if (sortBy.value === key) return
      sortBy.value = key
      load()
    }

    const load = async () => {
      const seq = ++reqSeq
      loading.value = true
      try {
        const params: UserBreakdownParams = {
          ...props.filters,
          start_date: props.startDate,
          end_date: props.endDate,
          sort_by: sortBy.value,
          limit: limit.value,
        }
        if (props.model) params.model = props.model
        const res = await getUserBreakdown(params)
        if (seq !== reqSeq) return
        items.value = res.users || []
      } catch {
        if (seq !== reqSeq) return
        items.value = []
      } finally {
        if (seq === reqSeq) loading.value = false
      }
    }

    // Reload when the shared filters / date range / model change.
    watch(
      () => [props.startDate, props.endDate, props.model, JSON.stringify(props.filters)],
      () => load(),
      { immediate: true },
    )

    const exposedHandle = ctx.expose({ reload: load })

    const $ = ui.bindings({
      t,
      items,
      loading,
      limitOptions,
      load,
      limit,
      sortableColumns,
      sortBy,
      setSort,
      RANK_BADGE_CLASSES,
      fmtTokens,
      formatUsagePoints,
    })
    return Object.assign(
      () => (
        <div>
          {
            <div className="components-admin-usage-user-token-ranking__panel">
              {
                <p className="components-admin-usage-user-token-ranking__description">
                  {ui.text($.t('admin.usage.tokenRanking.subtitle'))}
                </p>
              }
              {
                <div className="components-admin-usage-user-token-ranking__panel-2">
                  {!$.loading && $.items.length > 0 ? (
                    <span className="components-admin-usage-user-token-ranking__description">
                      {ui.text(
                        $.t('admin.usage.tokenRanking.userCount', {
                          count: $.items.length,
                        }),
                      )}
                    </span>
                  ) : null}
                  {
                    <div className="components-admin-usage-user-token-ranking__panel-3">
                      {
                        <Select
                          {...ui.props({
                            options: $.limitOptions,
                            onChange: $.load,
                            modelValue: $.limit,
                            onUpdateModelValue: ($next: any) => {
                              $.limit = $next
                            },
                          })}
                        />
                      }
                    </div>
                  }
                </div>
              }
            </div>
          }
          {
            <div className="components-admin-usage-user-token-ranking__panel-4">
              {
                <table className="components-admin-usage-user-token-ranking__table">
                  {
                    <thead className="components-admin-usage-user-token-ranking__header">
                      {
                        <tr>
                          {<th className="components-admin-usage-user-token-ranking__heading">{'#'}</th>}
                          {
                            <th className="components-admin-usage-user-token-ranking__heading-2">
                              {ui.text($.t('admin.usage.tokenRanking.columns.user'))}
                            </th>
                          }
                          {ui.list($.sortableColumns, (col) => (
                            <th
                              key={col.key}
                              {...ui.dom({
                                className: [
                                  'components-admin-usage-user-token-ranking__heading-3',
                                  $.sortBy === col.key
                                    ? 'components-admin-usage-user-token-ranking__heading-4'
                                    : 'components-admin-usage-user-token-ranking__heading-5',
                                ],
                                onClick: () => {
                                  $.setSort(col.key)
                                },
                              })}
                            >
                              {ui.text($.t(col.label))}{' '}
                              {$.sortBy === col.key ? <span aria-hidden="true">{'↓'}</span> : null}
                            </th>
                          ))}
                        </tr>
                      }
                    </thead>
                  }
                  {
                    <tbody className="components-admin-usage-user-token-ranking__body">
                      {$.loading ? (
                        <tr>
                          {
                            <td
                              {...ui.dom({
                                colSpan: $.sortableColumns.length + 2,
                                className: 'components-admin-usage-user-token-ranking__cell',
                              })}
                            >
                              {<LoadingSpinner />}
                            </td>
                          }
                        </tr>
                      ) : $.items.length === 0 ? (
                        <tr>
                          {
                            <td
                              {...ui.dom({
                                colSpan: $.sortableColumns.length + 2,
                                className: 'components-admin-usage-user-token-ranking__cell-2',
                              })}
                            >
                              {ui.text($.t('admin.dashboard.noDataAvailable'))}
                            </td>
                          }
                        </tr>
                      ) : (
                        ui.list($.items, (item, index) => (
                          <tr
                            key={item.user_id}
                            {...ui.dom({
                              className: 'components-admin-usage-user-token-ranking__row',
                              title: $.t('admin.usage.tokenRanking.rowHint'),
                              onClick: () => {
                                ctx.emit('select-user', item.user_id, item.email)
                              },
                            })}
                          >
                            {
                              <td className="components-admin-usage-user-token-ranking__cell-3">
                                {index < 3 ? (
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'components-admin-usage-user-token-ranking__3',
                                        $.RANK_BADGE_CLASSES[index],
                                      ],
                                    })}
                                  >
                                    {ui.text(index + 1)}
                                  </span>
                                ) : (
                                  <span className="components-admin-usage-user-token-ranking__text">
                                    {ui.text(index + 1)}
                                  </span>
                                )}
                              </td>
                            }
                            {
                              <td
                                {...ui.dom({
                                  className: 'components-admin-usage-user-token-ranking__cell-4',
                                  title: item.email,
                                })}
                              >
                                {ui.text(item.email || `User #${item.user_id}`)}{' '}
                                {
                                  <span className="components-admin-usage-user-token-ranking__text-2">
                                    {'#'}
                                    {ui.text(item.user_id)}
                                  </span>
                                }
                              </td>
                            }
                            {
                              <td className="components-admin-usage-user-token-ranking__cell-5">
                                {ui.text(item.requests.toLocaleString())}
                              </td>
                            }
                            {
                              <td className="components-admin-usage-user-token-ranking__cell-5">
                                {ui.text($.fmtTokens(item.input_tokens))}
                              </td>
                            }
                            {
                              <td className="components-admin-usage-user-token-ranking__cell-5">
                                {ui.text($.fmtTokens(item.output_tokens))}
                              </td>
                            }
                            {
                              <td className="components-admin-usage-user-token-ranking__cell-5">
                                {ui.text($.fmtTokens(item.cache_tokens))}
                              </td>
                            }
                            {
                              <td className="components-admin-usage-user-token-ranking__cell-6">
                                {ui.text($.fmtTokens(item.total_tokens))}
                              </td>
                            }
                            {
                              <td className="components-admin-usage-user-token-ranking__cell-7">
                                {ui.text($.formatUsagePoints(item.actual_cost))}
                              </td>
                            }
                          </tr>
                        ))
                      )}
                    </tbody>
                  }
                </table>
              }
            </div>
          }
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)

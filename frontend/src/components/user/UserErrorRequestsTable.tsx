import { ref, computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import DataTable from '@/components/common/DataTable'
import EmptyState from '@/components/common/EmptyState'
import Pagination from '@/components/common/Pagination'
import UserErrorDetailModal from '@/components/user/UserErrorDetailModal'
import IpGeoCell from '@/components/common/IpGeoCell'
import IpGeoBatchToolbar from '@/components/common/IpGeoBatchToolbar'
import { formatDateTime } from '@/utils/format'
import {
  mapErrorSortKey,
  numericRequestTypeKind,
  requestTypeBadgeClass,
  requestTypeLabelKey,
  statusCodeBadgeClass,
} from '@/utils/errorBadges'
import type { UserErrorRequest } from '@/types'
import type { Column } from '@/components/common/types'

import * as ui from '@/ui/view'

export default ui.view(
  'UserErrorRequestsTable',
  ['rows', 'total', 'loading', 'page', 'pageSize', 'visibleColumnKeys'],
  ['onUpdatePage', 'onUpdatePageSize', 'onIpGeoBatchFailed', 'onSort'],
  ['loading'],
  (ctx) => {
    const props = ctx.inputs<{
      rows: UserErrorRequest[]
      total: number
      loading: boolean
      page: number
      pageSize: number
      /** 列设置:仅显示这些 key 的列;不传则全显(key 须与 allColumns 一致) */
      visibleColumnKeys?: string[]
    }>()

    const emit = ctx.events<{
      (e: 'update:page', v: number): void
      (e: 'update:pageSize', v: number): void
      (e: 'ipGeoBatchFailed'): void
      (e: 'sort', sortBy: string, sortOrder: 'asc' | 'desc'): void
    }>()

    function onSort(key: string, order: 'asc' | 'desc') {
      emit('sort', mapErrorSortKey(key), order)
    }

    const { t } = useI18n()

    // 列序对齐用户端用量明细:Key → 模型 → 端点 → IP → 分组 → 类型 → 平台 → 分类
    // → 结果(状态→消息)→ 时间 → UA(用量明细 UA 同在时间之后的尾部)
    const allColumns = computed<Column[]>(() => [
      { key: 'key_name', label: t('usage.errors.keyName') },
      { key: 'model', label: t('usage.errors.model'), sortable: true },
      { key: 'endpoint', label: t('usage.errors.endpoint') },
      { key: 'client_ip', label: 'IP' },
      { key: 'group', label: t('admin.usage.group') },
      { key: 'type', label: t('usage.type') },
      { key: 'platform', label: t('usage.errors.platform') },
      { key: 'category', label: t('usage.errors.category') },
      { key: 'status', label: t('usage.errors.status'), sortable: true },
      { key: 'message', label: t('usage.errors.message') },
      { key: 'created_at', label: t('usage.errors.time'), sortable: true },
      { key: 'user_agent', label: t('usage.userAgent') },
    ])

    const columns = computed<Column[]>(() =>
      props.visibleColumnKeys
        ? allColumns.value.filter((c) => props.visibleColumnKeys!.includes(c.key))
        : allColumns.value,
    )

    function requestTypeBadge(row: UserErrorRequest): { label: string; className: string } | null {
      const kind = numericRequestTypeKind(row.request_type, row.stream)
      if (!kind) return null
      return { label: t(requestTypeLabelKey(kind)), className: requestTypeBadgeClass(kind) }
    }

    const showDetail = ref(false)
    const selectedId = ref<string | null>(null)

    function openDetail(id: string) {
      selectedId.value = id
      showDetail.value = true
    }

    const statusClass = statusCodeBadgeClass

    const $ = ui.bindings({
      emit,
      columns,
      onSort,
      openDetail,
      t,
      statusClass,
      requestTypeBadge,
      formatDateTime,
      selectedId,
      showDetail,
    })
    return () => (
      <div className="components-user-user-error-requests-table__panel">
        {
          <div className="components-user-user-error-requests-table__panel-2 card">
            {
              <IpGeoBatchToolbar
                {...ui.props({
                  ips: ctx.props.rows.map((r: any) => r.client_ip),
                  onFailed: () => {
                    $.emit('ipGeoBatchFailed')
                  },
                })}
              />
            }
            {
              <DataTable
                {...ui.props({
                  columns: $.columns,
                  data: ctx.props.rows,
                  loading: ctx.props.loading,
                  clickableRows: true,
                  serverSideSort: true,
                  defaultSortKey: 'created_at',
                  defaultSortOrder: 'desc',
                  onSort: $.onSort,
                  onRowClick: (row: any) => $.openDetail(row.id),
                  slots: {
                    'cell-model': ({ row }: any) =>
                      row.model ? (
                        <span className="components-user-user-error-requests-table__text">
                          {ui.text(row.model)}
                        </span>
                      ) : (
                        <span className="components-user-user-error-requests-table__text-2">{'-'}</span>
                      ),
                    'cell-key_name': ({ row }: any) => (
                      <div className="components-user-user-error-requests-table__panel-3">
                        {
                          <span className="components-user-user-error-requests-table__text-3">
                            {ui.text(row.key_name || '-')}
                          </span>
                        }
                        {row.key_deleted ? (
                          <span className="components-user-user-error-requests-table__text-4">
                            {ui.text($.t('usage.errors.keyDeleted'))}
                          </span>
                        ) : null}
                      </div>
                    ),
                    'cell-endpoint': ({ row }: any) => (
                      <div className="components-user-user-error-requests-table__panel-4">
                        {
                          <div className="components-user-user-error-requests-table__panel-5">
                            {
                              <span className="components-user-user-error-requests-table__text-5">
                                {ui.text($.t('usage.inbound'))}
                                {':'}
                              </span>
                            }
                            {
                              <span className="components-user-user-error-requests-table__text-6">
                                {ui.text(row.inbound_endpoint?.trim() || '-')}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    ),
                    'cell-status': ({ row }: any) => (
                      <span
                        {...ui.dom({
                          className: [
                            'components-user-user-error-requests-table__text-7',
                            $.statusClass(row.status_code),
                          ],
                        })}
                      >
                        {ui.text(row.status_code || '-')}
                      </span>
                    ),
                    'cell-category': ({ row }: any) => (
                      <span className="components-user-user-error-requests-table__text-8">
                        {ui.text($.t('usage.errors.categories.' + row.category))}
                      </span>
                    ),
                    'cell-message': ({ row }: any) =>
                      row.message ? (
                        <span
                          {...ui.dom({
                            className: 'components-user-user-error-requests-table__text-9',
                            title: row.message,
                          })}
                        >
                          {ui.text(row.message)}
                        </span>
                      ) : (
                        <span className="components-user-user-error-requests-table__text-2">{'-'}</span>
                      ),
                    'cell-group': ({ row }: any) =>
                      row.group_name ? (
                        <span className="components-user-user-error-requests-table__text-10">
                          {ui.text(row.group_name)}
                        </span>
                      ) : (
                        <span className="components-user-user-error-requests-table__text-2">{'-'}</span>
                      ),
                    'cell-type': ({ row }: any) =>
                      $.requestTypeBadge(row) ? (
                        <span
                          {...ui.dom({
                            className: [
                              'components-user-user-error-requests-table__text-7',
                              $.requestTypeBadge(row)!.className,
                            ],
                          })}
                        >
                          {ui.text($.requestTypeBadge(row)!.label)}
                        </span>
                      ) : (
                        <span className="components-user-user-error-requests-table__text-2">{'-'}</span>
                      ),
                    'cell-platform': ({ row }: any) => (
                      <span className="components-user-user-error-requests-table__text-8">
                        {ui.text(row.platform || '-')}
                      </span>
                    ),
                    'cell-client_ip': ({ row }: any) => (
                      <div {...ui.dom({ onClick: ui.event(['stop'], () => {}) })}>
                        {row.client_ip ? (
                          <div>
                            {
                              <span className="components-user-user-error-requests-table__text-11">
                                {ui.text(row.client_ip)}
                              </span>
                            }
                            {<IpGeoCell {...ui.props({ ip: row.client_ip })} />}
                          </div>
                        ) : (
                          <span className="components-user-user-error-requests-table__text-2">{'-'}</span>
                        )}
                      </div>
                    ),
                    'cell-created_at': ({ row }: any) => (
                      <span className="components-user-user-error-requests-table__text-12">
                        {ui.text($.formatDateTime(row.created_at))}
                      </span>
                    ),
                    'cell-user_agent': ({ row }: any) =>
                      row.user_agent ? (
                        <span
                          {...ui.dom({
                            className: 'components-user-user-error-requests-table__text-13',
                            title: row.user_agent,
                          })}
                        >
                          {ui.text(row.user_agent)}
                        </span>
                      ) : (
                        <span className="components-user-user-error-requests-table__text-2">{'-'}</span>
                      ),
                    empty: () => <EmptyState {...ui.props({ message: $.t('usage.errors.empty') })} />,
                  },
                })}
              />
            }
          </div>
        }
        {
          <div className="components-user-user-error-requests-table__panel-6">
            {ctx.props.total > 0 ? (
              <Pagination
                {...ui.props({
                  page: ctx.props.page,
                  pageSize: ctx.props.pageSize,
                  total: ctx.props.total,
                  onUpdatePage: ($event: any) => {
                    ctx.emit('update:page', $event)
                  },
                  onUpdatePageSize: ($event: any) => {
                    ctx.emit('update:pageSize', $event)
                  },
                })}
              />
            ) : null}
          </div>
        }
        {
          <UserErrorDetailModal
            {...ui.props({
              errorId: $.selectedId,
              show: $.showDetail,
              onUpdateShow: ($next: any) => {
                $.showDetail = $next
              },
            })}
          />
        }
      </div>
    )
  },
)

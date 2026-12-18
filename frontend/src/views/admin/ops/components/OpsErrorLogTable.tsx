import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import DataTable from '@/components/common/DataTable'
import EmptyState from '@/components/common/EmptyState'
import Pagination from '@/components/common/Pagination'
import IpGeoCell from '@/components/common/IpGeoCell'
import IpGeoBatchToolbar from '@/components/common/IpGeoBatchToolbar'
import type { OpsErrorLog } from '@/api/admin/ops'
import type { Column } from '@/components/common/types'
import { getSeverityClass, formatDateTime } from '../utils/opsFormatters'
import { mapErrorCategory } from '@/utils/errorCategory'
import { mapErrorSortKey, statusCodeBadgeClass } from '@/utils/errorBadges'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsErrorLogTable',
  ['rows', 'total', 'loading', 'page', 'pageSize', 'userClickable', 'visibleColumnKeys', 'flat'],
  ['onOpenErrorDetail', 'onUpdatePage', 'onUpdatePageSize', 'onIpGeoBatchFailed', 'onSort', 'onUserClick'],
  ['loading', 'userClickable', 'flat'],
  (ctx) => {
    const { t } = useI18n()

    // 列序对齐管理端用量明细:身份(用户→Key→账号)→ 请求形态(平台→模型→端点→分组→类型)
    // → 结果(状态→消息)→ 时间→UA→IP→操作
    const allColumns = computed<Column[]>(() => [
      { key: 'user', label: t('admin.ops.errorLog.user') },
      { key: 'api_key', label: t('admin.ops.errorLog.apiKey') },
      { key: 'account', label: t('admin.ops.errorLog.account') },
      { key: 'platform', label: t('admin.ops.errorLog.platform') },
      { key: 'model', label: t('admin.ops.errorLog.model'), sortable: true },
      { key: 'endpoint', label: t('admin.ops.errorLog.endpoint') },
      { key: 'group', label: t('admin.ops.errorLog.group') },
      { key: 'type', label: t('admin.ops.errorLog.type') },
      { key: 'category', label: t('usage.errors.category') },
      { key: 'status', label: t('admin.ops.errorLog.status'), sortable: true },
      { key: 'message', label: t('admin.ops.errorLog.message') },
      { key: 'created_at', label: t('admin.ops.errorLog.time'), sortable: true },
      { key: 'user_agent', label: t('usage.userAgent') },
      { key: 'client_ip', label: t('admin.ops.errorLog.ip') },
      { key: 'actions', label: t('admin.ops.errorLog.action') },
    ])

    // 传入 visibleColumnKeys 时按其过滤(列设置);未传则全量(Ops 弹窗等使用方)
    const columns = computed<Column[]>(() =>
      props.visibleColumnKeys
        ? allColumns.value.filter((c) => props.visibleColumnKeys!.includes(c.key))
        : allColumns.value,
    )

    function isUpstreamRow(log: OpsErrorLog): boolean {
      const phase = String(log.phase || '').toLowerCase()
      const owner = String(log.error_owner || '').toLowerCase()
      return phase === 'upstream' && owner === 'provider'
    }

    function hasModelMapping(log: OpsErrorLog): boolean {
      const requested = String(log.requested_model || '').trim()
      const upstream = String(log.upstream_model || '').trim()
      return !!requested && !!upstream && requested !== upstream
    }

    function displayModel(log: OpsErrorLog): string {
      const upstream = String(log.upstream_model || '').trim()
      if (upstream) return upstream
      const requested = String(log.requested_model || '').trim()
      if (requested) return requested
      return String(log.model || '').trim()
    }

    function formatRequestType(type: number | null | undefined): string {
      switch (type) {
        case 1:
          return t('admin.ops.errorLog.requestTypeSync')
        case 2:
          return t('admin.ops.errorLog.requestTypeStream')
        case 3:
          return t('admin.ops.errorLog.requestTypeWs')
        default:
          return ''
      }
    }

    // 徽章配色对齐用量明细(UsageTable)的 bg-X-100/text-X-800 体系
    function getTypeBadge(log: OpsErrorLog): { label: string; className: string } {
      const phase = String(log.phase || '').toLowerCase()
      const owner = String(log.error_owner || '').toLowerCase()

      if (isUpstreamRow(log)) {
        return {
          label: t('admin.ops.errorLog.typeUpstream'),
          className: 'views-admin-ops-components-ops-error-log-table__state',
        }
      }
      if (phase === 'request' && owner === 'client') {
        return {
          label: t('admin.ops.errorLog.typeRequest'),
          className: 'views-admin-ops-components-ops-error-log-table__state-2',
        }
      }
      if (phase === 'auth' && owner === 'client') {
        return {
          label: t('admin.ops.errorLog.typeAuth'),
          className: 'views-admin-ops-components-ops-error-log-table__state-3',
        }
      }
      if (phase === 'account_auth') {
        return {
          label: t('admin.ops.errorLog.typeAccountAuth'),
          className: 'views-admin-ops-components-ops-error-log-table__state-4',
        }
      }
      if (phase === 'routing' && owner === 'platform') {
        return {
          label: t('admin.ops.errorLog.typeRouting'),
          className: 'views-admin-ops-components-ops-error-log-table__state-5',
        }
      }
      if (phase === 'internal' && owner === 'platform') {
        return {
          label: t('admin.ops.errorLog.typeInternal'),
          className: 'views-admin-ops-components-ops-error-log-table__state-6',
        }
      }

      const fallback = phase || owner || t('common.unknown')
      return { label: fallback, className: 'views-admin-ops-components-ops-error-log-table__state-6' }
    }

    interface Props {
      rows: OpsErrorLog[]
      total: number
      loading: boolean
      page: number
      pageSize: number
      /** 用户邮箱可点击(emit userClick),仅在有弹窗承接的使用方开启 */
      userClickable?: boolean
      /** 列设置:仅显示这些 key 的列;不传则全量 */
      visibleColumnKeys?: string[]
      /** 嵌入统一卡片内使用：去掉自身卡片外观 */
      flat?: boolean
    }

    interface Emits {
      (e: 'openErrorDetail', id: string): void
      (e: 'update:page', value: number): void
      (e: 'update:pageSize', value: number): void
      (e: 'ipGeoBatchFailed'): void
      (e: 'sort', sortBy: string, sortOrder: 'asc' | 'desc'): void
      (e: 'userClick', userId: string, email?: string): void
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<Emits>()

    function onSort(key: string, order: 'asc' | 'desc') {
      emit('sort', mapErrorSortKey(key), order)
    }

    const getStatusClass = statusCodeBadgeClass

    function formatSmartMessage(msg: string): string {
      if (!msg) return ''

      if (msg.startsWith('{') || msg.startsWith('[')) {
        try {
          const obj = JSON.parse(msg)
          if (obj?.error?.message) return String(obj.error.message)
          if (obj?.message) return String(obj.message)
          if (obj?.detail) return String(obj.detail)
          if (typeof obj === 'object') return JSON.stringify(obj).substring(0, 150)
        } catch {
          // ignore parse error
        }
      }

      if (msg.includes('context deadline exceeded'))
        return t('admin.ops.errorLog.commonErrors.contextDeadlineExceeded')
      if (msg.includes('connection refused')) return t('admin.ops.errorLog.commonErrors.connectionRefused')
      if (msg.toLowerCase().includes('rate limit')) return t('admin.ops.errorLog.commonErrors.rateLimit')

      return msg.length > 200 ? msg.substring(0, 200) + '...' : msg
    }

    const $ = ui.bindings({
      emit,
      columns,
      onSort,
      formatDateTime,
      getTypeBadge,
      t,
      hasModelMapping,
      displayModel,
      mapErrorCategory,
      getStatusClass,
      getSeverityClass,
      formatRequestType,
      formatSmartMessage,
    })
    return () => (
      <div className="views-admin-ops-components-ops-error-log-table__panel">
        {
          <div
            {...ui.dom({
              className: [
                'views-admin-ops-components-ops-error-log-table__panel-2',
                ctx.props.flat ? '' : 'card',
              ],
            })}
          >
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
                  onRowClick: (row: any) => $.emit('openErrorDetail', row.id),
                  slots: {
                    'cell-created_at': ({ row }: any) => (
                      <span
                        {...ui.dom({
                          className: 'views-admin-ops-components-ops-error-log-table__text',
                          title: row.request_id || row.client_request_id,
                        })}
                      >
                        {ui.text($.formatDateTime(row.created_at))}
                      </span>
                    ),
                    'cell-type': ({ row }: any) => (
                      <span
                        {...ui.dom({
                          className: [
                            'views-admin-ops-components-ops-error-log-table__text-2',
                            $.getTypeBadge(row).className,
                          ],
                        })}
                      >
                        {ui.text($.getTypeBadge(row).label)}
                      </span>
                    ),
                    'cell-endpoint': ({ row }: any) => (
                      <div className="views-admin-ops-components-ops-error-log-table__panel-3">
                        {
                          <div className="views-admin-ops-components-ops-error-log-table__panel-4">
                            {
                              <span className="views-admin-ops-components-ops-error-log-table__text-3">
                                {ui.text($.t('usage.inbound'))}
                                {':'}
                              </span>
                            }
                            {
                              <span className="views-admin-ops-components-ops-error-log-table__text-4">
                                {ui.text(row.inbound_endpoint?.trim() || '-')}
                              </span>
                            }
                          </div>
                        }
                        {row.upstream_endpoint ? (
                          <div className="views-admin-ops-components-ops-error-log-table__panel-4">
                            {
                              <span className="views-admin-ops-components-ops-error-log-table__text-3">
                                {ui.text($.t('usage.upstream'))}
                                {':'}
                              </span>
                            }
                            {
                              <span className="views-admin-ops-components-ops-error-log-table__text-4">
                                {ui.text(row.upstream_endpoint?.trim() || '-')}
                              </span>
                            }
                          </div>
                        ) : null}
                      </div>
                    ),
                    'cell-platform': ({ row }: any) => (
                      <span className="views-admin-ops-components-ops-error-log-table__text-5">
                        {ui.text(row.platform || '-')}
                      </span>
                    ),
                    'cell-model': ({ row }: any) =>
                      $.hasModelMapping(row) ? (
                        <div className="views-admin-ops-components-ops-error-log-table__panel-5">
                          {
                            <div className="views-admin-ops-components-ops-error-log-table__panel-6">
                              {ui.text(row.requested_model)}
                            </div>
                          }
                          {
                            <div className="views-admin-ops-components-ops-error-log-table__panel-7">
                              {
                                <span className="views-admin-ops-components-ops-error-log-table__text-6">
                                  {'↳'}
                                </span>
                              }
                              {ui.text(row.upstream_model)}
                            </div>
                          }
                        </div>
                      ) : $.displayModel(row) ? (
                        <span className="views-admin-ops-components-ops-error-log-table__text-7">
                          {ui.text($.displayModel(row))}
                        </span>
                      ) : (
                        <span className="views-admin-ops-components-ops-error-log-table__text-8">{'-'}</span>
                      ),
                    'cell-group': ({ row }: any) =>
                      row.group_id ? (
                        <span
                          {...ui.dom({
                            className: 'views-admin-ops-components-ops-error-log-table__text-9',
                            title: $.t('admin.ops.errorLog.id') + ' ' + row.group_id,
                          })}
                        >
                          {ui.text(row.group_name || '#' + row.group_id)}
                        </span>
                      ) : (
                        <span className="views-admin-ops-components-ops-error-log-table__text-8">{'-'}</span>
                      ),
                    'cell-user': ({ row }: any) =>
                      row.user_id ? (
                        <div className="views-admin-ops-components-ops-error-log-table__panel-8">
                          {ctx.props.userClickable && row.user_email ? (
                            <button
                              {...ui.dom({
                                className: 'views-admin-ops-components-ops-error-log-table__action',
                                title: $.t('admin.usage.clickToViewBalance'),
                                onClick: ui.event(['stop'], () => {
                                  $.emit('userClick', row.user_id, row.user_email)
                                }),
                              })}
                            >
                              {ui.text(row.user_email)}
                            </button>
                          ) : (
                            <span className="views-admin-ops-components-ops-error-log-table__text-10">
                              {ui.text(row.user_email || '-')}
                            </span>
                          )}
                          {
                            <span className="views-admin-ops-components-ops-error-log-table__text-11">
                              {'#'}
                              {ui.text(row.user_id)}
                            </span>
                          }
                        </div>
                      ) : (
                        <span className="views-admin-ops-components-ops-error-log-table__text-8">{'-'}</span>
                      ),
                    'cell-api_key': ({ row }: any) =>
                      row.api_key_id || row.api_key_name ? (
                        <div className="views-admin-ops-components-ops-error-log-table__panel-8">
                          {
                            <span className="views-admin-ops-components-ops-error-log-table__text-12">
                              {ui.text(row.api_key_name || '#' + row.api_key_id)}
                            </span>
                          }
                          {row.api_key_deleted ? (
                            <span className="views-admin-ops-components-ops-error-log-table__text-13">
                              {ui.text($.t('admin.ops.errorLog.keyDeletedBadge'))}
                            </span>
                          ) : null}
                        </div>
                      ) : (
                        <span className="views-admin-ops-components-ops-error-log-table__text-8">{'-'}</span>
                      ),
                    'cell-account': ({ row }: any) =>
                      row.account_id ? (
                        <span
                          {...ui.dom({
                            className: 'views-admin-ops-components-ops-error-log-table__text-5',
                            title: $.t('admin.ops.errorLog.accountId') + ' ' + row.account_id,
                          })}
                        >
                          {ui.text(row.account_name || '#' + row.account_id)}
                        </span>
                      ) : (
                        <span className="views-admin-ops-components-ops-error-log-table__text-8">{'-'}</span>
                      ),
                    'cell-category': ({ row }: any) => (
                      <span className="views-admin-ops-components-ops-error-log-table__text-5">
                        {ui.text($.t('usage.errors.categories.' + $.mapErrorCategory(row.phase, row.type)))}
                      </span>
                    ),
                    'cell-status': ({ row }: any) => (
                      <div className="views-admin-ops-components-ops-error-log-table__panel-9">
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'views-admin-ops-components-ops-error-log-table__text-2',
                                $.getStatusClass(row.status_code),
                              ],
                            })}
                          >
                            {ui.text(row.status_code)}
                          </span>
                        }
                        {row.severity ? (
                          <span
                            {...ui.dom({
                              className: [
                                'views-admin-ops-components-ops-error-log-table__text-18',
                                $.getSeverityClass(row.severity),
                              ],
                            })}
                          >
                            {ui.text(row.severity)}
                          </span>
                        ) : null}
                        {row.request_type != null && row.request_type > 0 ? (
                          <span className="views-admin-ops-components-ops-error-log-table__text-14">
                            {ui.text($.formatRequestType(row.request_type))}
                          </span>
                        ) : null}
                      </div>
                    ),
                    'cell-message': ({ row }: any) =>
                      row.message ? (
                        <span
                          {...ui.dom({
                            className: 'views-admin-ops-components-ops-error-log-table__text-15',
                            title: row.message,
                          })}
                        >
                          {ui.text($.formatSmartMessage(row.message) || '-')}
                        </span>
                      ) : (
                        <span className="views-admin-ops-components-ops-error-log-table__text-8">{'-'}</span>
                      ),
                    'cell-user_agent': ({ row }: any) =>
                      row.user_agent ? (
                        <span
                          {...ui.dom({
                            className: 'views-admin-ops-components-ops-error-log-table__text-16',
                            title: row.user_agent,
                          })}
                        >
                          {ui.text(row.user_agent)}
                        </span>
                      ) : (
                        <span className="views-admin-ops-components-ops-error-log-table__text-8">{'-'}</span>
                      ),
                    'cell-client_ip': ({ row }: any) => (
                      <div {...ui.dom({ onClick: ui.event(['stop'], () => {}) })}>
                        {row.client_ip ? (
                          <div>
                            {
                              <span className="views-admin-ops-components-ops-error-log-table__text-17">
                                {ui.text(row.client_ip)}
                              </span>
                            }
                            {<IpGeoCell {...ui.props({ ip: row.client_ip })} />}
                          </div>
                        ) : (
                          <span className="views-admin-ops-components-ops-error-log-table__text-8">
                            {'-'}
                          </span>
                        )}
                      </div>
                    ),
                    'cell-actions': ({ row }: any) => (
                      <button
                        {...ui.dom({
                          type: 'button',
                          className: 'views-admin-ops-components-ops-error-log-table__action-2',
                          title: $.t('admin.ops.errorLog.details'),
                          onClick: ui.event(['stop'], () => {
                            $.emit('openErrorDetail', row.id)
                          }),
                        })}
                      >
                        {
                          <svg
                            className="views-admin-ops-components-ops-error-log-table__icon"
                            fill="none"
                            stroke="currentColor"
                            viewBox="0 0 24 24"
                          >
                            {
                              <path
                                {...ui.dom({
                                  strokeLinecap: 'round',
                                  strokeLinejoin: 'round',
                                  strokeWidth: '2',
                                  d: 'M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z',
                                })}
                              />
                            }
                          </svg>
                        }
                      </button>
                    ),
                    empty: () => (
                      <EmptyState {...ui.props({ message: $.t('admin.ops.errorLog.noErrors') })} />
                    ),
                  },
                })}
              />
            }
          </div>
        }
        {
          <div className="views-admin-ops-components-ops-error-log-table__panel-10">
            {ctx.props.total > 0 ? (
              <Pagination
                {...ui.props({
                  total: ctx.props.total,
                  page: ctx.props.page,
                  pageSize: ctx.props.pageSize,
                  onUpdatePage: ($event: any) => {
                    $.emit('update:page', $event)
                  },
                  onUpdatePageSize: ($event: any) => {
                    $.emit('update:pageSize', $event)
                  },
                })}
              />
            ) : null}
          </div>
        }
      </div>
    )
  },
)

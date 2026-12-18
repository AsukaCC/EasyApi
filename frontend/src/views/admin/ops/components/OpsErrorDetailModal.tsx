import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Icon from '@/components/icons/Icon'
import { useAppStore } from '@/stores'
import { opsAPI, type OpsErrorDetail } from '@/api/admin/ops'
import { formatDateTime } from '@/utils/format'
import { resolvePrimaryResponseBody, resolveUpstreamPayload } from '../utils/errorDetailResponse'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsErrorDetailModal',
  ['show', 'errorId', 'errorType'],
  ['onUpdateShow'],
  ['show'],
  (ctx) => {
    interface Props {
      show: boolean
      errorId: string | null
      errorType?: 'request' | 'upstream'
    }

    interface Emits {
      (e: 'update:show', value: boolean): void
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<Emits>()

    const { t } = useI18n()
    const appStore = useAppStore()

    const loading = ref(false)
    const detail = ref<OpsErrorDetail | null>(null)

    const showUpstreamList = computed(() => props.errorType === 'request')

    const requestId = computed(() => detail.value?.request_id || detail.value?.client_request_id || '')

    const primaryResponseBody = computed(() => {
      return resolvePrimaryResponseBody(detail.value, props.errorType)
    })

    const title = computed(() => {
      if (!props.errorId) return t('admin.ops.errorDetail.title')
      return t('admin.ops.errorDetail.titleWithId', { id: String(props.errorId) })
    })

    const emptyText = computed(() => t('admin.ops.errorDetail.noErrorSelected'))

    function isUpstreamError(d: OpsErrorDetail | null): boolean {
      if (!d) return false
      const phase = String(d.phase || '').toLowerCase()
      const owner = String(d.error_owner || '').toLowerCase()
      return phase === 'upstream' && owner === 'provider'
    }

    function formatRequestTypeLabel(type: number | null | undefined): string {
      switch (type) {
        case 1:
          return t('admin.ops.errorDetail.requestTypeSync')
        case 2:
          return t('admin.ops.errorDetail.requestTypeStream')
        case 3:
          return t('admin.ops.errorDetail.requestTypeWs')
        default:
          return t('admin.ops.errorDetail.requestTypeUnknown')
      }
    }

    function hasModelMapping(d: OpsErrorDetail | null): boolean {
      if (!d) return false
      const requested = String(d.requested_model || '').trim()
      const upstream = String(d.upstream_model || '').trim()
      return !!requested && !!upstream && requested !== upstream
    }

    function displayModel(d: OpsErrorDetail | null): string {
      if (!d) return ''
      const upstream = String(d.upstream_model || '').trim()
      if (upstream) return upstream
      const requested = String(d.requested_model || '').trim()
      if (requested) return requested
      return String(d.model || '').trim()
    }

    const correlatedUpstream = ref<OpsErrorDetail[]>([])
    const correlatedUpstreamLoading = ref(false)

    const correlatedUpstreamErrors = computed<OpsErrorDetail[]>(() => correlatedUpstream.value)

    const expandedUpstreamDetailIds = ref(new Set<string>())

    function getUpstreamResponsePreview(ev: OpsErrorDetail): string {
      const upstreamPayload = resolveUpstreamPayload(ev)
      if (upstreamPayload) return upstreamPayload
      return String(ev.error_body || '').trim()
    }

    function toggleUpstreamDetail(id: string) {
      const next = new Set(expandedUpstreamDetailIds.value)
      if (next.has(id)) next.delete(id)
      else next.add(id)
      expandedUpstreamDetailIds.value = next
    }

    async function fetchCorrelatedUpstreamErrors(requestErrorId: string) {
      correlatedUpstreamLoading.value = true
      try {
        const res = await opsAPI.listRequestErrorUpstreamErrors(
          requestErrorId,
          { page: 1, page_size: 100, view: 'all' },
          { include_detail: true },
        )
        correlatedUpstream.value = res.items || []
      } catch (err) {
        console.error('[OpsErrorDetailModal] Failed to load correlated upstream errors', err)
        correlatedUpstream.value = []
      } finally {
        correlatedUpstreamLoading.value = false
      }
    }

    function close() {
      emit('update:show', false)
    }

    function prettyJSON(raw?: string): string {
      if (!raw) return 'N/A'
      try {
        return JSON.stringify(JSON.parse(raw), null, 2)
      } catch {
        return raw
      }
    }

    async function fetchDetail(id: string) {
      loading.value = true
      try {
        const kind = props.errorType || (detail.value?.phase === 'upstream' ? 'upstream' : 'request')
        const d =
          kind === 'upstream'
            ? await opsAPI.getUpstreamErrorDetail(id)
            : await opsAPI.getRequestErrorDetail(id)
        detail.value = d
      } catch (err: any) {
        detail.value = null
        appStore.showError(err?.message || t('admin.ops.failedToLoadErrorDetail'))
      } finally {
        loading.value = false
      }
    }

    watch(
      () => [props.show, props.errorId] as const,
      ([show, id]) => {
        if (!show) {
          detail.value = null
          return
        }
        if (id) {
          expandedUpstreamDetailIds.value = new Set()
          fetchDetail(id)
          if (props.errorType === 'request') {
            fetchCorrelatedUpstreamErrors(id)
          } else {
            correlatedUpstream.value = []
          }
        }
      },
      { immediate: true },
    )

    const statusClass = computed(() => {
      const code = detail.value?.status_code ?? 0
      if (code >= 500) return 'views-admin-ops-components-ops-error-detail-modal__state'
      if (code === 429) return 'views-admin-ops-components-ops-error-detail-modal__state-2'
      if (code >= 400) return 'views-admin-ops-components-ops-error-detail-modal__state-3'
      return 'views-admin-ops-components-ops-error-detail-modal__state-4'
    })

    const $ = ui.bindings({
      title,
      close,
      t,
      loading,
      emptyText,
      detail,
      requestId,
      formatDateTime,
      isUpstreamError,
      hasModelMapping,
      displayModel,
      statusClass,
      formatRequestTypeLabel,
      prettyJSON,
      primaryResponseBody,
      correlatedUpstreamLoading,
      correlatedUpstreamErrors,
      getUpstreamResponsePreview,
      toggleUpstreamDetail,
      expandedUpstreamDetailIds,
      showUpstreamList,
    })
    return () => (
      <BaseDialog
        {...ui.props({
          show: ctx.props.show,
          title: $.title,
          width: 'full',
          closeOnClickOutside: true,
          onClose: $.close,
        })}
      >
        {$.loading ? (
          <div className="views-admin-ops-components-ops-error-detail-modal__panel">
            {
              <div className="views-admin-ops-components-ops-error-detail-modal__panel-2">
                {<div className="views-admin-ops-components-ops-error-detail-modal__panel-3" />}
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-4">
                    {ui.text($.t('admin.ops.errorDetail.loading'))}
                  </div>
                }
              </div>
            }
          </div>
        ) : !$.detail ? (
          <div className="views-admin-ops-components-ops-error-detail-modal__panel-5">
            {ui.text($.emptyText)}
          </div>
        ) : (
          <div className="views-admin-ops-components-ops-error-detail-modal__panel-6 card-body">
            {
              <div className="views-admin-ops-components-ops-error-detail-modal__panel-7">
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.requestId'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-10">
                        {ui.text($.requestId || '—')}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.time'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-11">
                        {ui.text($.formatDateTime($.detail.created_at))}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text(
                          $.isUpstreamError($.detail)
                            ? $.t('admin.ops.errorDetail.account')
                            : $.t('admin.ops.errorDetail.user'),
                        )}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-11">
                        {$.isUpstreamError($.detail)
                          ? ui.text(
                              $.detail.account_name ||
                                ($.detail.account_id != null ? String($.detail.account_id) : '—'),
                            )
                          : ui.text(
                              $.detail.user_email ||
                                ($.detail.user_id != null ? String($.detail.user_id) : '—'),
                            )}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.platform'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-11">
                        {ui.text($.detail.platform || '—')}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.group'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-11">
                        {ui.text(
                          $.detail.group_name ||
                            ($.detail.group_id != null ? String($.detail.group_id) : '—'),
                        )}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.model'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-11">
                        {$.hasModelMapping($.detail) ? (
                          <>
                            {
                              <span className="views-admin-ops-components-ops-error-detail-modal__text">
                                {ui.text($.detail.requested_model)}
                              </span>
                            }
                            {
                              <span className="views-admin-ops-components-ops-error-detail-modal__text-2">
                                {'→'}
                              </span>
                            }
                            {
                              <span className="views-admin-ops-components-ops-error-detail-modal__text-3">
                                {ui.text($.detail.upstream_model)}
                              </span>
                            }
                          </>
                        ) : (
                          ui.text($.displayModel($.detail) || '—')
                        )}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.inboundEndpoint'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-10">
                        {ui.text($.detail.inbound_endpoint || '—')}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.upstreamEndpoint'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-10">
                        {ui.text($.detail.upstream_endpoint || '—')}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.status'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-12">
                        {
                          <span
                            {...ui.dom({
                              className: [
                                'views-admin-ops-components-ops-error-detail-modal__text-7',
                                $.statusClass,
                              ],
                            })}
                          >
                            {ui.text($.detail.status_code)}
                          </span>
                        }
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.requestType'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-11">
                        {ui.text($.formatRequestTypeLabel($.detail.request_type))}
                      </div>
                    }
                  </div>
                }
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.message'))}
                      </div>
                    }
                    {
                      <div
                        {...ui.dom({
                          className: 'views-admin-ops-components-ops-error-detail-modal__panel-13',
                          title: $.detail.message,
                        })}
                      >
                        {ui.text($.detail.message || '—')}
                      </div>
                    }
                  </div>
                }
                {$.detail.api_key_prefix ? (
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-8">
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-9">
                        {ui.text($.t('admin.ops.errorDetail.apiKeyPrefix'))}
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-14">
                        {ui.text($.detail.api_key_prefix)}
                      </div>
                    }
                  </div>
                ) : null}
              </div>
            }
            {
              <div className="views-admin-ops-components-ops-error-detail-modal__panel-15 card-body">
                {
                  <h3 className="views-admin-ops-components-ops-error-detail-modal__heading">
                    {ui.text($.t('admin.ops.errorDetail.responseBody'))}
                  </h3>
                }
                {
                  <pre className="views-admin-ops-components-ops-error-detail-modal__pre">
                    {<code>{ui.text($.prettyJSON($.primaryResponseBody || ''))}</code>}
                  </pre>
                }
              </div>
            }
            {$.showUpstreamList ? (
              <div className="views-admin-ops-components-ops-error-detail-modal__panel-15 card-body">
                {
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-16">
                    {
                      <h3 className="views-admin-ops-components-ops-error-detail-modal__heading">
                        {ui.text($.t('admin.ops.errorDetails.upstreamErrors'))}
                      </h3>
                    }
                    {$.correlatedUpstreamLoading ? (
                      <div className="views-admin-ops-components-ops-error-detail-modal__panel-17">
                        {ui.text($.t('common.loading'))}
                      </div>
                    ) : null}
                  </div>
                }
                {!$.correlatedUpstreamLoading && !$.correlatedUpstreamErrors.length ? (
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-18">
                    {ui.text($.t('common.noData'))}
                  </div>
                ) : (
                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-19">
                    {ui.list($.correlatedUpstreamErrors, (ev, idx) => (
                      <div
                        key={ev.id}
                        className="views-admin-ops-components-ops-error-detail-modal__panel-20"
                      >
                        {
                          <div className="views-admin-ops-components-ops-error-detail-modal__panel-16">
                            {
                              <div className="views-admin-ops-components-ops-error-detail-modal__panel-21">
                                {' #'}
                                {ui.text(idx + 1)}{' '}
                                {ev.type ? (
                                  <span className="views-admin-ops-components-ops-error-detail-modal__text-4">
                                    {ui.text(ev.type)}
                                  </span>
                                ) : null}
                              </div>
                            }
                            {
                              <div className="views-admin-ops-components-ops-error-detail-modal__panel-22">
                                {
                                  <div className="views-admin-ops-components-ops-error-detail-modal__panel-23">
                                    {ui.text(ev.status_code ?? '—')}
                                  </div>
                                }
                                {
                                  <LiquidButton
                                    {...ui.props({
                                      variant: 'ghost',
                                      type: 'button',
                                      className: 'views-admin-ops-components-ops-error-detail-modal__action',
                                      disabled: !$.getUpstreamResponsePreview(ev),
                                      title: $.getUpstreamResponsePreview(ev) ? '' : $.t('common.noData'),
                                      onClick: () => {
                                        $.toggleUpstreamDetail(ev.id)
                                      },
                                    })}
                                  >
                                    {
                                      <Icon
                                        {...ui.props({
                                          name: $.expandedUpstreamDetailIds.has(ev.id)
                                            ? 'chevronDown'
                                            : 'chevronRight',
                                          size: 'xs',
                                          strokeWidth: 2,
                                        })}
                                      />
                                    }
                                    {
                                      <span>
                                        {ui.text(
                                          $.expandedUpstreamDetailIds.has(ev.id)
                                            ? $.t('admin.ops.errorDetail.responsePreview.collapse')
                                            : $.t('admin.ops.errorDetail.responsePreview.expand'),
                                        )}
                                      </span>
                                    }
                                  </LiquidButton>
                                }
                              </div>
                            }
                          </div>
                        }
                        {
                          <div className="views-admin-ops-components-ops-error-detail-modal__panel-24">
                            {
                              <div>
                                {
                                  <span className="views-admin-ops-components-ops-error-detail-modal__text-5">
                                    {ui.text($.t('admin.ops.errorDetail.upstreamEvent.status'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span className="views-admin-ops-components-ops-error-detail-modal__text-6">
                                    {ui.text(ev.status_code ?? '—')}
                                  </span>
                                }
                              </div>
                            }
                            {
                              <div>
                                {
                                  <span className="views-admin-ops-components-ops-error-detail-modal__text-5">
                                    {ui.text($.t('admin.ops.errorDetail.upstreamEvent.requestId'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span className="views-admin-ops-components-ops-error-detail-modal__text-6">
                                    {ui.text(ev.request_id || ev.client_request_id || '—')}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        }
                        {ev.message ? (
                          <div className="views-admin-ops-components-ops-error-detail-modal__panel-25">
                            {ui.text(ev.message)}
                          </div>
                        ) : null}
                        {$.expandedUpstreamDetailIds.has(ev.id) ? (
                          <pre className="views-admin-ops-components-ops-error-detail-modal__pre-2">
                            {<code>{ui.text($.prettyJSON($.getUpstreamResponsePreview(ev)))}</code>}
                          </pre>
                        ) : null}
                      </div>
                    ))}
                  </div>
                )}
              </div>
            ) : null}
          </div>
        )}
      </BaseDialog>
    )
  },
)

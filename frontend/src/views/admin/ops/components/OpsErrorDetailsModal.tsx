import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import OpsErrorLogTable from './OpsErrorLogTable'
import { opsAPI, type OpsErrorLog } from '@/api/admin/ops'
import { buildOpsErrorTimeParams } from '../utils/opsErrorParams'
import './OpsErrorDetailsModal.css'

import * as ui from '@/ui/view'

export default ui.view(
  'OpsErrorDetailsModal',
  ['show', 'timeRange', 'customStartTime', 'customEndTime', 'platform', 'groupId', 'errorType'],
  ['onUpdateShow', 'onOpenErrorDetail'],
  ['show'],
  (ctx) => {
    interface Props {
      show: boolean
      timeRange: string
      customStartTime?: string | null
      customEndTime?: string | null
      platform?: string
      groupId?: string | null
      errorType: 'request' | 'upstream'
    }

    const props = ctx.inputs<Props>()
    const emit = ctx.events<{
      (e: 'update:show', value: boolean): void
      (e: 'openErrorDetail', errorId: string): void
    }>()

    const { t } = useI18n()

    const loading = ref(false)
    const rows = ref<OpsErrorLog[]>([])
    const total = ref(0)
    const page = ref(1)
    const pageSize = ref(10)

    const q = ref('')
    const statusCode = ref<number | 'other' | null>(null)
    const phase = ref<string>('')
    const errorOwner = ref<string>('')
    const viewMode = ref<'errors' | 'excluded' | 'all'>('errors')

    const modalTitle = computed(() => {
      return props.errorType === 'upstream'
        ? t('admin.ops.errorDetails.upstreamErrors')
        : t('admin.ops.errorDetails.requestErrors')
    })

    const statusCodeSelectOptions = computed(() => {
      const codes = [400, 401, 403, 404, 409, 422, 429, 500, 502, 503, 504, 529]
      return [
        { value: null, label: t('common.all') },
        ...codes.map((c) => ({ value: c, label: String(c) })),
        { value: 'other', label: t('admin.ops.errorDetails.statusCodeOther') || 'Other' },
      ]
    })

    const ownerSelectOptions = computed(() => {
      return [
        { value: '', label: t('common.all') },
        { value: 'provider', label: t('admin.ops.errorDetails.owner.provider') || 'provider' },
        { value: 'client', label: t('admin.ops.errorDetails.owner.client') || 'client' },
        { value: 'platform', label: t('admin.ops.errorDetails.owner.platform') || 'platform' },
      ]
    })

    const viewModeSelectOptions = computed(() => {
      return [
        { value: 'errors', label: t('admin.ops.errorDetails.viewErrors') || 'errors' },
        { value: 'excluded', label: t('admin.ops.errorDetails.viewExcluded') || 'excluded' },
        { value: 'all', label: t('common.all') },
      ]
    })

    const phaseSelectOptions = computed(() => {
      const options = [
        { value: '', label: t('common.all') },
        { value: 'request', label: t('admin.ops.errorDetails.phase.request') || 'request' },
        { value: 'auth', label: t('admin.ops.errorDetails.phase.auth') || 'auth' },
        { value: 'account_auth', label: t('admin.ops.errorDetails.phase.account_auth') || 'account_auth' },
        { value: 'routing', label: t('admin.ops.errorDetails.phase.routing') || 'routing' },
        { value: 'upstream', label: t('admin.ops.errorDetails.phase.upstream') || 'upstream' },
        { value: 'network', label: t('admin.ops.errorDetails.phase.network') || 'network' },
        { value: 'internal', label: t('admin.ops.errorDetails.phase.internal') || 'internal' },
      ]
      return options
    })

    function close() {
      emit('update:show', false)
    }

    const sortBy = ref('created_at')
    const sortOrder = ref<'asc' | 'desc'>('desc')

    function onSort(nextSortBy: string, nextSortOrder: 'asc' | 'desc') {
      sortBy.value = nextSortBy
      sortOrder.value = nextSortOrder
      page.value = 1
      void fetchErrorLogs()
    }

    async function fetchErrorLogs() {
      if (!props.show) return

      loading.value = true
      try {
        const params: Record<string, any> = {
          page: page.value,
          page_size: pageSize.value,
          view: viewMode.value,
          sort_by: sortBy.value,
          sort_order: sortOrder.value,
        }
        Object.assign(
          params,
          buildOpsErrorTimeParams(props.timeRange, props.customStartTime, props.customEndTime),
        )

        if (props.timeRange === 'custom') {
          if (props.customStartTime && props.customEndTime) {
            params.start_time = props.customStartTime
            params.end_time = props.customEndTime
            delete params.time_range
          } else {
            // Safety fallback: avoid sending time_range=custom (backend doesn't support it)
            params.time_range = '1h'
          }
        }

        const platform = String(props.platform || '').trim()
        if (platform) params.platform = platform
        if (props.groupId) params.group_id = props.groupId

        if (q.value.trim()) params.q = q.value.trim()
        if (statusCode.value === 'other') params.status_codes_other = '1'
        else if (typeof statusCode.value === 'number') params.status_codes = String(statusCode.value)

        const phaseVal = String(phase.value || '').trim()
        if (phaseVal) params.phase = phaseVal

        const ownerVal = String(errorOwner.value || '').trim()
        if (ownerVal) params.error_owner = ownerVal

        const res =
          props.errorType === 'upstream'
            ? await opsAPI.listUpstreamErrors(params)
            : await opsAPI.listRequestErrors(params)
        rows.value = res.items || []
        total.value = res.total || 0
      } catch (err) {
        console.error('[OpsErrorDetailsModal] Failed to fetch error logs', err)
        rows.value = []
        total.value = 0
      } finally {
        loading.value = false
      }
    }

    function resetFilters() {
      q.value = ''
      statusCode.value = null
      phase.value = props.errorType === 'upstream' ? 'upstream' : ''
      errorOwner.value = ''
      viewMode.value = 'errors'
      page.value = 1
      fetchErrorLogs()
    }

    watch(
      () => props.show,
      (open) => {
        if (!open) return
        page.value = 1
        pageSize.value = 10
        resetFilters()
      },
      { immediate: true },
    )

    watch(
      () =>
        [props.timeRange, props.customStartTime, props.customEndTime, props.platform, props.groupId] as const,
      () => {
        if (!props.show) return
        page.value = 1
        fetchErrorLogs()
      },
    )

    watch(
      () => [page.value, pageSize.value] as const,
      () => {
        if (!props.show) return
        fetchErrorLogs()
      },
    )

    let searchTimeout: number | null = null
    watch(
      () => q.value,
      () => {
        if (!props.show) return
        if (searchTimeout) window.clearTimeout(searchTimeout)
        searchTimeout = window.setTimeout(() => {
          page.value = 1
          fetchErrorLogs()
        }, 350)
      },
    )

    watch(
      () => [statusCode.value, phase.value, errorOwner.value, viewMode.value] as const,
      () => {
        if (!props.show) return
        page.value = 1
        fetchErrorLogs()
      },
    )

    const $ = ui.bindings({
      modalTitle,
      close,
      t,
      q,
      statusCode,
      statusCodeSelectOptions,
      phase,
      phaseSelectOptions,
      errorOwner,
      ownerSelectOptions,
      viewMode,
      viewModeSelectOptions,
      resetFilters,
      total,
      rows,
      loading,
      page,
      pageSize,
      emit,
      onSort,
    })
    return () => (
      <BaseDialog
        {...ui.props({ show: ctx.props.show, title: $.modalTitle, width: 'full', onClose: $.close })}
      >
        {
          <div className="views-admin-ops-components-ops-error-details-modal__panel">
            {
              <div className="views-admin-ops-components-ops-error-details-modal__panel-2">
                {
                  <div className="views-admin-ops-components-ops-error-details-modal__panel-3">
                    {
                      <div className="views-admin-ops-components-ops-error-details-modal__panel-4 compact-select">
                        {
                          <div className="views-admin-ops-components-ops-error-details-modal__panel-5">
                            {
                              <div className="views-admin-ops-components-ops-error-details-modal__panel-6">
                                {
                                  <svg
                                    className="views-admin-ops-components-ops-error-details-modal__icon"
                                    fill="none"
                                    viewBox="0 0 24 24"
                                    stroke="currentColor"
                                  >
                                    {
                                      <path
                                        {...ui.dom({
                                          strokeLinecap: 'round',
                                          strokeLinejoin: 'round',
                                          strokeWidth: '2.5',
                                          d: 'M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z',
                                        })}
                                      />
                                    }
                                  </svg>
                                }
                              </div>
                            }
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    type: 'text',
                                    className: 'views-admin-ops-components-ops-error-details-modal__field',
                                    placeholder: $.t('admin.ops.errorDetails.searchPlaceholder'),
                                  },
                                  ui.control(
                                    'input',
                                    'text',
                                    $.q,
                                    ($next: any) => {
                                      $.q = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                          </div>
                        }
                      </div>
                    }
                    {
                      <div className="compact-select">
                        {
                          <Select
                            {...ui.props({
                              modelValue: $.statusCode,
                              options: $.statusCodeSelectOptions,
                              onUpdateModelValue: ($event: any) => {
                                $.statusCode = $event as any
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div className="compact-select">
                        {
                          <Select
                            {...ui.props({
                              modelValue: $.phase,
                              options: $.phaseSelectOptions,
                              onUpdateModelValue: ($event: any) => {
                                $.phase = String($event ?? '')
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div className="compact-select">
                        {
                          <Select
                            {...ui.props({
                              modelValue: $.errorOwner,
                              options: $.ownerSelectOptions,
                              onUpdateModelValue: ($event: any) => {
                                $.errorOwner = String($event ?? '')
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div className="compact-select">
                        {
                          <Select
                            {...ui.props({
                              modelValue: $.viewMode,
                              options: $.viewModeSelectOptions,
                              onUpdateModelValue: ($event: any) => {
                                $.viewMode = $event as any
                              },
                            })}
                          />
                        }
                      </div>
                    }
                    {
                      <div className="views-admin-ops-components-ops-error-details-modal__panel-7">
                        {
                          <LiquidButton
                            {...ui.props({
                              variant: 'ghost',
                              type: 'button',
                              className: 'views-admin-ops-components-ops-error-details-modal__action',
                              onClick: $.resetFilters,
                            })}
                          >
                            {ui.text($.t('common.reset'))}
                          </LiquidButton>
                        }
                      </div>
                    }
                  </div>
                }
              </div>
            }
            {
              <div className="views-admin-ops-components-ops-error-details-modal__panel-8">
                {
                  <div className="views-admin-ops-components-ops-error-details-modal__panel-9">
                    {ui.text($.t('admin.ops.errorDetails.total'))} {ui.text($.total)}
                  </div>
                }
                {
                  <OpsErrorLogTable
                    {...ui.props({
                      className: 'views-admin-ops-components-ops-error-details-modal__ops-error-log-table',
                      rows: $.rows,
                      total: $.total,
                      loading: $.loading,
                      page: $.page,
                      pageSize: $.pageSize,
                      onOpenErrorDetail: ($event: any) => {
                        $.emit('openErrorDetail', $event)
                      },
                      onSort: $.onSort,
                      onUpdatePage: ($event: any) => {
                        $.page = $event
                      },
                      onUpdatePageSize: ($event: any) => {
                        $.pageSize = $event
                      },
                    })}
                  />
                }
              </div>
            }
          </div>
        }
      </BaseDialog>
    )
  },
)

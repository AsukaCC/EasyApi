import { readListPage } from '@/composables/usePageRequest'
import { useListColumns } from '@/composables/useListColumns'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import { computed, onBeforeUnmount, ref, watch } from '@/ui/state'
import DataTable from '@/components/common/DataTable'
import type { Column } from '@/components/common/types'
import { useI18n } from '@/i18n'
import TrafficRequestDialog from '../../gateway/TrafficRequestDialog'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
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
  ['modelValue', 'timeRange', 'customStartTime', 'customEndTime', 'preset', 'platform', 'groupId'],
  ['onUpdateModelValue', 'onOpenErrorDetail'],
  ['modelValue'],
  (ctx) => {
    interface Props {
      modelValue: boolean
      timeRange: string
      customStartTime?: string
      customEndTime?: string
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

    const loading = ref(false)
    const selected = ref<OpsRequestDetail | null>(null)
    const items = ref<OpsRequestDetail[]>([])
    const total = ref(0)
    const page = ref(1)
    const sizes = getPageSizePreferences(100)
    const pageSize = ref(sizes.pageSize)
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
      if (props.timeRange === 'custom' && props.customStartTime && props.customEndTime) {
        return formatDateTime(props.customStartTime) + ' – ' + formatDateTime(props.customEndTime)
      }
      const minutes = parseTimeRangeMinutes(props.timeRange)
      if (minutes >= 60) return t('admin.ops.requestDetails.rangeHours', { n: Math.round(minutes / 60) })
      return t('admin.ops.requestDetails.rangeMinutes', { n: minutes })
    })

    function buildTimeParams(): Pick<OpsRequestDetailsParams, 'start_time' | 'end_time'> {
      if (props.timeRange === 'custom' && props.customStartTime && props.customEndTime) {
        return { start_time: props.customStartTime, end_time: props.customEndTime }
      }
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

        const res = await readListPage(page.value,
          page => opsAPI.listRequestDetails({ ...params, page }),
          () => version === requestVersion && props.modelValue,
        )
        if (version !== requestVersion || !props.modelValue) return
        page.value = res.page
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
          fetchData()
        } else {
          requestVersion++
          accountNames.value = new Map()
        }
      },
      { immediate: true },
    )

    watch(
      () => [
        props.timeRange,
        props.customStartTime,
        props.customEndTime,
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

    const display = useListColumns<Column>('runtime-requests', () => [
      { key: 'created_at', label: t('admin.ops.requestDetails.table.time'), formatter: formatDateTime },
      { key: 'kind', label: t('admin.ops.requestDetails.table.kind') },
      {
        key: 'platform',
        label: t('admin.ops.requestDetails.table.platform'),
        formatter: (value) => (value || 'unknown').toUpperCase(),
      },
      { key: 'model', label: t('admin.ops.requestDetails.table.model') },
      {
        key: 'duration_ms',
        label: t('admin.ops.requestDetails.table.duration'),
        align: 'end',
        formatter: (value) => typeof value === 'number' ? `${value} ms` : '-',
      },
      {
        key: 'status_code',
        label: t('admin.ops.requestDetails.table.status'),
        formatter: (value) => String(value ?? '-'),
      },
      { key: 'request_id', label: t('admin.ops.requestDetails.table.requestId') },
      { key: 'actions', label: t('admin.ops.requestDetails.table.actions') },
    ])

    return () => (
      <>
      <BaseDialog
        show={props.modelValue}
        title={props.preset.title || t('admin.ops.requestDetails.title')}
        width="full"
        onClose={close}
      >
        <div className="flex h-full min-h-0 flex-col">
          <div className="mb-4 flex shrink-0 items-center justify-between gap-2">
            <span className="text-xs text-muted-foreground">
              {t('admin.ops.requestDetails.rangeLabel', { range: rangeLabel.value })}
            </span>
            <div className="flex items-center gap-2">
              {display.picker()}
              <LiquidButton variant="outline" size="sm" type="button" onClick={fetchData}>
                {t('common.refresh')}
              </LiquidButton>
            </div>
          </div>
          <div className="flex min-h-0 flex-1 flex-col overflow-auto">
            {/* Request IDs may repeat or be absent; retain DataTable's index fallback. */}
            <DataTable
              columns={display.columns.value}
              data={items.value}
              loading={loading.value}
              virtualizeThreshold={Number.POSITIVE_INFINITY}
              stickyFirstColumn={false}
              expandableActions={false}
              slots={{
                empty: () => (
                  <div className="text-center text-sm">
                    <p className="font-medium">{t('admin.ops.requestDetails.empty')}</p>
                    <p className="mt-1 text-xs text-muted-foreground">{t('admin.ops.requestDetails.emptyHint')}</p>
                  </div>
                ),
                'cell-kind': ({ row }: { row: OpsRequestDetail }) => (
                  <LiquidBadge size="sm" variant={row.kind === 'error' ? 'destructive' : 'success'}>
                    {row.kind === 'error'
                      ? t('admin.ops.requestDetails.kind.error')
                      : t('admin.ops.requestDetails.kind.success')}
                  </LiquidBadge>
                ),
                'cell-model': ({ row }: { row: OpsRequestDetail }) => (
                  <span className="block max-w-60">
                    <span className="block truncate font-semibold" title={row.model || ''}>{row.model || '-'}</span>
                    <span className="block truncate text-xs text-muted-foreground" title={row.account_id || ''}>
                      {accountLabel(row.account_id)}
                    </span>
                  </span>
                ),
                'cell-request_id': ({ row }: { row: OpsRequestDetail }) => row.request_id ? (
                  <span className="flex min-w-0 items-center gap-2">
                    <span className="max-w-48 truncate font-mono text-xs" title={row.request_id}>
                      {row.request_id}
                    </span>
                    <LiquidButton variant="ghost" size="sm" onClick={() => handleCopyRequestId(row.request_id)}>
                      {t('admin.ops.requestDetails.copy')}
                    </LiquidButton>
                  </span>
                ) : '-',
                'cell-actions': ({ row }: { row: OpsRequestDetail }) => row.kind === 'error' && row.error_id ? (
                  <LiquidButton variant="ghost" size="sm" onClick={() => openErrorDetail(row.error_id)}>
                    {t('admin.ops.requestDetails.viewError')}
                  </LiquidButton>
                ) : row.kind === 'success' && row.request_id ? (
                    <LiquidButton variant="ghost" size="sm" onClick={() => { selected.value = row }}>
                      {t('gatewayTraffic.detail')}
                    </LiquidButton>
                  ) : '-',
              }}
            />
          </div>
          {total.value > 0 && (
            <Pagination
              total={total.value}
              page={page.value}
              pageSize={pageSize.value}
              pageSizeOptions={sizes.pageSizes}
              onUpdatePage={handlePageChange}
              onUpdatePageSize={handlePageSizeChange}
            />
          )}
        </div>
      </BaseDialog>
      {selected.value && <TrafficRequestDialog lookup={selected.value} onClose={() => { selected.value = null }} />}
      </>
    )
  },
)

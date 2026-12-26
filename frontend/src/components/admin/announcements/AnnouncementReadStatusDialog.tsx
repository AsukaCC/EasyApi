import { readListPage } from '@/composables/usePageRequest'
import { useListColumns } from '@/composables/useListColumns'
import SearchInput from '@/components/common/SearchInput'
import ListPage from '@/components/layout/ListPage'
import { LiquidButton, LiquidBadge } from '@/components/liquid'
import { onUnmounted, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import { formatDateTime, formatPoints } from '@/utils/format'
import type { AnnouncementUserReadStatus } from '@/types'
import type { Column } from '@/components/common/types'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import BaseDialog from '@/components/common/BaseDialog'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import Icon from '@/components/icons/Icon'

import * as ui from '@/ui/view'

export default ui.view(
  'AnnouncementReadStatusDialog',
  ['show', 'announcementId'],
  ['onClose'],
  ['show'],
  (ctx) => {
    const { t } = useI18n()
    const appStore = useAppStore()

    const props = ctx.inputs<{
      show: boolean
      announcementId: string | null
    }>()

    const emit = ctx.events<{
      (e: 'close'): void
    }>()

    const loading = ref(true)
    const search = ref('')

    const pagination = reactive({
      page: 1,
      page_size: getPersistedPageSize(),
      total: 0,
      pages: 0,
    })

    const sortState = reactive({
      sort_by: 'email',
      sort_order: 'asc' as 'asc' | 'desc',
    })

    const items = ref<AnnouncementUserReadStatus[]>([])

    const display = useListColumns<Column>('announcement-readers', () => [
      { key: 'email', label: t('common.email'), sortable: true },
      { key: 'username', label: t('admin.users.columns.username'), sortable: true },
      { key: 'balance', label: t('common.balance'), sortable: true },
      { key: 'eligible', label: t('admin.announcements.eligible') },
      { key: 'read_at', label: t('admin.announcements.readAt') },
    ])

    let currentController: AbortController | null = null
    let searchDebounceTimer: number | null = null

    function resetDialogState() {
      loading.value = false
      search.value = ''
      items.value = []
      pagination.page = 1
      pagination.total = 0
      pagination.pages = 0
      sortState.sort_by = 'email'
      sortState.sort_order = 'asc'
    }

    function cancelPendingLoad(resetState = false) {
      if (searchDebounceTimer) {
        window.clearTimeout(searchDebounceTimer)
        searchDebounceTimer = null
      }
      currentController?.abort()
      currentController = null
      if (resetState) {
        resetDialogState()
      }
    }

    async function load() {
      if (!props.show || !props.announcementId) return

      currentController?.abort()
      const requestController = new AbortController()
      currentController = requestController
      const { signal } = requestController

      try {
        loading.value = true
        const id = props.announcementId
        const res = await readListPage(pagination.page, page => adminAPI.announcements.getReadStatus(
          id,
          page,
          pagination.page_size,
          {
            search: search.value,
            sort_by: sortState.sort_by,
            sort_order: sortState.sort_order,
          },
          { signal },
        ), () => !signal.aborted)

        if (signal.aborted || currentController !== requestController) return

        items.value = res.items
        pagination.total = res.total
        pagination.pages = res.pages
        pagination.page = res.page
        pagination.page_size = res.page_size
      } catch (error: any) {
        if (
          signal.aborted ||
          currentController !== requestController ||
          error?.name === 'AbortError' ||
          error?.code === 'ERR_CANCELED'
        ) {
          return
        }
        console.error('Failed to load read status:', error)
        appStore.showError(error.response?.data?.detail || t('admin.announcements.failedToLoadReadStatus'))
      } finally {
        if (currentController === requestController) {
          loading.value = false
          currentController = null
        }
      }
    }

    function handlePageChange(page: number) {
      pagination.page = page
      load()
    }

    function handlePageSizeChange(pageSize: number) {
      pagination.page_size = pageSize
      pagination.page = 1
      load()
    }

    function handleSort(key: string, order: 'asc' | 'desc') {
      sortState.sort_by = key
      sortState.sort_order = order
      pagination.page = 1
      load()
    }

    function handleSearch() {
      if (searchDebounceTimer) window.clearTimeout(searchDebounceTimer)
      searchDebounceTimer = window.setTimeout(() => {
        pagination.page = 1
        load()
      }, 300)
    }

    function handleClose() {
      cancelPendingLoad(true)
      emit('close')
    }

    watch(
      () => props.show,
      (v) => {
        if (!v) {
          cancelPendingLoad(true)
          return
        }
        pagination.page = 1
        load()
      },
    )

    watch(
      () => props.announcementId,
      () => {
        if (!props.show) return
        pagination.page = 1
        load()
      },
    )

    onUnmounted(() => {
      cancelPendingLoad()
    })

    return () => (
      <BaseDialog show={ctx.props.show} title={t('admin.announcements.readStatus')} width="extra-wide" onClose={handleClose}
        slots={{ footer: () => <LiquidButton type="button" variant="outline" onClick={handleClose}>{t('common.close')}</LiquidButton> }}>
        <ListPage
          filters={<SearchInput placeholder={t('admin.announcements.searchUsers')} modelValue={search.value}
            onUpdateModelValue={value => { search.value = value; handleSearch() }} />}
          actions={<>
            <LiquidButton type="button" variant="outline" size="icon-sm" onClick={load} disabled={loading.value}
              title={t('common.refresh')} aria-label={t('common.refresh')}>
              <Icon name="refresh" size="sm" className={loading.value ? 'animate-spin' : ''} />
            </LiquidButton>
            {display.picker()}
          </>}
          pagination={<Pagination page={pagination.page} total={pagination.total} pageSize={pagination.page_size}
            onUpdatePage={handlePageChange} onUpdatePageSize={handlePageSizeChange} />}>
          <DataTable rowKey="user_id" data={items.value} columns={display.columns.value} loading={loading.value}
            serverSideSort defaultSortKey="email" defaultSortOrder="asc" onSort={handleSort}
            slots={{
              'cell-email': ({ value }: { value: string }) => <span className="block max-w-56 truncate font-semibold" title={value}>{value}</span>,
              'cell-balance': ({ row }: { row: AnnouncementUserReadStatus }) => (
                <span className="tabular-nums">{formatPoints(Number(row.available_balance ?? row.balance ?? 0))}</span>
              ),
              'cell-eligible': ({ value }: { value: boolean }) => (
                <LiquidBadge size="sm" variant={value ? 'success' : 'secondary'}>
                  {value ? t('admin.announcements.eligible') : t('common.no')}
                </LiquidBadge>
              ),
              'cell-read_at': ({ value }: { value: string | null }) => (
                <span className="whitespace-nowrap tabular-nums">{value ? formatDateTime(value) : t('admin.announcements.unread')}</span>
              ),
            }} />
        </ListPage>
      </BaseDialog>
    )
  },
)

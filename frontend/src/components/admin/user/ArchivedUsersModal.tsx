import { LiquidButton } from '@/components/liquid'
import { reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import type { AdminUser } from '@/types'
import { useAppStore } from '@/stores/app'
import { formatDateTime, formatPoints } from '@/utils/format'
import BaseDialog from '@/components/common/BaseDialog'
import Pagination from '@/components/common/Pagination'
import DataTable from '@/components/common/DataTable'
import SearchInput from '@/components/common/SearchInput'
import ListPage from '@/components/layout/ListPage'
import Icon from '@/components/icons/Icon'
import { usePageRequest } from '@/composables/usePageRequest'
import { getPersistedPageSize } from '@/composables/usePersistedPageSize'
import { useListColumns } from '@/composables/useListColumns'

import * as ui from '@/ui/view'

export default ui.view('ArchivedUsersModal', ['show'], ['onClose', 'onRestored'], ['show'], (ctx) => {
  const props = ctx.inputs<{ show: boolean }>()
  const emit = ctx.events<{ close: []; restored: [user: AdminUser] }>()
  const { t } = useI18n()
  const appStore = useAppStore()

  const users = ref<AdminUser[]>([])
  const search = ref('')
  const appliedSearch = ref('')
  const loading = ref(false)
  const restoringId = ref<string | null>(null)
  const pagination = reactive({ page: 1, pageSize: getPersistedPageSize(), total: 0 })
  const request = usePageRequest(loading)
  const settings = useListColumns('archived-users', () => [
    { key: 'email', label: t('admin.users.email') },
    { key: 'balance', label: t('admin.users.columns.balance') },
    { key: 'last_used_at', label: t('admin.users.columns.lastUsed') },
    { key: 'deleted_at', label: t('admin.users.archive.archivedAt') },
    { key: 'actions', label: t('admin.users.columns.actions') },
  ])

  function loadUsers() {
    const size = pagination.pageSize
    const term = appliedSearch.value
    return request.load(pagination.page,
      page => adminAPI.users.listArchived(page, size, term),
      data => {
        users.value = data.items
        pagination.page = data.page
        pagination.pageSize = data.page_size
        pagination.total = data.total
      },
      () => {
        pagination.page = 1
        pagination.total = 0
        users.value = []
        appStore.showError(t('admin.users.archive.loadFailed'))
      },
    )
  }

  const applySearch = () => {
    appliedSearch.value = search.value.trim()
    pagination.page = 1
    void loadUsers()
  }

  const changePage = (page: number) => {
    pagination.page = page
    void loadUsers()
  }

  const restoreUser = async (user: AdminUser) => {
    restoringId.value = user.id
    try {
      const restored = await adminAPI.users.restoreArchivedUser(user.id)
      emit('restored', restored)
      await loadUsers()
    } catch (error: any) {
      appStore.showError(error.response?.data?.detail || t('admin.users.archive.restoreFailed'))
    } finally {
      restoringId.value = null
    }
  }

  watch(() => props.show, (show) => {
    if (!show) {
      request.cancel()
      return
    }
    applySearch()
  }, { immediate: true })

  type Cell = { row: AdminUser }
  const close = () => emit('close')
  return () => (
    <BaseDialog show={props.show} title={t('admin.users.archive.title')} width="wide" onClose={close}
      slots={{ footer: () => <LiquidButton variant="outline" onClick={close}>{t('common.close')}</LiquidButton> }}>
      <p className="mb-3 text-sm text-muted-foreground">{t('admin.users.archive.hint')}</p>
      <ListPage filters={
        <form className="flex min-w-0 flex-1 items-center gap-2" onSubmit={event => { event.preventDefault(); applySearch() }}>
          <SearchInput modelValue={search.value} onUpdateModelValue={value => { search.value = value }}
            placeholder={t('admin.users.archive.search')} />
          <LiquidButton type="submit" variant="outline" size="sm" disabled={loading.value}>{t('common.search')}</LiquidButton>
        </form>}
        actions={<>
          <LiquidButton type="button" variant="outline" size="icon-sm" disabled={loading.value} onClick={loadUsers}
            aria-label={t('common.refresh')} title={t('common.refresh')}>
            <Icon name="refresh" size="sm" className={loading.value ? 'animate-spin' : ''} />
          </LiquidButton>
          {settings.picker()}
        </>}
        pagination={<Pagination page={pagination.page} pageSize={pagination.pageSize} total={pagination.total}
          onUpdatePage={changePage} onUpdatePageSize={(size: number) => { pagination.pageSize = size; changePage(1) }} />}>
        <DataTable rowKey="id" data={users.value} columns={settings.columns.value} loading={loading.value}
          slots={{
            empty: () => t('admin.users.archive.empty'),
            'cell-email': ({ row }: Cell) => (
              <div className="max-w-56">
                <div className="truncate font-semibold" title={row.email}>{row.email}</div>
                {row.username && <div className="truncate text-xs text-muted-foreground">{row.username}</div>}
              </div>
            ),
            'cell-balance': ({ row }: Cell) => <span className="tabular-nums">{formatPoints(row.available_balance ?? 0)}</span>,
            'cell-last_used_at': ({ row }: Cell) => <span className="whitespace-nowrap tabular-nums">{row.last_used_at ? formatDateTime(row.last_used_at) : '-'}</span>,
            'cell-deleted_at': ({ row }: Cell) => <span className="whitespace-nowrap tabular-nums">{row.deleted_at ? formatDateTime(row.deleted_at) : '-'}</span>,
            'cell-actions': ({ row }: Cell) => (
              <LiquidButton variant="outline" size="sm" type="button" disabled={restoringId.value !== null}
                onClick={() => void restoreUser(row)}>
                {t(restoringId.value === row.id ? 'admin.users.archive.restoring' : 'admin.users.archive.restore')}
              </LiquidButton>
            ),
          }} />
      </ListPage>
    </BaseDialog>
  )
})

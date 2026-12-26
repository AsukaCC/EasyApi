import { readListPage } from '@/composables/usePageRequest'
import { useListColumns } from '@/composables/useListColumns'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import DataTable from '@/components/common/DataTable'
import SearchInput from '@/components/common/SearchInput'
import Pagination from '@/components/common/Pagination'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Icon from '@/components/icons/Icon'
import { computed, onMounted, onUnmounted, ref } from '@/ui/state'
import { useAppStore } from '@/stores'
import { useI18n } from '@/i18n'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { extractApiErrorMessage } from '@/utils/apiError'
import { affiliatesAPI, type AffiliateAdminEntry } from '@/api/admin/affiliates'
import AffiliateRules, { formatRuleAmount } from './AffiliateRules'
import AffiliateUserDialog, { type EditTarget } from './AffiliateUserDialog'
import * as ui from '@/ui/view'

type UserRow = { row: AffiliateAdminEntry }

export default ui.view('AdminAffiliateSettingsView', [], [], [], () => {
  const { t } = useI18n()
  const app = useAppStore()
  const label = (key: string) => t('admin.settings.features.affiliate.customUsers.' + key)
  const { pageSize, pageSizes } = getPageSizePreferences(200)
  const search = ref('')
  const users = ref<AffiliateAdminEntry[]>([])
  const selected = ref<string[]>([])
  const page = ref(1)
  const size = ref(pageSize)
  const total = ref(0)
  const loading = ref(true)
  const failed = ref(false)
  const editor = ref<EditTarget | null>(null)
  const resetTarget = ref<AffiliateAdminEntry | null>(null)
  const resetting = ref(false)

  let request = 0
  async function load(next = 1) {
    const id = ++request
    page.value = next
    selected.value = []
    loading.value = true
    failed.value = false
    try {
      const data = await readListPage(next,
        page => affiliatesAPI.listUsers({ page, page_size: size.value, search: search.value.trim() }),
        () => id === request,
      )
      if (id !== request) return
      page.value = data.page
      users.value = data.items
      total.value = data.total
    } catch {
      if (id !== request) return
      failed.value = true
      users.value = []
      total.value = 0
    } finally {
      if (id === request) loading.value = false
    }
  }

  onMounted(() => void load())
  onUnmounted(() => { ++request })

  async function reset() {
    const entry = resetTarget.value
    if (!entry || resetting.value) return
    resetting.value = true
    try {
      await affiliatesAPI.clearUserSettings(entry.user_id)
      resetTarget.value = null
      app.showSuccess(t('common.saved'))
      await load(page.value)
    } catch (reason) {
      app.showError(extractApiErrorMessage(reason, t('common.error')))
    } finally {
      resetting.value = false
    }
  }

  const allColumns = computed(() => [
    { key: 'user', label: label('col.user') },
    { key: 'code', label: label('col.code') },
    { key: 'rate', label: label('col.rate') },
    { key: 'actions', label: t('common.actions'), width: '7rem', resizable: false },
  ])
  const columnSettings = useListColumns('affiliate-users', () => allColumns.value)
  const { columns } = columnSettings

  return () => (
    <AppLayout>
      <div className="flex min-h-0 w-full flex-1 flex-col gap-4 max-md:flex-none md:min-h-[38rem] xl:min-h-[28rem]">
        <AffiliateRules />
        <AdminPageLayout slots={{
          filters: () => (
            <>
              <h2 className="mr-2 inline-flex items-center gap-2 text-base font-semibold">
                <Icon name="users" size="md" className="text-primary" />{label('title')}
              </h2>
              <div className="w-full md:w-72">
                <SearchInput placeholder={label('searchPlaceholder')} modelValue={search.value}
                  onUpdateModelValue={value => { search.value = value }} onSearch={() => load()} />
              </div>
            </>
          ),
          actions: () => (
            <>
              {columnSettings.picker()}
              {selected.value.length > 0 && (
                <LiquidButton type="button" variant="outline" onClick={() => {
                  editor.value = { kind: 'batch', ids: [...selected.value] }
                }}>
                  {t('admin.settings.features.affiliate.customUsers.batchButton', { count: selected.value.length })}
                </LiquidButton>
              )}
              <LiquidButton type="button" onClick={() => { editor.value = { kind: 'add' } }}>
                <Icon name="plus" size="sm" />{label('addButton')}
              </LiquidButton>
            </>
          ),
          default: () => (
            <DataTable rowKey="user_id" columns={columns.value} data={users.value} loading={loading.value} selectable selectedKeys={selected.value}
              selectionLabel={(row: AffiliateAdminEntry) => row.email}
              onUpdateSelectedKeys={(keys: Array<number | string>) => { selected.value = keys.map(String) }}
              expandableActions={false} slots={{
                empty: () => failed.value ? (
                  <div role="alert" className="flex items-center justify-center gap-2 text-destructive">
                    {label('loadError')}
                    <LiquidButton type="button" variant="outline" size="sm" onClick={() => load(page.value)}>
                      {t('common.retry')}
                    </LiquidButton>
                  </div>
                ) : <span role="status">{label(search.value ? 'noMatch' : 'empty')}</span>,
                'cell-user': ({ row }: UserRow) => (
                  <div className="max-w-[min(52vw,100%)] max-md:pr-8 md:max-w-40 lg:max-w-64">
                    <div className="truncate font-semibold" title={row.username || row.email}>{row.username || row.email}</div>
                    {row.username && <div className="truncate text-xs text-muted-foreground" title={row.email}>{row.email}</div>}
                  </div>
                ),
                'cell-code': ({ row }: UserRow) => (
                  <div className="inline-flex max-w-full flex-wrap items-center gap-2 md:max-w-32 lg:max-w-56">
                    <span className="break-all font-mono text-xs">{row.aff_code}</span>
                    {row.aff_code_custom && <LiquidBadge variant="secondary" size="sm">{label('customBadge')}</LiquidBadge>}
                  </div>
                ),
                'cell-rate': ({ row }: UserRow) => row.aff_rebate_rate_percent == null
                  ? <span className="text-muted-foreground">{label('useGlobal')}</span>
                  : <span className="font-semibold tabular-nums">{formatRuleAmount(row.aff_rebate_rate_percent)}%</span>,
                'cell-actions': ({ row }: UserRow) => (
                  <div className="flex items-center gap-1">
                    <Tooltip>
                      <TooltipTrigger render={<LiquidButton type="button" size="icon-sm" variant="ghost"
                        aria-label={t('common.edit')} onClick={() => { editor.value = { kind: 'edit', entry: row } }} />}>
                        <Icon name="edit" size="sm" />
                      </TooltipTrigger>
                      <TooltipContent>{t('common.edit')}</TooltipContent>
                    </Tooltip>
                    <Tooltip>
                      <TooltipTrigger render={<LiquidButton type="button" size="icon-sm" variant="ghost"
                        aria-label={t('common.reset')} disabled={resetting.value} onClick={() => { resetTarget.value = row }} />}>
                        <Icon name="refresh" size="sm" />
                      </TooltipTrigger>
                      <TooltipContent>{t('common.reset')}</TooltipContent>
                    </Tooltip>
                  </div>
                ),
              }} />
          ),
          pagination: () => !failed.value && (
            <Pagination page={page.value} pageSize={size.value} pageSizeOptions={pageSizes} total={total.value}
              onUpdatePage={(next: number) => { if (next !== page.value) void load(next) }}
              onUpdatePageSize={(n: number) => { size.value = n; void load() }} />
          ),
        }} />
      </div>
      {editor.value && <AffiliateUserDialog target={editor.value} onClose={() => { editor.value = null }}
        onSaved={() => { editor.value = null; void load(page.value) }} />}
      <ConfirmDialog show={Boolean(resetTarget.value)} title={label('resetTitle')} confirmText={t('common.reset')}
        message={t('admin.settings.features.affiliate.customUsers.resetMessage', { email: resetTarget.value?.email ?? '' })}
        danger onConfirm={reset} onCancel={() => { if (!resetting.value) resetTarget.value = null }} />
    </AppLayout>
  )
})

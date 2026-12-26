import { readListPage } from '@/composables/usePageRequest'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { useListColumns } from '@/composables/useListColumns'
import { computed, onMounted, onUnmounted, ref } from '@/ui/state'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import {
  getArchivedProfile,
  type ArchivedProfile,
  listArchivedAccounts,
  purgeArchivedAccount,
  restoreArchivedAccount,
  type ArchivedAccount,
} from '@/api/admin/accounts'
import { LiquidButton } from '@/components/liquid'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@asukacc/liquid-sc/table'
import DataTable from '@/components/common/DataTable'
import LoadingState from '@/components/common/LoadingState'
import AccountLoginFields from '@/components/account/AccountLoginFields'
import { AccountApiFields } from '@/components/admin/account/AccountRowDetails'
import { AccountIdentity } from '@/components/admin/account/AccountTableCells'
import ModelFingerprintResult from '@/components/admin/account/ModelFingerprintResult'
import { formatPoints, formatUSD } from '@/utils/format'
import './AccountsView.css'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Pagination from '@/components/common/Pagination'
import Icon from '@/components/icons/Icon'
import { formatDateValue } from '@/utils/datetime'

type Action = { account: ArchivedAccount; kind: 'restore' | 'purge' }

type ArchiveRow = { row: ArchivedAccount }

const ArchiveDetails = ui.view('ArchiveDetails', ['account'], [], [], ctx => {
  const { t } = useI18n()
  const props = ctx.inputs<{ account: ArchivedAccount }>()
  const profile = ref<ArchivedProfile | null>(null)
  const failed = ref(false)
  let request: AbortController | undefined

  async function loadProfile() {
    request?.abort()
    const controller = new AbortController()
    request = controller
    failed.value = false
    try {
      const data = await getArchivedProfile(props.account, controller.signal)
      if (!controller.signal.aborted) profile.value = data
    } catch {
      if (!controller.signal.aborted) failed.value = true
    }
  }
  onMounted(() => { void loadProfile() })
  onUnmounted(() => request?.abort())

  return () => {
    const account = props.account
    const details = profile.value
    const profit = account.profit
    const periods = [
      ['week', 'week'],
      ['period_30d', 'period30d'],
      ['lifetime', 'lifetime'],
    ] as const
    return (
      <section id={'account-details-' + account.id} aria-label={account.name}
        className="account-list__details rounded-md bg-card px-4 py-3 text-xs text-foreground">
        <div className="account-list__detail-columns">
          <div className="grid min-w-0 content-start gap-2">
            {failed.value ? (
              <div role="alert">
                {t('admin.accounts.loginInfo.loadFailed')}
                <LiquidButton variant="ghost" size="sm" onClick={loadProfile}>{t('common.retry')}</LiquidButton>
              </div>
            ) : !details ? <LoadingState variant="inline" /> : account.parent_name ? (
              <span>{t('admin.accounts.archivePage.parent')} · {account.parent_name}</span>
            ) : account.type === 'apikey' ? (
              <AccountApiFields baseUrl={details.base_url} hasKey={!!details.has_api_key} />
            ) : (
              <AccountLoginFields compact readonly modelValue={details.login ?? {}} />
            )}
            {details?.notes && <p className="whitespace-pre-wrap text-muted-foreground">{details.notes}</p>}
          </div>
          <div className="grid min-w-0 content-start gap-3">
            {account.model_fingerprint && <ModelFingerprintResult snapshot={account.model_fingerprint} />}
            {profit ? (
              <div className="overflow-x-auto">
                <Table glass={false} className="w-full whitespace-nowrap text-right text-xs tabular-nums">
                  <TableHeader>
                    <TableRow>
                      <TableHead className="text-left">{t('admin.accounts.stats.period')}</TableHead>
                      <TableHead className="text-right">{t('admin.accounts.profit.revenuePoints')}</TableHead>
                      <TableHead className="text-right">{t('admin.accounts.profit.upstreamCost')}</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {periods.map(([key, label]) => (
                      <TableRow key={key}>
                        <TableCell className="text-left">{t('admin.accounts.profit.' + label)}</TableCell>
                        <TableCell>{formatPoints(profit[key].revenue_points)}</TableCell>
                        <TableCell>{formatUSD(profit[key].cost_usd)}</TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </div>
            ) : <span role="status">{t('admin.accounts.profit.loadFailed')}</span>}
          </div>
        </div>
      </section>
    )
  }
})

export default ui.view('AccountArchiveView', [], [], [], () => {
  const { t } = useI18n()
  const app = useAppStore()
  const label = (key: string) => t('admin.accounts.archivePage.' + key)
  const rows = ref<ArchivedAccount[]>([])
  const expandedId = ref<string | null>(null)
  const search = ref('')
  const page = ref(1)
  const sizes = getPageSizePreferences(100)
  const pageSize = ref(sizes.pageSize)
  const total = ref(0)
  const loading = ref(true)
  const failed = ref(false)
  const pending = ref<Action | null>(null)
  const saving = ref(false)
  let request: AbortController | undefined
  let disposed = false

  async function load(nextPage = page.value) {
    request?.abort()
    expandedId.value = null
    const controller = new AbortController()
    request = controller
    loading.value = true
    failed.value = false
    try {
      const data = await readListPage(nextPage,
        next => listArchivedAccounts(next, pageSize.value, search.value.trim(), controller.signal),
        () => !controller.signal.aborted,
      )
      if (controller.signal.aborted) return
      rows.value = data.items
      total.value = data.total
      page.value = data.page
      pageSize.value = data.page_size
    } catch {
      if (!controller.signal.aborted) failed.value = true
    } finally {
      if (!controller.signal.aborted) loading.value = false
    }
  }

  async function confirmAction() {
    const action = pending.value
    if (!action || saving.value) return
    saving.value = true
    pending.value = null
    try {
      if (action.kind === 'restore') {
        await restoreArchivedAccount(action.account)
        app.showSuccess(label('restored'))
      } else {
        await purgeArchivedAccount(action.account)
        app.showSuccess(label('purged'))
      }
    } catch (error) {
      const reason = (error as { reason?: string })?.reason
      const conflicts = ['ARCHIVE_CHANGED', 'ARCHIVED_PARENT', 'RESTORE_CONFLICT', 'ACCOUNT_HAS_SHADOWS', 'ACCOUNT_UNSETTLED']
      app.showError(label(reason && conflicts.includes(reason) ? reason : 'failed'))
    } finally {
      saving.value = false
      if (!disposed) await load()
    }
  }

  onMounted(() => { void load() })
  onUnmounted(() => {
    disposed = true
    request?.abort()
  })

  const allColumns = computed(() => [
    { key: 'name', label: t('admin.accounts.account') },
    { key: 'model_fingerprint', label: label('latestTest') },
    { key: 'profit', label: t('admin.accounts.profit.lifetime') },
    { key: 'actions', label: t('common.actions') },
  ])
  const columnSettings = useListColumns('archive', () => allColumns.value)
  const { columns } = columnSettings

  return () => (
    <AppLayout>
      <AdminPageLayout aria-busy={loading.value || saving.value} slots={{
        filters: () => (
          <form
            id="archive-search" className="contents"
            onSubmit={event => {
              event.preventDefault()
              void load(1)
            }}
          >
            <InputGroup className="w-full sm:max-w-sm">
              <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
              <InputGroupInput type="search" aria-label={label('search')} placeholder={label('search')}
                value={search.value} onChange={event => {
                  search.value = event.currentTarget.value
                  if (!search.value) void load(1)
                }} />
            </InputGroup>
          </form>
        ),
        actions: () => (
          <>
            {columnSettings.picker()}
            <LiquidButton type="submit" form="archive-search">{t('common.search')}</LiquidButton>
            <LiquidButton type="button" variant="outline" disabled={loading.value} onClick={() => load()}>
              <Icon name="refresh" size="sm" />
              {t('common.refresh')}
            </LiquidButton>
          </>
        ),
        default: () => (
          <div className="account-list">
            <DataTable columns={columns.value} data={failed.value ? [] : rows.value} loading={loading.value && !rows.value.length}
              rowKey="id" expandableActions={false} expandedRowKey={expandedId.value}
              estimateRowHeight={68} virtualizeThreshold={50} slots={{
                empty: () => <span role="status">{label(failed.value ? 'loadFailed' : search.value ? 'noMatch' : 'empty')}</span>,
                'cell-name': ({ row }: ArchiveRow) => {
                  const expanded = expandedId.value === row.id
                  return (
                    <div className="flex items-center gap-2">
                      <LiquidButton type="button" variant="ghost" size="sm" className="size-7 p-0"
                        aria-expanded={expanded} aria-controls={expanded ? 'account-details-' + row.id : undefined}
                        aria-label={t(expanded ? 'common.collapse' : 'common.expand') + ' ' + row.name}
                        onClick={() => { expandedId.value = expanded ? null : row.id }}>
                        <Icon name={expanded ? 'chevronDown' : 'chevronRight'} size="xs" />
                      </LiquidButton>
                      <AccountIdentity row={row} />
                    </div>
                  )
                },
                'cell-model_fingerprint': ({ row }: ArchiveRow) => {
                  const test = row.model_fingerprint
                  return test ? (
                    <div className="grid gap-1">
                      <ModelFingerprintResult snapshot={test} compact />
                      <span className="whitespace-nowrap text-xs tabular-nums text-muted-foreground">
                        {formatDateValue(test.finished_at || test.started_at)}
                      </span>
                    </div>
                  ) : <span className="text-muted-foreground">{t('admin.accounts.fingerprint.notTested')}</span>
                },
                'cell-profit': ({ row }: ArchiveRow) => (
                  <span className="whitespace-nowrap font-medium tabular-nums">
                    {row.profit ? formatPoints(row.profit.lifetime.revenue_points) : '—'}
                  </span>
                ),
                'cell-actions': ({ row: account }: ArchiveRow) => (
                  <div className="flex items-center gap-2">
                    <LiquidButton type="button" size="sm" variant="outline" disabled={saving.value}
                      onClick={() => { pending.value = { account, kind: 'restore' } }}>
                      {label('restore')}
                    </LiquidButton>
                    <LiquidButton type="button" size="sm" variant="destructive" disabled={saving.value}
                      onClick={() => { pending.value = { account, kind: 'purge' } }}>
                      {label('purge')}
                    </LiquidButton>
                  </div>
                ),
                'row-details': ({ row }: ArchiveRow) => <ArchiveDetails key={row.id} account={row} />,
              }} />
          </div>
        ),
        pagination: () => !failed.value && (
          <Pagination
            total={total.value}
            page={page.value}
            pageSize={pageSize.value}
            pageSizeOptions={sizes.pageSizes}
            onUpdatePage={load}
            onUpdatePageSize={(size: number) => {
              pageSize.value = size
              void load(1)
            }}
          />
        ),
      }} />
      {pending.value && (
        <ConfirmDialog
          show={true}
          title={label(pending.value.kind === 'purge' ? 'purge' : 'restoreTitle')}
          message={t('admin.accounts.archivePage.' + pending.value.kind + 'Confirm', { name: pending.value.account.name })}
          confirmText={label(pending.value.kind)}
          danger={pending.value.kind === 'purge'}
          onConfirm={confirmAction}
          onCancel={() => { pending.value = null }}
        />
      )}
    </AppLayout>
  )
})

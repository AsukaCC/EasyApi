import { useListColumns } from '@/composables/useListColumns'
import { observer } from 'mobx-react-lite'
import { redeemAPI, type RedeemHistoryItem } from '@/api/redeem'
import type { BasePaginationResponse } from '@/types'
import DataTable from '@/components/common/DataTable'
import LoadingState from '@/components/common/LoadingState'
import Pagination from '@/components/common/Pagination'
import Icon from '@/components/icons/Icon'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import { useDeviceLayout } from '@/components/layout/useNavigation'
import { LiquidBadge, LiquidButton, LiquidCard, LiquidInput, LiquidLabel } from '@/components/liquid'
import { getPageSizePreferences } from '@/composables/usePersistedPageSize'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useAuthStore } from '@/stores/auth'
import { onBeforeUnmount, onMounted, ref } from '@/ui/state'
import { view } from '@/ui/view'
import { extractApiErrorCode } from '@/utils/apiError'
import { formatDateTime, formatUsagePoints } from '@/utils/format'
import './RedeemView.css'

const errorKeys: Record<string, string> = {
  REDEEM_CODE_USED: 'redeem.used',
  REDEEM_CODE_EXPIRED: 'redeem.expired',
  REDEEM_CODE_NOT_FOUND: 'redeem.invalid',
  REDEEM_CODE_INVALID: 'redeem.invalid',
  REDEEM_CODE_UNSUPPORTED_TYPE: 'redeem.unsupported',
  REDEEM_CODE_LOCKED: 'redeem.busy',
  REDEEM_RATE_LIMITED: 'redeem.limited',
}

function maskedCode(code: string) {
  const chars = Array.from(code)
  return chars.slice(0, Math.min(8, Math.floor(chars.length / 2))).join('') + '…'
}

type HistoryProps = { rows: RedeemHistoryItem[]; loading: boolean; initial: boolean; isVisible: (key: string) => boolean }

const RedemptionHistory = observer(function RedemptionHistory({ rows, loading, initial, isVisible }: HistoryProps) {
  const { t } = useI18n()
  const layout = useDeviceLayout()
  const tablet = layout === 'tablet'
  const showCode = isVisible('code')
  const showKind = isVisible('type')

  function kind(row: RedeemHistoryItem) {
    if (row.type === 'balance') return <LiquidBadge variant="success" size="sm">{t('redeem.points')}</LiquidBadge>
    if (row.type === 'concurrency') return <LiquidBadge variant="info" size="sm">{t('redeem.concurrency')}</LiquidBadge>
    return (
      <span className="flex min-w-0 items-center gap-2 md:max-xl:flex-col md:max-xl:items-start md:max-xl:gap-0.5">
        <LiquidBadge variant="secondary" size="sm">{t('redeem.subscription')}</LiquidBadge>
        {row.group?.name && <span className="max-w-36 truncate text-xs md:max-xl:max-w-28" title={row.group.name}>{row.group.name}</span>}
      </span>
    )
  }

  function change(row: RedeemHistoryItem) {
    const value = row.type === 'subscription' ? row.validity_days || Math.round(row.value) : row.value
    const formatted = row.type === 'balance' ? formatUsagePoints(value)
      : row.type === 'subscription' ? t('redeem.subscriptionDays', { days: value }) : String(value)
    const tone = value < 0 ? 'text-destructive' : value > 0 ? 'text-[var(--color-text-success)]' : 'text-muted-foreground'
    return (
      <span className={'whitespace-nowrap font-semibold tabular-nums ' + tone}>
        {value > 0 ? '+' : ''}{formatted}
        {!showKind && row.type === 'concurrency' && ' ' + t('redeem.concurrency')}
      </span>
    )
  }

  const timestamp = (row: RedeemHistoryItem) => row.used_at
    ? <time dateTime={row.used_at} className="whitespace-nowrap tabular-nums">{formatDateTime(row.used_at)}</time>
    : '—'
  const empty = <p className="py-8 text-center text-sm text-muted-foreground">{t('redeem.historyEmpty')}</p>

  if (layout === 'phone') {
    if (initial) return <LoadingState variant="section" />
    if (!rows.length) return empty
    return (
      <ul className="divide-y divide-border" aria-label={t('redeem.history')}>
        {rows.map(row => (
          <li key={row.id} className="space-y-1.5 px-1 py-3">
            <div className="flex items-center justify-between gap-2 text-sm">
              {showKind && kind(row)}
              <span className="ms-auto">{change(row)}</span>
            </div>
            <div className="flex flex-wrap items-center justify-between gap-1 text-xs text-muted-foreground">
              {showCode && <code>{maskedCode(row.code)}</code>}
              {timestamp(row)}
            </div>
          </li>
        ))}
      </ul>
    )
  }

  return (
    <DataTable rowKey="id" data={rows} loading={loading}
      columns={[
        { key: 'used_at', label: tablet && showCode ? t('redeem.usedAt') + ' / ' + t('redeem.redeemCodeLabel') : t('redeem.usedAt') },
        ...(tablet || !showCode ? [] : [{ key: 'code', label: t('redeem.redeemCodeLabel') }]),
        ...(showKind ? [{ key: 'type', label: t('redeem.kind') }] : []),
        { key: 'value', label: t('redeem.change'), align: 'end' },
      ]}
      slots={{
        'cell-used_at': ({ row }: { row: RedeemHistoryItem }) => tablet && showCode ? (
          <div className="flex flex-col gap-0.5">
            {timestamp(row)}
            <code className="text-xs text-muted-foreground">{maskedCode(row.code)}</code>
          </div>
        ) : timestamp(row),
        'cell-code': ({ row }: { row: RedeemHistoryItem }) => <code className="text-xs">{maskedCode(row.code)}</code>,
        'cell-type': ({ row }: { row: RedeemHistoryItem }) => kind(row),
        'cell-value': ({ row }: { row: RedeemHistoryItem }) => change(row),
        empty: () => empty,
      }} />
  )
})

export default view('RedeemView', [], [], [], () => {
  const { t } = useI18n()
  const auth = useAuthStore()
  const app = useAppStore()
  const preferences = getPageSizePreferences(100)
  const columnSettings = useListColumns('my-redemptions', () => [
    { key: 'used_at', label: t('redeem.usedAt') },
    { key: 'code', label: t('redeem.redeemCodeLabel') },
    { key: 'type', label: t('redeem.kind') },
  ])
  const code = ref('')
  const submitting = ref(false)
  const history = ref<BasePaginationResponse<RedeemHistoryItem> | null>(null)
  const loading = ref(true)
  const failed = ref(false)
  let requestedPage = 1
  let pageSize = preferences.pageSize
  let requestId = 0

  async function loadHistory(page = requestedPage, size = pageSize) {
    const id = ++requestId
    requestedPage = page
    pageSize = size
    loading.value = true
    failed.value = false
    try {
      const result = await redeemAPI.getHistoryPage(page, size)
      if (id !== requestId) return
      history.value = result
      requestedPage = result.page
      pageSize = result.page_size
    } catch {
      if (id === requestId) failed.value = true
    } finally {
      if (id === requestId) loading.value = false
    }
  }

  async function redeem() {
    const input = code.value.trim()
    if (!input || submitting.value) return
    submitting.value = true
    try {
      await redeemAPI.redeem(input)
    } catch (error) {
      app.showError(t(errorKeys[extractApiErrorCode(error) ?? ''] ?? 'redeem.failedToRedeem'))
      return
    } finally {
      submitting.value = false
    }
    // A failed profile or history refresh must not invite a second submission.
    code.value = ''
    app.showSuccess(t('redeem.codeRedeemSuccess'))
    void loadHistory(1)
    void auth.refreshUser().catch(() => app.showError(t('redeem.profileFailed')))
  }

  onMounted(() => loadHistory())
  onBeforeUnmount(() => { requestId++ })

  return () => {
    const data = history.value
    const pageable = data && data.total > Math.min(data.page_size, ...preferences.pageSizes)
    return (
      <AppLayout>
        <div className="redeem-page flex min-w-0 flex-1 flex-col gap-3">
          <LiquidCard glass={false} className="page-panel shrink-0 p-4">
            <form className="flex min-w-0 flex-col gap-3 md:flex-row md:items-center md:gap-6"
              onSubmit={event => { event.preventDefault(); void redeem() }}>
              <div className="flex shrink-0 items-center gap-3">
                <span className="flex size-10 items-center justify-center rounded-xl bg-primary/10 text-primary">
                  <Icon name="gift" size="lg" />
                </span>
                <div className="space-y-1">
                  <LiquidLabel htmlFor="code" className="text-sm font-semibold">{t('redeem.redeemCodeLabel')}</LiquidLabel>
                  <p id="code-hint" className="text-xs text-muted-foreground">{t('redeem.redeemCodeHint')}</p>
                </div>
              </div>
              <div className="flex min-w-0 flex-1 items-center gap-2">
                <LiquidInput id="code" className="min-w-0 flex-1" required autoComplete="off"
                  autoCapitalize="none" spellCheck={false} aria-describedby="code-hint"
                  placeholder={t('redeem.redeemCodePlaceholder')} value={code.value} disabled={submitting.value}
                  onChange={event => { code.value = event.currentTarget.value }} />
                <LiquidButton type="submit" className="shrink-0 sm:min-w-24" loading={submitting.value} loadingText={t('redeem.redeeming')}
                  disabled={submitting.value || !code.value.trim()}>
                  {t('redeem.redeemButton')}
                </LiquidButton>
              </div>
            </form>
          </LiquidCard>

          <TablePageLayout slots={{
            filters: () => (
              <h2 className="flex items-center gap-2 text-sm font-semibold">
                {t('redeem.history')}
                {data && <LiquidBadge variant="secondary" size="sm" className="tabular-nums">{data.total}</LiquidBadge>}
              </h2>
            ),
            actions: () => (
              <>
                {columnSettings.picker()}
                <LiquidButton variant="outline" size="icon-sm" disabled={loading.value}
                  title={t('common.refresh')} aria-label={t('common.refresh')} onClick={() => void loadHistory()}>
                  <Icon name="refresh" size="sm" className={loading.value ? 'animate-spin' : ''} />
                </LiquidButton>
              </>
            ),
            table: () => failed.value ? (
              <div className="flex flex-col items-center gap-3 py-10 text-sm" role="alert">
                {t('redeem.historyFailed')}
                <LiquidButton variant="outline" size="sm" onClick={() => void loadHistory()}>{t('common.retry')}</LiquidButton>
              </div>
            ) : (
              <div className="redeem-page__rows" key={data ? data.page + '-' + data.page_size : 'initial'}>
                <RedemptionHistory isVisible={columnSettings.isVisible} initial={!data && loading.value} loading={loading.value} rows={data?.items ?? []} />
              </div>
            ),
            pagination: () => !failed.value && pageable && (
              <Pagination page={data.page} pageSize={data.page_size} total={data.total}
                pageSizeOptions={preferences.pageSizes}
                onUpdatePage={(page: number) => void loadHistory(page)}
                onUpdatePageSize={(size: number) => void loadHistory(1, size)} />
            ),
          }} />
        </div>
      </AppLayout>
    )
  }
})

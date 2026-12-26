import { onUnmounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { getUserBreakdown, type UserBreakdownParams } from '@/api/admin/dashboard'
import { formatCompactNumber, formatUsagePoints } from '@/utils/format'
import type { UserBreakdownItem } from '@/types'
import DataTable from '@/components/common/DataTable'
import Pagination from '@/components/common/Pagination'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import ListPage from '@/components/layout/ListPage'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import { useListColumns } from '@/composables/useListColumns'
import { useLocalPagination } from '@/composables/useLocalPagination'
import * as ui from '@/ui/view'

type Metric = Exclude<NonNullable<UserBreakdownParams['sort_by']>, 'cost'>
const metrics: [Metric, string][] = [
  ['requests', 'requests'], ['input_tokens', 'inputTokens'], ['output_tokens', 'outputTokens'],
  ['cache_tokens', 'cacheTokens'], ['total_tokens', 'totalTokens'], ['actual_cost', 'cost'],
]
const limitOptions = [20, 50, 100, 200].map(value => ({ value, label: 'Top ' + value }))

export default ui.view('UserTokenRanking', ['startDate', 'endDate', 'filters', 'model'], ['onSelectUser'], [], ctx => {
  const props = ctx.inputs<{ startDate: string; endDate: string; filters: Record<string, unknown>; model?: string }>()
  const emit = ctx.events<{ (e: 'select-user', userId: string, email: string): void }>()
  const { t } = useI18n()
  type RankedUser = UserBreakdownItem & { rank: number }
  const items = ref<RankedUser[]>([])
  const loading = ref(false)
  const failed = ref(false)
  const sortBy = ref<Metric>('total_tokens')
  const limit = ref(50)
  const paging = useLocalPagination(() => items.value)
  const display = useListColumns('traffic-ranking', () => [
    { key: 'email', label: t('admin.usage.tokenRanking.columns.user'), minWidth: '15rem' },
    ...metrics.map(([key, label]) => ({
      key, label: t('admin.usage.tokenRanking.columns.' + label), cellClass: 'tabular-nums',
    })),
  ])

  let version = 0
  onUnmounted(() => { ++version })
  async function load() {
    const seq = ++version
    loading.value = true
    failed.value = false
    try {
      const res = await getUserBreakdown({
        ...props.filters, start_date: props.startDate, end_date: props.endDate,
        model: props.model || undefined, sort_by: sortBy.value, limit: limit.value,
      })
      if (seq === version) items.value = (res.users ?? []).map((user, index) => ({ ...user, rank: index + 1 }))
    } catch {
      if (seq !== version) return
      failed.value = true
      items.value = []
    } finally {
      if (seq === version) loading.value = false
    }
  }

  watch(
    () => [props.startDate, props.endDate, props.model, JSON.stringify(props.filters), limit.value, sortBy.value],
    () => { paging.reset(); void load() },
    { immediate: true },
  )
  const handle = ctx.expose({ reload: load })
  const select = (user: UserBreakdownItem) => emit('select-user', user.user_id, user.email)
  const controls = () => (
    <>
      <div className="w-36 md:hidden">
        <Select options={metrics.map(([value, key]) => ({ value, label: t('admin.usage.tokenRanking.columns.' + key) }))}
          modelValue={sortBy.value} ariaLabel={t('admin.usage.tokenRanking.metric')}
          onUpdateModelValue={(next: Metric) => { sortBy.value = next }} />
      </div>
      <div className="w-28">
        <Select options={limitOptions} modelValue={limit.value} ariaLabel={t('admin.usage.tokenRanking.limit')}
          onUpdateModelValue={(next: number) => { limit.value = next }} />
      </div>
      {display.picker()}
    </>
  )

  return Object.assign(() => (
    <ListPage className="traffic-records" toolbar={ctx.slot('toolbar', { controls: controls() })}
      pagination={!failed.value && <Pagination page={paging.page.value} pageSize={paging.pageSize.value}
        total={paging.total.value} onUpdatePage={paging.updatePage} onUpdatePageSize={paging.updateSize} />}>
      {failed.value ? (
        <div className="flex flex-col items-center gap-3 py-10 text-sm" role="alert">
          {t('usage.failedToLoad')}
          <LiquidButton size="sm" variant="outline" onClick={load}>{t('common.retry')}</LiquidButton>
        </div>
      ) : (
        <DataTable rowKey="user_id" data={paging.rows.value} columns={display.columns.value} loading={loading.value}
          clickableRows onRowClick={select} slots={{
            'cell-email': ({ row }: { row: RankedUser }) => {
              const { rank } = row
              return (
                <div className="flex min-w-0 items-center gap-2">
                  <LiquidBadge size="sm" variant={rank <= 3 ? 'default' : 'secondary'} className="tabular-nums">{rank}</LiquidBadge>
                  <div className="min-w-0 max-w-56">
                    <LiquidButton variant="ghost" size="sm" type="button" className="h-auto max-w-full p-0 font-semibold"
                      title={t('admin.usage.tokenRanking.rowHint')} onClick={event => { event.stopPropagation(); select(row) }}>
                      <span className="truncate">{row.email || '#' + row.user_id}</span>
                    </LiquidButton>
                    {row.email && <div className="truncate text-xs text-muted-foreground" title={row.user_id}>#{row.user_id}</div>}
                  </div>
                </div>
              )
            },
            ...Object.fromEntries(metrics.flatMap(([key, label]) => [
              ['header-' + key, () => (
                <LiquidButton type="button" variant="ghost" size="sm" aria-pressed={sortBy.value === key}
                  className="h-auto p-0 text-xs" onClick={() => { sortBy.value = key }}>
                  {t('admin.usage.tokenRanking.columns.' + label)}
                  {sortBy.value === key && <Icon name="arrowDown" size="sm" />}
                </LiquidButton>
              )],
              ['cell-' + key, ({ row }: { row: UserBreakdownItem }) => key === 'actual_cost'
                ? formatUsagePoints(row[key]) : key === 'requests' ? row[key].toLocaleString() : formatCompactNumber(row[key])],
            ])),
          }} />
      )}
    </ListPage>
  ), { handle })
})

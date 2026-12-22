import { computed, onMounted, onUnmounted, ref } from '@/ui/state'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { getDashboardSnapshotV2, type OpsDashboardSnapshotV2Response } from '@/api/admin/ops'
import AppLayout from '@/components/layout/AppLayout'
import AdminPageLayout from '@/components/layout/AdminPageLayout'
import LoadingState from '@/components/common/LoadingState'
import D3LineChart from '@/components/charts/d3/D3LineChart'
import { chartPalette } from '@/components/charts/d3/chartPalette'
import { useThemeColors } from '@/composables/useThemeColors'
import { LiquidButton } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { formatDateValue } from '@/utils/datetime'

export default ui.view('GatewayTrafficView', [], [], [], () => {
  const { t, locale } = useI18n()
  const snapshot = ref<OpsDashboardSnapshotV2Response | null>(null)
  const loading = ref(false)
  const errorKey = ref('')
  let timer: number
  let request: AbortController | undefined

  async function refresh() {
    if (loading.value) return
    loading.value = true
    const controller = new AbortController()
    request = controller
    try {
      const data = await getDashboardSnapshotV2({ time_range: '30m' }, { signal: controller.signal })
      if (controller.signal.aborted) return
      snapshot.value = data
      errorKey.value = ''
    } catch (error) {
      if (controller.signal.aborted) return
      const disabled = (error as { code?: string })?.code === 'OPS_DISABLED'
      errorKey.value = disabled ? 'gatewayTraffic.disabled' : 'gatewayTraffic.failed'
      if (disabled) snapshot.value = null
    } finally {
      loading.value = false
    }
  }

  function refreshWhenVisible() {
    if (!document.hidden && errorKey.value !== 'gatewayTraffic.disabled') void refresh()
  }

  onMounted(() => {
    void refresh()
    timer = window.setInterval(refreshWhenVisible, 15_000)
    document.addEventListener('visibilitychange', refreshWhenVisible)
  })
  onUnmounted(() => {
    window.clearInterval(timer)
    document.removeEventListener('visibilitychange', refreshWhenVisible)
    request?.abort()
  })

  const metrics = computed(() => {
    const overview = snapshot.value?.overview
    if (!overview) return []
    const number = new Intl.NumberFormat(locale.value)
    const total = overview.request_count_total
    const successRate = total ? (overview.success_count / total * 100).toFixed(2) + '%' : '—'
    return [
      { label: t('gatewayTraffic.requests'), value: number.format(total) },
      { label: t('gatewayTraffic.successRate'), value: successRate },
      { label: t('gatewayTraffic.errors'), value: number.format(overview.error_count_total) },
      { label: t('gatewayTraffic.tokens'), value: number.format(overview.token_consumed) },
    ]
  })

  const theme = useThemeColors()
  const chart = computed(() => {
    const [requests, errors] = chartPalette(theme.value.dark)
    const points = snapshot.value?.throughput_trend.points ?? []
    const failures = new Map(snapshot.value?.error_trend.points.map(p => [p.bucket_start, p.error_count_total]))
    return {
      labels: points.map(point => formatDateValue(point.bucket_start, 'HH:mm')),
      datasets: [
        {
          label: t('gatewayTraffic.requests'),
          data: points.map(point => point.request_count),
          borderColor: requests,
          fill: false,
        },
        {
          label: t('gatewayTraffic.errors'),
          data: points.map(point => failures.get(point.bucket_start) ?? 0),
          borderColor: errors,
        },
      ],
    }
  })

  return () => (
    <AppLayout>
      <AdminPageLayout table={false} aria-busy={loading.value} slots={{
        actions: () => (
          <>
            <span className="mr-auto text-sm text-muted-foreground">
              {snapshot.value && t('gatewayTraffic.updated', {
                time: formatDateValue(snapshot.value.generated_at, 'HH:mm:ss'),
              })}
            </span>
            <LiquidButton variant="outline" type="button" disabled={loading.value} onClick={refresh}>
              <Icon name="refresh" size="sm" />
              {t('common.refresh')}
            </LiquidButton>
          </>
        ),
      }}>
        {errorKey.value && <p role="alert" className="card p-4">{t(errorKey.value)}</p>}
        {!snapshot.value && !errorKey.value && <LoadingState variant="page" />}
        {snapshot.value && (
          <>
            <dl className="admin-metrics">
              {metrics.value.map(metric => (
                <div key={metric.label} className="card min-w-0 p-4">
                  <dt className="text-sm text-muted-foreground">{metric.label}</dt>
                  <dd className="mt-2 break-all text-2xl font-semibold tabular-nums">{metric.value}</dd>
                </div>
              ))}
            </dl>
            <section className="card min-w-0 p-4">
              <h2 className="mb-4 font-semibold">{t('gatewayTraffic.trend')}</h2>
              <div className="h-72">
                <D3LineChart
                  data={chart.value}
                  ariaLabel={t('gatewayTraffic.trend')}
                  options={{
                    plugins: { legend: { display: true } },
                    scales: { x: { ticks: { maxTicksLimit: 7 } }, y: { beginAtZero: true } },
                  }}
                />
              </div>
            </section>
          </>
        )}
      </AdminPageLayout>
    </AppLayout>
  )
})

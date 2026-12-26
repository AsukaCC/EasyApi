import { useInitialLoading, usePageLoading } from '@/composables/usePageLoading'
import { collectKeyOptions } from '@/utils/pageOptions'
import { computed, onMounted, onUnmounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { LiquidButton } from '@/components/liquid'
import { useAuthStore } from '@/stores/auth'
import { keysAPI, usageAPI } from '@/api'
import type { UserDashboardStats as UserStatsType } from '@/api/usage'
import AppLayout from '@/components/layout/AppLayout'
import LoadingState from '@/components/common/LoadingState'
import UserDashboardDynamicRateOffer from '@/components/user/dashboard/UserDashboardDynamicRateOffer'
import UserDashboardStats from '@/components/user/dashboard/UserDashboardStats'
import UserDashboardQuickActions from '@/components/user/dashboard/UserDashboardQuickActions'
import UserDashboardApiKeyUsage from '@/components/user/dashboard/UserDashboardApiKeyUsage'
import type { ApiKey, ModelStat, TrendDataPoint } from '@/types'
import { formatDateLocalInput } from '@/utils/format'
import * as ui from '@/ui/view'
import './DashboardView.css'

// Calendar dates keep the window at seven local days even across DST.
function weekEndingToday() {
  const today = new Date()
  const start = new Date(today)
  start.setDate(today.getDate() - 6)
  return { start_date: formatDateLocalInput(start), end_date: formatDateLocalInput(today) }
}

export default ui.view('DashboardView', [], [], [], () => {
  const { t } = useI18n()
  const auth = useAuthStore()
  const stats = ref<UserStatsType | null>(null)
  const apiKeys = ref<Pick<ApiKey, 'id' | 'name'>[]>([])
  const selectedKey = ref<string | null>(null)
  const selectedModel = ref<string | null>(null)
  const range = ref(weekEndingToday())
  const trend = ref<TrendDataPoint[]>([])
  const models = ref<ModelStat[]>([])
  const loadingStats = ref(true)
  const loadingKeys = ref(true)
  const loadingUsage = ref(true)
  const initialUsage = useInitialLoading(() => loadingUsage.value)
  const refreshing = computed(() => loadingStats.value || loadingKeys.value || loadingUsage.value)
  usePageLoading(refreshing)
  const keysFailed = ref(false)
  const statsFailed = ref(false)
  const usageFailed = ref(false)
  let refreshId = 0
  let usageId = 0
  let disposed = false
  let allTrend: TrendDataPoint[] | null = null

  async function loadStats(id: number) {
    loadingStats.value = true
    statsFailed.value = false
    try {
      const result = await usageAPI.getDashboardStats()
      if (!disposed && id === refreshId) stats.value = result
    } catch {
      if (!disposed && id === refreshId) statsFailed.value = true
    } finally {
      if (!disposed && id === refreshId) loadingStats.value = false
    }
  }

  async function loadKeys(id: number) {
    loadingKeys.value = true
    keysFailed.value = false
    try {
      const options = await collectKeyOptions(keysAPI.list, () => !disposed && id === refreshId)
      if (!options || disposed || id !== refreshId) return
      apiKeys.value = options
      if (selectedKey.value && !options.some(key => key.id === selectedKey.value)) {
        selectedKey.value = null
        void loadUsage(true)
      }
    } catch {
      if (!disposed && id === refreshId) keysFailed.value = true
    } finally {
      if (!disposed && id === refreshId) loadingKeys.value = false
    }
  }

  // Keep the key's full model list available while drilling down into one model.
  async function loadUsage(reloadScope = false) {
    const id = ++usageId
    const params = { ...range.value, granularity: 'day' as const, api_key_id: selectedKey.value ?? undefined }
    usageFailed.value = false
    loadingUsage.value = true
    if (reloadScope) allTrend = null
    try {
      if (!allTrend) {
        const snapshot = await usageAPI.getDashboardSnapshotV2({
          ...params, include_trend: true, include_model_stats: true, include_group_stats: false,
        })
        if (disposed || id !== usageId) return
        allTrend = snapshot.trend ?? []
        models.value = snapshot.models ?? []
        if (!models.value.some(item => item.model === selectedModel.value)) selectedModel.value = null
      }
      if (selectedModel.value) {
        const result = await usageAPI.getDashboardTrend({ ...params, model: selectedModel.value })
        if (!disposed && id === usageId) trend.value = result.trend ?? []
      } else {
        trend.value = allTrend
      }
    } catch {
      if (!disposed && id === usageId) {
        trend.value = []
        if (!allTrend) models.value = []
        usageFailed.value = true
      }
    } finally {
      if (!disposed && id === usageId) loadingUsage.value = false
    }
  }

  function refreshAll() {
    const id = ++refreshId
    range.value = weekEndingToday()
    void auth.refreshUser().catch(() => undefined)
    void loadStats(id)
    void loadKeys(id)
    void loadUsage(true)
  }

  onMounted(refreshAll)
  onUnmounted(() => { disposed = true })

  return () => (
    <AppLayout>
      <div className="personal-home flex min-w-0 flex-col gap-3">
        <UserDashboardDynamicRateOffer />
        {(statsFailed.value || keysFailed.value) && (
          <div className="flex flex-wrap items-center justify-between gap-2 text-sm text-destructive" role="alert">
            {t(statsFailed.value ? 'dashboard.overviewFailed' : 'dashboard.keysFailed')}
            <LiquidButton size="sm" variant="outline" onClick={refreshAll}>{t('common.retry')}</LiquidButton>
          </div>
        )}
        {stats.value ? (
          <UserDashboardStats stats={stats.value} balance={(auth.user?.available_balance ?? 0) - (auth.user?.overdraft_amount ?? 0)}
            bonus={auth.user?.bonus_balance ?? 0} isSimple={auth.isSimpleMode} />
        ) : loadingStats.value && <LoadingState variant="section" />}
        <UserDashboardApiKeyUsage
          refreshAction={<UserDashboardQuickActions
            refreshing={refreshing.value} onRefresh={refreshAll} />}
          range={range.value} trend={trend.value} models={models.value}
          noKeys={stats.value?.total_api_keys === 0 && !apiKeys.value.length}
          apiKeys={apiKeys.value} selectedKey={selectedKey.value} selectedModel={selectedModel.value}
          loading={initialUsage.value} failed={usageFailed.value} onRetry={() => void loadUsage(true)}
          onSelectKey={key => {
            if (selectedKey.value === key) return
            selectedKey.value = key
            void loadUsage(true)
          }}
          onSelectModel={model => {
            if (selectedModel.value === model) return
            selectedModel.value = model
            void loadUsage()
          }}
        />
      </div>
    </AppLayout>
  )
})

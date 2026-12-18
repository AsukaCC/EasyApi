import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { LiquidButton } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { useAuthStore } from '@/stores/auth'
import { keysAPI, usageAPI, userLevelAPI } from '@/api'
import type { UserDashboardStats as UserStatsType } from '@/api/usage'
import type { UserLevelDashboard } from '@/api/userLevel'
import AppLayout from '@/components/layout/AppLayout'
import LoadingState from '@/components/common/LoadingState'
import UserDashboardDynamicRateOffer from '@/components/user/dashboard/UserDashboardDynamicRateOffer'
import UserDashboardLevel from '@/components/user/dashboard/UserDashboardLevel'
import UserDashboardStats from '@/components/user/dashboard/UserDashboardStats'
import UserDashboardQuickActions from '@/components/user/dashboard/UserDashboardQuickActions'
import UserDashboardApiKeyUsage from '@/components/user/dashboard/UserDashboardApiKeyUsage'
import type { ApiKey, TrendDataPoint } from '@/types'
import { formatDateLocalInput } from '@/utils/format'
import './DashboardView.css'

import * as ui from '@/ui/view'

export default ui.view('DashboardView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const authStore = useAuthStore()
  const user = computed(() => authStore.user)
  const stats = ref<UserStatsType | null>(null)
  const apiKeyUsageTrend = ref<TrendDataPoint[]>([])
  const apiKeys = ref<ApiKey[]>([])
  const selectedApiKeyId = ref<string | null>(null)
  const loading = ref(false)
  const loadingApiKeys = ref(false)
  const levelProfile = ref<UserLevelDashboard | null>(null)
  const loadingLevel = ref(false)

  const startDate = formatDateLocalInput(new Date(Date.now() - 6 * 86400000))
  const endDate = formatDateLocalInput(new Date())
  let apiKeyTrendRequestVersion = 0

  async function loadStats() {
    loading.value = true
    void authStore.refreshUser().catch((error) => {
      console.error('Failed to refresh user:', error)
    })
    try {
      stats.value = await usageAPI.getDashboardStats()
    } catch (error) {
      console.error('Failed to load dashboard stats:', error)
    } finally {
      loading.value = false
    }
  }

  async function loadApiKeys() {
    try {
      const response = await keysAPI.list(1, 200, {
        sort_by: 'name',
        sort_order: 'asc',
      })
      apiKeys.value = response.items ?? []
      if (selectedApiKeyId.value && !apiKeys.value.some((apiKey) => apiKey.id === selectedApiKeyId.value)) {
        selectedApiKeyId.value = null
      }
    } catch (error) {
      console.error('Failed to load API keys for dashboard filter:', error)
    }
  }

  async function loadApiKeyUsage(apiKeyId = selectedApiKeyId.value) {
    const requestVersion = ++apiKeyTrendRequestVersion
    loadingApiKeys.value = true
    try {
      const response = await usageAPI.getDashboardTrend({
        start_date: startDate,
        end_date: endDate,
        granularity: 'day',
        api_key_id: apiKeyId || undefined,
      })
      if (requestVersion === apiKeyTrendRequestVersion) {
        apiKeyUsageTrend.value = response.trend ?? []
      }
    } catch (error) {
      if (requestVersion === apiKeyTrendRequestVersion) {
        console.error('Failed to load API key usage:', error)
        apiKeyUsageTrend.value = []
      }
    } finally {
      if (requestVersion === apiKeyTrendRequestVersion) {
        loadingApiKeys.value = false
      }
    }
  }

  function handleApiKeySelection(apiKeyId: string | null) {
    selectedApiKeyId.value = apiKeyId
    void loadApiKeyUsage(apiKeyId)
  }

  async function loadLevel() {
    loadingLevel.value = true
    try {
      levelProfile.value = await userLevelAPI.getCurrent()
    } catch (error) {
      console.error('Failed to load user level:', error)
      levelProfile.value = null
    } finally {
      loadingLevel.value = false
    }
  }

  function refreshAll() {
    void loadStats()
    void loadApiKeys()
    void loadApiKeyUsage()
    void loadLevel()
  }

  onMounted(refreshAll)

  const $ = ui.bindings({
    loading,
    refreshAll,
    t,
    stats,
    user,
    authStore,
    apiKeyUsageTrend,
    apiKeys,
    selectedApiKeyId,
    loadingApiKeys,
    handleApiKeySelection,
    levelProfile,
    loadingLevel,
  })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-6b7424f80': '',
        slots: {
          'header-actions': () => (
            <LiquidButton
              {...ui.props({
                'data-s-6b7424f80': '',
                variant: 'outline',
                size: 'sm',
                className: 'btn btn-secondary btn-sm',
                disabled: $.loading,
                onClick: $.refreshAll,
              })}
            >
              {<Icon {...ui.props({ 'data-s-6b7424f80': '', name: 'refresh', size: 'sm' })} />}{' '}
              {ui.text($.t('common.refresh'))}
            </LiquidButton>
          ),
        },
      })}
    >
      {
        <div data-s-6b7424f80="" className="dashboard-page">
          {
            <div data-s-6b7424f80="" className="dashboard-page__grid">
              {
                <div data-s-6b7424f80="" className="dashboard-page__main">
                  {$.loading ? (
                    <LoadingState
                      {...ui.props({
                        'data-s-6b7424f80': '',
                        variant: 'page',
                        className: 'dashboard-page__loading',
                      })}
                    />
                  ) : $.stats ? (
                    <div data-s-6b7424f80="" className="dashboard-page__stats">
                      {
                        <UserDashboardStats
                          {...ui.props({
                            'data-s-6b7424f80': '',
                            stats: $.stats,
                            balance: ($.user?.available_balance ?? 0) - ($.user?.overdraft_amount ?? 0),
                            isSimple: $.authStore.isSimpleMode,
                          })}
                        />
                      }
                    </div>
                  ) : null}
                  {$.stats ? (
                    <UserDashboardApiKeyUsage
                      {...ui.props({
                        'data-s-6b7424f80': '',
                        trend: $.apiKeyUsageTrend,
                        keyCount: $.stats.total_api_keys,
                        apiKeys: $.apiKeys,
                        selectedApiKeyId: $.selectedApiKeyId,
                        loading: $.loadingApiKeys,
                        onSelectKey: $.handleApiKeySelection,
                      })}
                    />
                  ) : null}
                </div>
              }
              {
                <div data-s-6b7424f80="" className="dashboard-page__side">
                  {<UserDashboardDynamicRateOffer {...ui.props({ 'data-s-6b7424f80': '' })} />}
                  {
                    <UserDashboardLevel
                      {...ui.props({
                        'data-s-6b7424f80': '',
                        profile: $.levelProfile,
                        loading: $.loadingLevel,
                      })}
                    />
                  }
                  {<UserDashboardQuickActions {...ui.props({ 'data-s-6b7424f80': '' })} />}
                </div>
              }
            </div>
          }
        </div>
      }
    </AppLayout>
  )
})

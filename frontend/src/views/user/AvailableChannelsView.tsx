import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed, onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import AppLayout from '@/components/layout/AppLayout'
import TablePageLayout from '@/components/layout/TablePageLayout'
import Icon from '@/components/icons/Icon'
import AvailableChannelsTable from '@/components/channels/AvailableChannelsTable'
import userChannelsAPI, { type UserAvailableChannel } from '@/api/channels'
import userGroupsAPI from '@/api/groups'
import { useAppStore } from '@/stores/app'
import { extractApiErrorMessage } from '@/utils/apiError'

import * as ui from '@/ui/view'

export default ui.view('AvailableChannelsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()

  const channels = ref<UserAvailableChannel[]>([])
  const userGroupRates = ref<Record<string, number>>({})
  const loading = ref(false)
  const searchQuery = ref('')

  const columnLabels = computed(() => ({
    name: t('availableChannels.columns.name'),
    description: t('availableChannels.columns.description'),
    platform: t('availableChannels.columns.platform'),
    groups: t('availableChannels.columns.groups'),
    supportedModels: t('availableChannels.columns.supportedModels'),
  }))

  /**
   * 搜索过滤：
   * - 命中渠道名/描述 → 整个渠道（所有 platforms）都保留
   * - 否则按 platform/group/model 维度在 sections 里过滤，保留有匹配的 section
   * - 所有 sections 都不匹配时，渠道本身被过滤掉
   */
  const filteredChannels = computed(() => {
    const q = searchQuery.value.trim().toLowerCase()
    if (!q) return channels.value
    return channels.value
      .map((ch) => {
        const nameHit = ch.name.toLowerCase().includes(q)
        const descHit = (ch.description || '').toLowerCase().includes(q)
        if (nameHit || descHit) return ch
        const matchingSections = ch.platforms.filter(
          (p) =>
            p.platform.toLowerCase().includes(q) ||
            p.groups.some((g) => g.name.toLowerCase().includes(q)) ||
            p.supported_models.some((m) => m.name.toLowerCase().includes(q)),
        )
        if (matchingSections.length === 0) return null
        return { ...ch, platforms: matchingSections }
      })
      .filter((ch): ch is UserAvailableChannel => ch !== null)
  })

  async function loadChannels() {
    loading.value = true
    try {
      // 渠道列表和用户专属倍率并发拉取。专属倍率失败不阻塞渠道展示——
      // 失败时只是无法渲染专属倍率角标，降级为仅显示默认倍率。
      const [list, rates] = await Promise.all([
        userChannelsAPI.getAvailable(),
        userGroupsAPI.getUserGroupRates().catch((err: unknown) => {
          console.error('Failed to load user group rates:', err)
          return {} as Record<string, number>
        }),
      ])
      channels.value = list
      userGroupRates.value = rates
    } catch (err: unknown) {
      appStore.showError(extractApiErrorMessage(err, t('common.error')))
    } finally {
      loading.value = false
    }
  }

  onMounted(loadChannels)

  const $ = ui.bindings({
    loadChannels,
    loading,
    t,
    searchQuery,
    columnLabels,
    filteredChannels,
    userGroupRates,
  })
  return () => (
    <AppLayout>
      {
        <TablePageLayout
          {...ui.props({
            slots: {
              actions: () => (
                <LiquidButton
                  {...ui.props({
                    variant: 'outline',
                    onClick: $.loadChannels,
                    disabled: $.loading,
                    className: '',
                    title: $.t('common.refresh', 'Refresh'),
                  })}
                >
                  {
                    <Icon
                      {...ui.props({
                        name: 'refresh',
                        size: 'md',
                        className: $.loading ? 'views-user-available-channels-view__icon-2' : '',
                      })}
                    />
                  }
                </LiquidButton>
              ),
              filters: () => (
                <div className="toolbar-surface toolbar-row">
                  {
                    <div className="views-user-available-channels-view__panel-3 toolbar-group--grow">
                      {
                        <Icon
                          {...ui.props({
                            name: 'search',
                            size: 'md',
                            className: 'views-user-available-channels-view__icon',
                          })}
                        />
                      }
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              type: 'text',
                              placeholder: $.t('availableChannels.searchPlaceholder'),
                              className: 'views-user-available-channels-view__field input',
                            },
                            ui.control(
                              'input',
                              'text',
                              $.searchQuery,
                              ($next: any) => {
                                $.searchQuery = $next
                              },
                              [],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </div>
                  }
                </div>
              ),
              table: () => (
                <AvailableChannelsTable
                  {...ui.props({
                    columns: $.columnLabels,
                    rows: $.filteredChannels,
                    loading: $.loading,
                    userGroupRates: $.userGroupRates,
                    pricingKeyPrefix: 'availableChannels.pricing',
                    noPricingLabel: $.t('availableChannels.noPricing'),
                    noModelsLabel: $.t('availableChannels.noModels'),
                    emptyLabel: $.t('availableChannels.empty'),
                  })}
                />
              ),
            },
          })}
        />
      }
    </AppLayout>
  )
})

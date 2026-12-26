import { useInitialLoading, usePageLoading } from '@/composables/usePageLoading'
import Pagination from '@/components/common/Pagination'
import { useListColumns } from '@/composables/useListColumns'
import { useLocalPagination } from '@/composables/useLocalPagination'
import { LiquidButton } from '@/components/liquid'
import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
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
  const loading = ref(true)
  const initialLoading = useInitialLoading(() => loading.value)
  usePageLoading(loading)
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
        const matchingSections = ch.platforms.flatMap((section) => {
          // Keep matches in the two-line preview and preserve the source order on reset.
          const exact = [], partial = [], rest = []
          for (const model of section.supported_models) {
            const name = model.name.toLowerCase()
            if (name === q) exact.push(model)
            else if (name.includes(q)) partial.push(model)
            else rest.push(model)
          }
          if (exact.length || partial.length) {
            return [{ ...section, supported_models: [...exact, ...partial, ...rest] }]
          }
          const sectionHit = section.platform.toLowerCase().includes(q) ||
            section.groups.some(group => group.name.toLowerCase().includes(q))
          return nameHit || descHit || sectionHit ? [section] : []
        })
        if (matchingSections.length === 0) return null
        return { ...ch, platforms: matchingSections }
      })
      .filter((ch): ch is UserAvailableChannel => ch !== null)
  })

  const columnSettings = useListColumns('channels', () =>
    Object.entries(columnLabels.value).map(([key, label]) => ({ key, label })),
  )
  const paging = useLocalPagination(() => filteredChannels.value)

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

  return () => (
    <AppLayout>
      <TablePageLayout slots={{
        filters: () => (
          <InputGroup className="w-full sm:max-w-80">
            <InputGroupAddon align="inline-start"><Icon name="search" size="sm" /></InputGroupAddon>
            <InputGroupInput type="search" value={searchQuery.value} aria-label={t('availableChannels.searchPlaceholder')}
              placeholder={t('availableChannels.searchPlaceholder')} onChange={event => { searchQuery.value = event.currentTarget.value; paging.reset() }} />
          </InputGroup>
        ),
        actions: () => (
          <>
            {columnSettings.picker()}
            <LiquidButton type="button" variant="outline" size="icon-sm" disabled={loading.value}
              aria-label={t('common.refresh')} title={t('common.refresh')} onClick={loadChannels}>
              <Icon name="refresh" size="sm" className={loading.value ? 'animate-spin' : ''} />
            </LiquidButton>
          </>
        ),
        table: () => (
          <AvailableChannelsTable key={paging.page.value + '-' + paging.pageSize.value}
            columns={columnLabels.value} isVisible={columnSettings.isVisible} rows={paging.rows.value} loading={initialLoading.value}
            userGroupRates={userGroupRates.value} pricingKeyPrefix="availableChannels.pricing"
            noPricingLabel={t('availableChannels.noPricing')} noModelsLabel={t('availableChannels.noModels')}
            emptyLabel={t('availableChannels.empty')} />
        ),
        pagination: () => (
          <Pagination page={paging.page.value} total={paging.total.value} pageSize={paging.pageSize.value}
            onUpdatePage={paging.updatePage} onUpdatePageSize={paging.updateSize} />
        ),
      }} />
    </AppLayout>
  )
})

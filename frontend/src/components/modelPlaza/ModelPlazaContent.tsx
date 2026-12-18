import LoadingState from '@/components/common/LoadingState'
import { LiquidEmpty } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import PlazaDescription from './PlazaDescription'
import Icon from '@/components/icons/Icon'
import PlazaFilterBar from './PlazaFilterBar'
import PlazaGroupSection from './PlazaGroupSection'
import type { ModelPlazaGroup, ModelPlazaResponse } from '@/api/modelPlaza'
import { useAuthStore } from '@/stores/auth'
import { combinedGroupUserRate } from '@/utils/formatters'
import './ModelPlazaContent.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ModelPlazaContent',
  ['response', 'loading', 'error', 'embedded'],
  [],
  ['loading', 'error', 'embedded'],
  (ctx) => {
    const props = ctx.inputs<{
      response: ModelPlazaResponse | null
      loading: boolean
      error?: boolean
      /** 后台内嵌形态(AppLayout 内)。 */
      embedded?: boolean
    }>()

    const { t } = useI18n()
    const authStore = useAuthStore()
    const isAuthenticated = computed(() => authStore.isAuthenticated)

    const selectedPlatform = ref<string>('all')
    const selectedGroupId = ref<string | 'all'>('all')
    const selectedRate = ref<number | 'all'>('all')
    const searchQuery = ref('')

    const searchActive = computed(() => searchQuery.value.trim() !== '')

    /** 前端展示和价格预估统一使用分组倍率 × 用户专属倍率。 */
    function effectiveRate(g: ModelPlazaGroup): number {
      return combinedGroupUserRate(g.rate_multiplier, g.user_rate_multiplier) ?? g.rate_multiplier
    }

    const platforms = computed(() =>
      [...new Set((props.response?.groups ?? []).map((g) => g.platform).filter(Boolean))].sort(),
    )

    const groupOptions = computed(() =>
      (props.response?.groups ?? []).map((g) => ({
        id: g.id,
        name: g.name,
        platform: g.platform,
        rate: effectiveRate(g),
      })),
    )

    /** 全量生效倍率;当前组合下不可用的项由 FilterBar 置灰而非隐藏。 */
    const rates = computed(() =>
      [...new Set((props.response?.groups ?? []).map(effectiveRate))].sort((a, b) => a - b),
    )

    /** 数据刷新后选中的倍率可能不复存在,重置为全部。 */
    watch(rates, (list) => {
      if (selectedRate.value !== 'all' && !list.includes(selectedRate.value)) {
        selectedRate.value = 'all'
      }
    })

    const filteredGroups = computed(() => {
      let groups = props.response?.groups ?? []
      if (selectedPlatform.value !== 'all') {
        groups = groups.filter((g) => g.platform === selectedPlatform.value)
      }
      if (selectedGroupId.value !== 'all') {
        groups = groups.filter((g) => g.id === selectedGroupId.value)
      }
      if (selectedRate.value !== 'all') {
        groups = groups.filter((g) => effectiveRate(g) === selectedRate.value)
      }
      // 模型名搜索:分组内只留命中的模型,整组无命中则隐藏该分组。
      const q = searchQuery.value.trim().toLowerCase()
      if (q) {
        groups = groups
          .map((g) => ({ ...g, models: g.models.filter((m) => m.name.toLowerCase().includes(q)) }))
          .filter((g) => g.models.length > 0)
      }
      // 专属倍率会改变生效值,不能只依赖后端按默认倍率的排序。
      return [...groups].sort((a, b) => effectiveRate(a) - effectiveRate(b) || a.name.localeCompare(b.name))
    })

    const $ = ui.bindings({
      t,
      isAuthenticated,
      platforms,
      groupOptions,
      rates,
      selectedPlatform,
      selectedGroupId,
      selectedRate,
      searchQuery,
      filteredGroups,
      searchActive,
    })
    return () => (
      <div data-s-154b711fd="" className="components-model-plaza-model-plaza-content__panel">
        {
          <header data-s-154b711fd="">
            {
              <h1 data-s-154b711fd="" className="components-model-plaza-model-plaza-content__heading">
                {ui.text($.t('modelPlaza.title'))}
              </h1>
            }
            {
              <p data-s-154b711fd="" className="components-model-plaza-model-plaza-content__description">
                {ui.text($.t('modelPlaza.description'))}
              </p>
            }
          </header>
        }
        {
          <PlazaDescription
            {...ui.props({
              'data-s-154b711fd': '',
              content: ctx.props.response?.description,
              className: 'components-model-plaza-model-plaza-content__panel-2',
            })}
          />
        }
        {!$.isAuthenticated ? (
          <p data-s-154b711fd="" className="components-model-plaza-model-plaza-content__description-2">
            {
              <Icon
                {...ui.props({
                  'data-s-154b711fd': '',
                  name: 'infoCircle',
                  size: 'xs',
                  className: 'components-model-plaza-model-plaza-content__icon',
                })}
              />
            }{' '}
            {ui.text($.t('modelPlaza.anonymousHint'))}
          </p>
        ) : null}
        {ctx.props.loading ? (
          <LoadingState {...ui.props({ 'data-s-154b711fd': '', variant: 'page' })} />
        ) : ctx.props.error ? (
          <div data-s-154b711fd="" className="components-model-plaza-model-plaza-content__panel-5">
            {ui.text($.t('modelPlaza.loadFailed'))}
          </div>
        ) : (
          <>
            {
              <PlazaFilterBar
                {...ui.props({
                  'data-s-154b711fd': '',
                  platforms: $.platforms,
                  groups: $.groupOptions,
                  rates: $.rates,
                  platform: $.selectedPlatform,
                  groupId: $.selectedGroupId,
                  rate: $.selectedRate,
                  search: $.searchQuery,
                  onUpdatePlatform: ($event: any) => {
                    $.selectedPlatform = $event
                  },
                  onUpdateGroupId: ($event: any) => {
                    $.selectedGroupId = $event
                  },
                  onUpdateRate: ($event: any) => {
                    $.selectedRate = $event
                  },
                  onUpdateSearch: ($event: any) => {
                    $.searchQuery = $event
                  },
                })}
              />
            }
            {$.filteredGroups.length > 0 ? (
              <div data-s-154b711fd="" className="components-model-plaza-model-plaza-content__panel">
                {ui.list($.filteredGroups, (g) => (
                  <PlazaGroupSection key={g.id} {...ui.props({ 'data-s-154b711fd': '', group: g })} />
                ))}
              </div>
            ) : (
              <LiquidEmpty {...ui.props({ 'data-s-154b711fd': '' })}>
                {ui.text($.searchActive ? $.t('modelPlaza.noSearchResult') : $.t('modelPlaza.empty'))}
              </LiquidEmpty>
            )}
          </>
        )}
      </div>
    )
  },
)

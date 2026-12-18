import { LiquidButton } from '@/components/liquid'
import { computed, nextTick, ref, type Ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import {
  formatDateTime,
  formatPointsFixed,
  formatReasoningEffort,
  reasoningEffortValuesEqual,
} from '@/utils/format'
import { formatCacheTokens, formatMultiplier } from '@/utils/formatters'
import { formatTokenPricePerMillion } from '@/utils/usagePricing'
import { getUsageServiceTierLabel, normalizeUsageServiceTier } from '@/utils/usageServiceTier'
import { resolveUsageRequestType } from '@/utils/usageRequestType'
import {
  LATENCY_BAR_CLASSES,
  LATENCY_BAR_FROM_CLASSES,
  LATENCY_BAR_TO_CLASSES,
  LATENCY_TEXT_CLASSES,
  durationSeverity,
  formatUsageOutputRate,
  firstTokenSeverity,
} from '@/utils/latencyHealth'
import {
  BILLING_MODE_TOKEN,
  getBillingModeLabel,
  getBillingModeBadgeClass,
  isImageUsage,
  getDisplayBillingMode,
  imageUnitPrice,
} from '@/utils/billingMode'
import {
  formatImageBillingSize,
  formatImageInputSize,
  formatImageOutputSize,
  formatImageSizeBreakdown,
  formatImageSizeSource,
  hasImageOutputTokens,
  textOutputTokens,
  hasImageOutputCost,
  hasImageInputTokens,
  textInputTokens,
  hasImageInputCost,
} from '@/utils/imageUsage'
import DataTable from '@/components/common/DataTable'
import EmptyState from '@/components/common/EmptyState'
import IpGeoCell from '@/components/common/IpGeoCell'
import Icon from '@/components/icons/Icon'
import { fetchBatch, getEntry } from '@/utils/ipGeoLookup'
import type { AdminUsageLog } from '@/types'
import type { Column } from '@/components/common/types'
import './UsageTable.css'

import * as ui from '@/ui/view'

export default ui.view(
  'UsageTable',
  [
    'data',
    'loading',
    'columns',
    'serverSideSort',
    'defaultSortKey',
    'defaultSortOrder',
    'costFractionDigits',
    'flat',
  ],
  ['onUserClick', 'onSort', 'onIpGeoBatchFailed'],
  [],
  (ctx) => {
    /** Prefer the API's safe upstream billing projection; retain a fallback for older admin responses. */
    function accountBilledUSD(row: {
      account_billed_points?: number | null
      total_cost?: number | null
      account_stats_cost?: number | null
      account_rate_multiplier?: number | null
    }): number {
      if (row.account_billed_points != null && Number.isFinite(row.account_billed_points)) {
        return row.account_billed_points
      }
      const base = row.account_stats_cost != null ? row.account_stats_cost : (row.total_cost ?? 0)
      const result = base * (row.account_rate_multiplier ?? 1)
      return Number.isNaN(result) ? 0 : result
    }

    function hasAccountBilledPoints(row: {
      account_billed_points?: number | null
      account_rate_multiplier?: number | null
    }): boolean {
      return row.account_billed_points != null || (showAccountBilling && row.account_rate_multiplier != null)
    }

    interface Props {
      data: AdminUsageLog[]
      loading?: boolean
      columns: Column[]
      serverSideSort?: boolean
      defaultSortKey?: string
      defaultSortOrder?: 'asc' | 'desc'
      showAccountBilling?: boolean
      showUpstreamEndpoint?: boolean
      /** Admins see requested-to-actual reasoning mappings; users only see the requested value. */
      showReasoningMapping?: boolean
      /** 用户及管理员费用统一使用的积分显示精度。 */
      costFractionDigits?: number
      /** 嵌入统一卡片内使用：去掉自身卡片外观 */
      flat?: boolean
    }

    const props = ctx.defaults<Props>({
      loading: false,
      serverSideSort: false,
      defaultSortKey: '',
      defaultSortOrder: 'asc',
      showAccountBilling: true,
      showUpstreamEndpoint: true,
      showReasoningMapping: true,
      costFractionDigits: 6,
      flat: false,
    })
    const emit = ctx.events<{
      userClick: [userID: string, email?: string]
      sort: [key: string, order: 'asc' | 'desc']
      ipGeoBatchFailed: []
    }>()
    const { t } = useI18n()
    const appStore = useAppStore()
    const copiedRequestId = ref<string | null>(null)
    const showAccountBilling = props.showAccountBilling
    const showUpstreamEndpoint = props.showUpstreamEndpoint
    const showReasoningMapping = props.showReasoningMapping
    const ipGeoBatchLoading = ref(false)

    const formatUsagePoints = (amount: number | null | undefined) =>
      formatPointsFixed(amount, props.costFractionDigits)

    const formatUsageUSD = (amount: number | null | undefined) => {
      const value = Number(amount ?? 0)
      return `$${(Number.isFinite(value) ? value : 0).toFixed(props.costFractionDigits)}`
    }

    const showIpGeoToolbar = computed(() => props.columns.some((col) => col.key === 'ip_address'))

    const normalizedUsageServiceTier = (row: AdminUsageLog): string | null =>
      normalizeUsageServiceTier(row.service_tier)

    const shouldShowUsageServiceTierBadge = (row: AdminUsageLog): boolean => {
      const tier = normalizedUsageServiceTier(row)
      return tier === 'priority' || tier === 'flex'
    }

    const isFastUsage = (row: AdminUsageLog): boolean => normalizedUsageServiceTier(row) === 'priority'

    const getUsageServiceTierBadgeClass = (row: AdminUsageLog): string =>
      isFastUsage(row)
        ? 'usage-request-badges__service-tier--fast'
        : 'usage-request-badges__service-tier--flex'

    const getUsageServiceTierTitle = (row: AdminUsageLog): string =>
      `${t('usage.serviceTier')}: ${getUsageServiceTierLabel(row.service_tier, t)}`

    const requestedReasoningEffort = (row: AdminUsageLog): string | null | undefined =>
      row.requested_reasoning_effort?.trim() || (showReasoningMapping ? row.reasoning_effort : null)

    const hasReasoningEffortMapping = (row: AdminUsageLog): boolean => {
      const requested = row.requested_reasoning_effort?.trim() || ''
      const actual = row.reasoning_effort?.trim() || ''
      return requested !== '' && actual !== '' && !reasoningEffortValuesEqual(requested, actual)
    }

    const sentUpstreamModel = (row: AdminUsageLog): string =>
      row.upstream_model?.trim() || row.model?.trim() || ''

    const normalizeModelVariant = (model: string): string =>
      model
        .trim()
        .toLowerCase()
        .replace(/-latest$/, '')
        .replace(/-\d{4}-\d{2}-\d{2}$/, '')
        .replace(/-\d{8}$/, '')

    const isLikelyModelVariant = (row: AdminUsageLog): boolean => {
      const sent = sentUpstreamModel(row)
      const response = row.upstream_response_model?.trim() || ''
      return sent !== '' && response !== '' && normalizeModelVariant(sent) === normalizeModelVariant(response)
    }

    const modelAuditTitle = (row: AdminUsageLog): string =>
      [
        `${t('usage.requestedModel')}: ${row.model || '-'}`,
        `${t('usage.sentUpstreamModel')}: ${sentUpstreamModel(row) || '-'}`,
        `${t('usage.upstreamResponseModel')}: ${row.upstream_response_model || '-'}`,
      ].join('\n')

    const currentPageIps = computed(() =>
      Array.from(new Set(props.data.map((row) => row.ip_address).filter((ip): ip is string => Boolean(ip)))),
    )

    const pendingIpCount = computed(() => {
      if (!showIpGeoToolbar.value) return 0
      return currentPageIps.value.filter((ip) => {
        const status = getEntry(ip).status
        return status === 'idle' || status === 'error'
      }).length
    })

    const handleBatchFetchIpGeo = async () => {
      ipGeoBatchLoading.value = true
      try {
        const ok = await fetchBatch(currentPageIps.value)
        if (!ok) emit('ipGeoBatchFailed')
      } finally {
        ipGeoBatchLoading.value = false
      }
    }

    const copyIdentifier = async (value: string, copiedMessage: string) => {
      try {
        await navigator.clipboard.writeText(value)
        copiedRequestId.value = value
        appStore.showSuccess(copiedMessage)
        window.setTimeout(() => {
          if (copiedRequestId.value === value) copiedRequestId.value = null
        }, 2000)
      } catch {
        appStore.showError(t('common.copyFailed'))
      }
    }

    const copyRequestId = (requestId: string) => copyIdentifier(requestId, t('admin.usage.requestIdCopied'))
    const copyUpstreamRequestId = (upstreamRequestId: string) =>
      copyIdentifier(upstreamRequestId, t('admin.usage.upstreamRequestIdCopied'))

    type TooltipSide = 'left' | 'right'

    interface TooltipPosition {
      x: number
      y: number
      arrowY: number
      side: TooltipSide
    }

    const createTooltipPosition = (): TooltipPosition => ({
      x: 0,
      y: 0,
      arrowY: 0,
      side: 'right',
    })

    const costTooltipElement = ref<HTMLElement | null>(null)
    const tokenTooltipElement = ref<HTMLElement | null>(null)

    // Tooltip state - cost
    const tooltipVisible = ref(false)
    const tooltipPosition = ref<TooltipPosition>(createTooltipPosition())
    const tooltipData = ref<AdminUsageLog | null>(null)

    // Tooltip state - token
    const tokenTooltipVisible = ref(false)
    const tokenTooltipPosition = ref<TooltipPosition>(createTooltipPosition())
    const tokenTooltipData = ref<AdminUsageLog | null>(null)

    const getRequestTypeLabel = (row: AdminUsageLog): string => {
      const requestType = resolveUsageRequestType(row)
      if (requestType === 'test') return t('usage.testRequest')
      if (requestType === 'cyber') return t('usage.cyber')
      if (requestType === 'live') return t('usage.live')
      if (requestType === 'ws_v2') return t('usage.ws')
      if (requestType === 'stream') return t('usage.stream')
      if (requestType === 'sync') return t('usage.sync')
      return t('usage.unknown')
    }

    const getRequestTypeBadgeClass = (row: AdminUsageLog): string => {
      const requestType = resolveUsageRequestType(row)
      if (requestType === 'cyber') return 'components-admin-usage-usage-table__state'
      if (requestType === 'live') return 'components-admin-usage-usage-table__state-2'
      if (requestType === 'ws_v2') return 'components-admin-usage-usage-table__state-3'
      if (requestType === 'stream') return 'components-admin-usage-usage-table__state-4'
      if (requestType === 'sync') return 'components-admin-usage-usage-table__state-5'
      return 'components-admin-usage-usage-table__state-6'
    }

    const formatUserAgent = (ua: string): string => {
      return ua
    }

    // 超过 1 分钟简化为 "Xm Ys"，免去人工换算（超过 1 小时再进位为 "Xh Ym"）
    const formatDuration = (ms: number | null | undefined): string => {
      if (ms == null) return '-'
      if (ms < 1000) return `${ms}ms`
      if (ms < 60_000) return `${(ms / 1000).toFixed(2)}s`
      const totalSec = Math.round(ms / 1000)
      if (totalSec < 3600) return `${Math.floor(totalSec / 60)}m ${totalSec % 60}s`
      return `${Math.floor(totalSec / 3600)}h ${Math.floor((totalSec % 3600) / 60)}m`
    }

    const placeTooltip = async (
      target: HTMLElement,
      element: Ref<HTMLElement | null>,
      position: Ref<TooltipPosition>,
    ) => {
      await nextTick()

      if (!element.value) return

      const viewportPadding = 12
      const anchorGap = 10
      const targetRect = target.getBoundingClientRect()
      const tooltipRect = element.value.getBoundingClientRect()
      const availableRight = window.innerWidth - targetRect.right - viewportPadding
      const availableLeft = targetRect.left - viewportPadding
      const side: TooltipSide =
        availableRight >= tooltipRect.width || availableRight >= availableLeft ? 'right' : 'left'
      const preferredX =
        side === 'right' ? targetRect.right + anchorGap : targetRect.left - anchorGap - tooltipRect.width
      const maxX = Math.max(viewportPadding, window.innerWidth - viewportPadding - tooltipRect.width)
      const x = Math.min(Math.max(preferredX, viewportPadding), maxX)
      const height = Math.min(tooltipRect.height, window.innerHeight - viewportPadding * 2)
      const anchorCenterY = targetRect.top + targetRect.height / 2
      const maxY = Math.max(viewportPadding, window.innerHeight - viewportPadding - height)
      const y = Math.min(Math.max(anchorCenterY - height / 2, viewportPadding), maxY)
      const arrowY = Math.min(Math.max(anchorCenterY - y, 14), Math.max(14, height - 14))

      position.value = { x, y, arrowY, side }
    }

    // Cost tooltip functions
    const showTooltip = (event: MouseEvent, row: AdminUsageLog) => {
      const target = event.currentTarget as HTMLElement
      tooltipData.value = row
      tooltipVisible.value = true
      void placeTooltip(target, costTooltipElement, tooltipPosition)
    }

    const hideTooltip = () => {
      tooltipVisible.value = false
      tooltipData.value = null
    }

    // Token tooltip functions
    const showTokenTooltip = (event: MouseEvent, row: AdminUsageLog) => {
      const target = event.currentTarget as HTMLElement
      tokenTooltipData.value = row
      tokenTooltipVisible.value = true
      void placeTooltip(target, tokenTooltipElement, tokenTooltipPosition)
    }

    const hideTokenTooltip = () => {
      tokenTooltipVisible.value = false
      tokenTooltipData.value = null
    }

    const $ = ui.bindings({
      t,
      pendingIpCount,
      ipGeoBatchLoading,
      handleBatchFetchIpGeo,
      showIpGeoToolbar,
      isLikelyModelVariant,
      modelAuditTitle,
      formatReasoningEffort,
      requestedReasoningEffort,
      showReasoningMapping,
      hasReasoningEffortMapping,
      showUpstreamEndpoint,
      getRequestTypeBadgeClass,
      getRequestTypeLabel,
      getUsageServiceTierBadgeClass,
      getUsageServiceTierTitle,
      isFastUsage,
      getUsageServiceTierLabel,
      shouldShowUsageServiceTierBadge,
      getBillingModeBadgeClass,
      getDisplayBillingMode,
      getBillingModeLabel,
      formatImageBillingSize,
      isImageUsage,
      formatCacheTokens,
      hasImageInputTokens,
      hasImageOutputTokens,
      showTokenTooltip,
      hideTokenTooltip,
      formatUsagePoints,
      showTooltip,
      hideTooltip,
      formatUsageUSD,
      accountBilledUSD,
      hasAccountBilledPoints,
      LATENCY_BAR_FROM_CLASSES,
      firstTokenSeverity,
      LATENCY_BAR_TO_CLASSES,
      durationSeverity,
      LATENCY_BAR_CLASSES,
      LATENCY_TEXT_CLASSES,
      formatDuration,
      formatUsageOutputRate,
      formatDateTime,
      copiedRequestId,
      copyRequestId,
      copyUpstreamRequestId,
      formatUserAgent,
      tokenTooltipPosition,
      tokenTooltipData,
      textInputTokens,
      textOutputTokens,
      tokenTooltipVisible,
      tooltipPosition,
      tooltipData,
      hasImageInputCost,
      hasImageOutputCost,
      formatTokenPricePerMillion,
      BILLING_MODE_TOKEN,
      formatImageSizeSource,
      formatImageInputSize,
      formatImageOutputSize,
      formatImageSizeBreakdown,
      imageUnitPrice,
      formatMultiplier,
      showAccountBilling,
      tooltipVisible,
    })
    return () => (
      <>
        {
          <div {...ui.dom({ className: ctx.props.flat ? '' : 'card overflow-hidden' })}>
            {$.showIpGeoToolbar ? (
              <div className="components-admin-usage-usage-table__panel">
                {$.pendingIpCount > 0 ? (
                  <span className="components-admin-usage-usage-table__text">
                    {ui.text(
                      $.t('usage.ipGeo.pending', {
                        count: $.pendingIpCount,
                      }),
                    )}
                  </span>
                ) : null}
                {
                  <LiquidButton
                    {...ui.props({
                      variant: 'ghost',
                      type: 'button',
                      className: 'components-admin-usage-usage-table__action',
                      disabled: $.ipGeoBatchLoading || $.pendingIpCount === 0,
                      onClick: $.handleBatchFetchIpGeo,
                    })}
                  >
                    {ui.text(
                      $.ipGeoBatchLoading ? $.t('usage.ipGeo.batchFetching') : $.t('usage.ipGeo.batchFetch'),
                    )}
                  </LiquidButton>
                }
              </div>
            ) : null}
            {
              <div className="components-admin-usage-usage-table__panel-2">
                {
                  <DataTable
                    {...ui.props({
                      columns: ctx.props.columns,
                      data: ctx.props.data,
                      loading: ctx.props.loading,
                      serverSideSort: ctx.props.serverSideSort,
                      defaultSortKey: ctx.props.defaultSortKey,
                      defaultSortOrder: ctx.props.defaultSortOrder,
                      onSort: (key: any, order: any) => ctx.emit('sort', key, order),
                      slots: {
                        'cell-user': ({ row }: any) => (
                          <div className="components-admin-usage-usage-table__panel-3">
                            {row.user?.email ? (
                              <LiquidButton
                                {...ui.props({
                                  variant: 'ghost',
                                  className: 'components-admin-usage-usage-table__action-2',
                                  onClick: () => {
                                    ctx.emit('userClick', row.user_id, row.user?.email)
                                  },
                                  title: $.t('admin.usage.clickToViewBalance'),
                                })}
                              >
                                {ui.text(row.user.email)}
                              </LiquidButton>
                            ) : (
                              <span className="components-admin-usage-usage-table__text-2">{'-'}</span>
                            )}
                            {row.user?.deleted_at ? (
                              <span className="components-admin-usage-usage-table__text-3">
                                {ui.text($.t('admin.usage.userDeletedBadge'))}
                              </span>
                            ) : null}
                            {
                              <span className="components-admin-usage-usage-table__text-4">
                                {'#'}
                                {ui.text(row.user_id)}
                              </span>
                            }
                          </div>
                        ),
                        'cell-username': ({ row }: any) => ui.text(row.user?.username || '-'),
                        'cell-api_key': ({ row }: any) => (
                          <span className="components-admin-usage-usage-table__text-5">
                            {ui.text(
                              row.request_type === 'test'
                                ? $.t('usage.testRequest')
                                : row.api_key?.name || '-',
                            )}
                          </span>
                        ),
                        'cell-account': ({ row }: any) => (
                          <span className="components-admin-usage-usage-table__text-5">
                            {ui.text(row.account?.name || '-')}
                          </span>
                        ),
                        'cell-model': ({ row }: any) => (
                          <div className="components-admin-usage-usage-table__panel-4">
                            {row.model_mapping_chain && row.model_mapping_chain.includes('→') ? (
                              <div className="components-admin-usage-usage-table__panel-5">
                                {ui.list(row.model_mapping_chain.split('→'), (step, i) => (
                                  <div
                                    key={i}
                                    {...ui.dom({
                                      className: [
                                        'components-admin-usage-usage-table__panel-6',
                                        i === 0
                                          ? 'components-admin-usage-usage-table__text-2'
                                          : 'components-admin-usage-usage-table__panel-31',
                                      ],
                                      style: i > 0 ? `padding-left: ${i * 0.75}rem` : '',
                                    })}
                                  >
                                    {i > 0 ? (
                                      <span className="components-admin-usage-usage-table__text-6">
                                        {'↳'}
                                      </span>
                                    ) : null}
                                    {ui.text(step)}
                                  </div>
                                ))}
                              </div>
                            ) : row.upstream_model && row.upstream_model !== row.model ? (
                              <div className="components-admin-usage-usage-table__panel-5">
                                {
                                  <div className="components-admin-usage-usage-table__panel-7">
                                    {ui.text(row.model)}
                                  </div>
                                }
                                {
                                  <div className="components-admin-usage-usage-table__panel-8">
                                    {
                                      <span className="components-admin-usage-usage-table__text-6">
                                        {'↳'}
                                      </span>
                                    }
                                    {ui.text(row.upstream_model)}
                                  </div>
                                }
                              </div>
                            ) : (
                              <span className="components-admin-usage-usage-table__text-2">
                                {ui.text(row.model)}
                              </span>
                            )}
                            {row.upstream_model_mismatch === true && row.upstream_response_model ? (
                              <div
                                {...ui.dom({
                                  className: [
                                    'components-admin-usage-usage-table__panel-9',
                                    $.isLikelyModelVariant(row)
                                      ? 'components-admin-usage-usage-table__panel-32'
                                      : 'components-admin-usage-usage-table__panel-33',
                                  ],
                                  title: $.modelAuditTitle(row),
                                })}
                              >
                                {
                                  <span className="components-admin-usage-usage-table__text-7">
                                    {'↳ '}
                                    {ui.text($.t('usage.upstreamResponseModel'))}
                                    {':'}
                                  </span>
                                }
                                {ui.text(row.upstream_response_model)}{' '}
                                {
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'components-admin-usage-usage-table__text-8',
                                        $.isLikelyModelVariant(row)
                                          ? 'components-admin-usage-usage-table__text-43'
                                          : 'components-admin-usage-usage-table__text-44',
                                      ],
                                    })}
                                  >
                                    {ui.text(
                                      $.isLikelyModelVariant(row)
                                        ? $.t('usage.modelVariant')
                                        : $.t('usage.modelMismatch'),
                                    )}
                                  </span>
                                }
                              </div>
                            ) : null}
                          </div>
                        ),
                        'cell-reasoning_effort': ({ row }: any) =>
                          $.showReasoningMapping && $.hasReasoningEffortMapping(row) ? (
                            <div className="usage-reasoning">
                              {
                                <span className="usage-reasoning__requested">
                                  {ui.text($.formatReasoningEffort($.requestedReasoningEffort(row)))}
                                </span>
                              }
                              {
                                <span className="usage-reasoning__actual">
                                  {<span aria-hidden="true">{'→'}</span>}{' '}
                                  {ui.text($.formatReasoningEffort(row.reasoning_effort))}
                                </span>
                              }
                            </div>
                          ) : (
                            <span className="components-admin-usage-usage-table__text-5">
                              {ui.text($.formatReasoningEffort($.requestedReasoningEffort(row)))}
                            </span>
                          ),
                        'cell-endpoint': ({ row }: any) => (
                          <div className="components-admin-usage-usage-table__panel-10">
                            {
                              <div className="components-admin-usage-usage-table__panel-11">
                                {
                                  <span className="components-admin-usage-usage-table__text-9">
                                    {ui.text($.t('usage.inbound'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-10">
                                    {ui.text(row.inbound_endpoint?.trim() || '-')}
                                  </span>
                                }
                              </div>
                            }
                            {$.showUpstreamEndpoint ? (
                              <div className="components-admin-usage-usage-table__panel-11">
                                {
                                  <span className="components-admin-usage-usage-table__text-9">
                                    {ui.text($.t('usage.upstream'))}
                                    {':'}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-10">
                                    {ui.text(row.upstream_endpoint?.trim() || '-')}
                                  </span>
                                }
                              </div>
                            ) : null}
                          </div>
                        ),
                        'cell-group': ({ row }: any) =>
                          row.group ? (
                            <span className="components-admin-usage-usage-table__text-11">
                              {ui.text(row.group.name)}
                            </span>
                          ) : (
                            <span className="components-admin-usage-usage-table__text-12">{'-'}</span>
                          ),
                        'cell-stream': ({ row }: any) => (
                          <div className="usage-request-badges">
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-admin-usage-usage-table__text-13',
                                    $.getRequestTypeBadgeClass(row),
                                  ],
                                })}
                              >
                                {ui.text($.getRequestTypeLabel(row))}
                              </span>
                            }
                            {$.shouldShowUsageServiceTierBadge(row) ? (
                              <span
                                {...ui.dom({
                                  'data-testid': 'usage-service-tier-badge',
                                  className: [
                                    'usage-request-badges__service-tier',
                                    $.getUsageServiceTierBadgeClass(row),
                                  ],
                                  title: $.getUsageServiceTierTitle(row),
                                })}
                              >
                                {$.isFastUsage(row) ? (
                                  <Icon {...ui.props({ name: 'bolt', size: 'xs', 'aria-hidden': 'true' })} />
                                ) : null}{' '}
                                {ui.text($.getUsageServiceTierLabel(row.service_tier, $.t))}
                              </span>
                            ) : null}
                            {row.native_compaction_v2 ? (
                              <span className="usage-request-badges__compaction">
                                {ui.text($.t('usage.nativeCompactionV2'))}
                              </span>
                            ) : null}
                          </div>
                        ),
                        'cell-billing_mode': ({ row }: any) => (
                          <span
                            {...ui.dom({
                              className: [
                                'components-admin-usage-usage-table__text-13',
                                $.getBillingModeBadgeClass($.getDisplayBillingMode(row)),
                              ],
                            })}
                          >
                            {ui.text($.getBillingModeLabel($.getDisplayBillingMode(row), $.t))}
                          </span>
                        ),
                        'cell-tokens': ({ row }: any) =>
                          $.isImageUsage(row) ? (
                            <div className="components-admin-usage-usage-table__panel-12">
                              {
                                <svg
                                  className="components-admin-usage-usage-table__icon"
                                  fill="none"
                                  stroke="currentColor"
                                  viewBox="0 0 24 24"
                                >
                                  {
                                    <path
                                      {...ui.dom({
                                        strokeLinecap: 'round',
                                        strokeLinejoin: 'round',
                                        strokeWidth: '2',
                                        d: 'M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z',
                                      })}
                                    />
                                  }
                                </svg>
                              }
                              {
                                <span className="components-admin-usage-usage-table__text-2">
                                  {ui.text(row.image_count)}
                                  {ui.text($.t('usage.imageUnit'))}
                                </span>
                              }
                              {
                                <span className="components-admin-usage-usage-table__text-14">
                                  {'('}
                                  {ui.text($.formatImageBillingSize(row, $.t))}
                                  {')'}
                                </span>
                              }
                            </div>
                          ) : (
                            <div className="components-admin-usage-usage-table__panel-12">
                              {
                                <div className="components-admin-usage-usage-table__panel-13">
                                  {
                                    <div className="components-admin-usage-usage-table__panel-14">
                                      {
                                        <div className="components-admin-usage-usage-table__panel-15">
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'arrowDown',
                                                size: 'sm',
                                                className: 'components-admin-usage-usage-table__icon-2',
                                              })}
                                            />
                                          }
                                          {
                                            <span className="components-admin-usage-usage-table__text-2">
                                              {ui.text(row.input_tokens?.toLocaleString() || 0)}
                                            </span>
                                          }
                                        </div>
                                      }
                                      {
                                        <div className="components-admin-usage-usage-table__panel-15">
                                          {
                                            <Icon
                                              {...ui.props({
                                                name: 'arrowUp',
                                                size: 'sm',
                                                className: 'components-admin-usage-usage-table__icon-3',
                                              })}
                                            />
                                          }
                                          {
                                            <span className="components-admin-usage-usage-table__text-2">
                                              {ui.text(row.output_tokens?.toLocaleString() || 0)}
                                            </span>
                                          }
                                        </div>
                                      }
                                    </div>
                                  }
                                  {row.cache_read_tokens > 0 || row.cache_creation_tokens > 0 ? (
                                    <div className="components-admin-usage-usage-table__panel-14">
                                      {row.cache_read_tokens > 0 ? (
                                        <div className="components-admin-usage-usage-table__panel-15">
                                          {
                                            <svg
                                              className="components-admin-usage-usage-table__icon-4"
                                              fill="none"
                                              stroke="currentColor"
                                              viewBox="0 0 24 24"
                                            >
                                              {
                                                <path
                                                  {...ui.dom({
                                                    strokeLinecap: 'round',
                                                    strokeLinejoin: 'round',
                                                    strokeWidth: '2',
                                                    d: 'M5 8h14M5 8a2 2 0 110-4h14a2 2 0 110 4M5 8v10a2 2 0 002 2h10a2 2 0 002-2V8m-9 4h4',
                                                  })}
                                                />
                                              }
                                            </svg>
                                          }
                                          {
                                            <span className="components-admin-usage-usage-table__text-15">
                                              {ui.text($.formatCacheTokens(row.cache_read_tokens))}
                                            </span>
                                          }
                                        </div>
                                      ) : null}
                                      {row.cache_creation_tokens > 0 ? (
                                        <div className="components-admin-usage-usage-table__panel-15">
                                          {
                                            <svg
                                              className="components-admin-usage-usage-table__icon-5"
                                              fill="none"
                                              stroke="currentColor"
                                              viewBox="0 0 24 24"
                                            >
                                              {
                                                <path
                                                  {...ui.dom({
                                                    strokeLinecap: 'round',
                                                    strokeLinejoin: 'round',
                                                    strokeWidth: '2',
                                                    d: 'M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z',
                                                  })}
                                                />
                                              }
                                            </svg>
                                          }
                                          {
                                            <span className="components-admin-usage-usage-table__text-16">
                                              {ui.text($.formatCacheTokens(row.cache_creation_tokens))}
                                            </span>
                                          }
                                          {row.cache_creation_1h_tokens > 0 ? (
                                            <span className="components-admin-usage-usage-table__text-17">
                                              {'1h'}
                                            </span>
                                          ) : null}
                                          {row.cache_ttl_overridden ? (
                                            <span
                                              {...ui.dom({
                                                title: $.t('usage.cacheTtlOverriddenHint'),
                                                className: 'components-admin-usage-usage-table__text-18',
                                              })}
                                            >
                                              {'R'}
                                            </span>
                                          ) : null}
                                        </div>
                                      ) : null}
                                    </div>
                                  ) : null}
                                  {$.hasImageInputTokens(row) ? (
                                    <div className="components-admin-usage-usage-table__panel-14">
                                      {
                                        <div className="components-admin-usage-usage-table__panel-15">
                                          {
                                            <svg
                                              className="components-admin-usage-usage-table__icon-6"
                                              fill="none"
                                              stroke="currentColor"
                                              viewBox="0 0 24 24"
                                            >
                                              {
                                                <path
                                                  {...ui.dom({
                                                    strokeLinecap: 'round',
                                                    strokeLinejoin: 'round',
                                                    strokeWidth: '2',
                                                    d: 'M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z',
                                                  })}
                                                />
                                              }
                                            </svg>
                                          }
                                          {
                                            <span className="components-admin-usage-usage-table__text-19">
                                              {ui.text(row.image_input_tokens.toLocaleString())}
                                            </span>
                                          }
                                        </div>
                                      }
                                    </div>
                                  ) : null}
                                  {$.hasImageOutputTokens(row) ? (
                                    <div className="components-admin-usage-usage-table__panel-14">
                                      {
                                        <div className="components-admin-usage-usage-table__panel-15">
                                          {
                                            <svg
                                              className="components-admin-usage-usage-table__icon-7"
                                              fill="none"
                                              stroke="currentColor"
                                              viewBox="0 0 24 24"
                                            >
                                              {
                                                <path
                                                  {...ui.dom({
                                                    strokeLinecap: 'round',
                                                    strokeLinejoin: 'round',
                                                    strokeWidth: '2',
                                                    d: 'M4 16l4.586-4.586a2 2 0 012.828 0L16 16m-2-2l1.586-1.586a2 2 0 012.828 0L20 14m-6-6h.01M6 20h12a2 2 0 002-2V6a2 2 0 00-2-2H6a2 2 0 00-2 2v12a2 2 0 002 2z',
                                                  })}
                                                />
                                              }
                                            </svg>
                                          }
                                          {
                                            <span className="components-admin-usage-usage-table__text-20">
                                              {ui.text(row.image_output_tokens.toLocaleString())}
                                            </span>
                                          }
                                        </div>
                                      }
                                    </div>
                                  ) : null}
                                </div>
                              }
                              {
                                <div
                                  {...ui.dom({
                                    className: 'components-admin-usage-usage-table__panel-16',
                                    onMouseEnter: ($event: any) => {
                                      $.showTokenTooltip($event, row)
                                    },
                                    onMouseLeave: $.hideTokenTooltip,
                                  })}
                                >
                                  {
                                    <div className="components-admin-usage-usage-table__panel-17">
                                      {
                                        <Icon
                                          {...ui.props({
                                            name: 'infoCircle',
                                            size: 'xs',
                                            className: 'components-admin-usage-usage-table__icon-8',
                                          })}
                                        />
                                      }
                                    </div>
                                  }
                                </div>
                              }
                            </div>
                          ),
                        'cell-cost': ({ row }: any) => (
                          <div className="components-admin-usage-usage-table__panel-3">
                            {
                              <div className="components-admin-usage-usage-table__panel-12">
                                {
                                  <span className="components-admin-usage-usage-table__text-21">
                                    {ui.text($.formatUsagePoints(row.actual_cost))}
                                  </span>
                                }
                                {row.long_context_billing_applied ? (
                                  <span
                                    data-testid="long-context-billing-marker"
                                    className="components-admin-usage-usage-table__text-22"
                                  >
                                    {'x2'}
                                  </span>
                                ) : null}
                                {
                                  <div
                                    {...ui.dom({
                                      className: 'components-admin-usage-usage-table__panel-16',
                                      onMouseEnter: ($event: any) => {
                                        $.showTooltip($event, row)
                                      },
                                      onMouseLeave: $.hideTooltip,
                                    })}
                                  >
                                    {
                                      <div className="components-admin-usage-usage-table__panel-17">
                                        {
                                          <Icon
                                            {...ui.props({
                                              name: 'infoCircle',
                                              size: 'xs',
                                              className: 'components-admin-usage-usage-table__icon-8',
                                            })}
                                          />
                                        }
                                      </div>
                                    }
                                  </div>
                                }
                              </div>
                            }
                            {$.hasAccountBilledPoints(row) ? (
                              <div className="components-admin-usage-usage-table__panel-18">
                                {ui.text($.t('usage.accountPointsShort'))}{' '}
                                {ui.text($.formatUsageUSD($.accountBilledUSD(row)))}
                              </div>
                            ) : null}
                          </div>
                        ),
                        'cell-latency': ({ row }: any) => (
                          <div className="components-admin-usage-usage-table__panel-19">
                            {
                              <span
                                {...ui.dom({
                                  className: [
                                    'components-admin-usage-usage-table__text-23',
                                    row.first_token_ms != null
                                      ? [
                                          'components-admin-usage-usage-table__text-45',
                                          $.LATENCY_BAR_FROM_CLASSES[
                                            $.firstTokenSeverity(row.first_token_ms)
                                          ],
                                          $.LATENCY_BAR_TO_CLASSES[$.durationSeverity(row.duration_ms ?? 0)],
                                        ]
                                      : $.LATENCY_BAR_CLASSES[$.durationSeverity(row.duration_ms ?? 0)],
                                  ],
                                  'aria-hidden': 'true',
                                })}
                              />
                            }
                            {
                              <div className="components-admin-usage-usage-table__panel-20">
                                {
                                  <span className="components-admin-usage-usage-table__text-24">
                                    {ui.text($.t('usage.latencyFirstToken'))}
                                  </span>
                                }
                                {row.first_token_ms != null ? (
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'components-admin-usage-usage-table__text-25',
                                        $.LATENCY_TEXT_CLASSES[$.firstTokenSeverity(row.first_token_ms)],
                                      ],
                                    })}
                                  >
                                    {ui.text($.formatDuration(row.first_token_ms))}
                                  </span>
                                ) : (
                                  <span className="components-admin-usage-usage-table__text-24">{'-'}</span>
                                )}
                                {
                                  <span className="components-admin-usage-usage-table__text-24">
                                    {ui.text($.t('usage.latencyDuration'))}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      className: [
                                        'components-admin-usage-usage-table__text-25',
                                        $.LATENCY_TEXT_CLASSES[$.durationSeverity(row.duration_ms ?? 0)],
                                      ],
                                    })}
                                  >
                                    {ui.text($.formatDuration(row.duration_ms))}
                                  </span>
                                }
                                {
                                  <span
                                    {...ui.dom({
                                      className: 'components-admin-usage-usage-table__text-24',
                                      title: $.t('usage.outputTpsHint'),
                                    })}
                                  >
                                    {ui.text($.t('usage.outputTps'))}
                                  </span>
                                }
                                {
                                  <span
                                    data-testid="output-tps"
                                    className="components-admin-usage-usage-table__text-25"
                                  >
                                    {ui.text($.formatUsageOutputRate(row))}
                                  </span>
                                }
                              </div>
                            }
                          </div>
                        ),
                        'cell-created_at': ({ value }: any) => (
                          <span className="components-admin-usage-usage-table__text-26">
                            {ui.text($.formatDateTime(value))}
                          </span>
                        ),
                        'cell-request_id': ({ row }: any) =>
                          row.request_id ? (
                            <div className="components-admin-usage-usage-table__panel-21">
                              {
                                <span
                                  {...ui.dom({
                                    className: 'components-admin-usage-usage-table__text-27',
                                    title: row.request_id,
                                  })}
                                >
                                  {ui.text(row.request_id)}
                                </span>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: [
                                      'components-admin-usage-usage-table__action-3',
                                      $.copiedRequestId === row.request_id
                                        ? 'components-admin-usage-usage-table__action-4'
                                        : '',
                                    ],
                                    title:
                                      $.copiedRequestId === row.request_id
                                        ? $.t('keys.copied')
                                        : $.t('keys.copyToClipboard'),
                                    onClick: () => {
                                      $.copyRequestId(row.request_id)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name: $.copiedRequestId === row.request_id ? 'check' : 'copy',
                                        size: 'sm',
                                        className: 'components-admin-usage-usage-table__icon-9',
                                      })}
                                    />
                                  }
                                </LiquidButton>
                              }
                            </div>
                          ) : (
                            <span className="components-admin-usage-usage-table__text-12">{'-'}</span>
                          ),
                        'cell-upstream_request_id': ({ row }: any) =>
                          row.upstream_request_id ? (
                            <div className="components-admin-usage-usage-table__panel-21">
                              {
                                <span
                                  {...ui.dom({
                                    className: 'components-admin-usage-usage-table__text-27',
                                    title: row.upstream_request_id,
                                  })}
                                >
                                  {ui.text(row.upstream_request_id)}
                                </span>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    variant: 'ghost',
                                    type: 'button',
                                    className: [
                                      'components-admin-usage-usage-table__action-3',
                                      $.copiedRequestId === row.upstream_request_id
                                        ? 'components-admin-usage-usage-table__action-4'
                                        : '',
                                    ],
                                    title:
                                      $.copiedRequestId === row.upstream_request_id
                                        ? $.t('keys.copied')
                                        : $.t('keys.copyToClipboard'),
                                    onClick: () => {
                                      $.copyUpstreamRequestId(row.upstream_request_id)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({
                                        name:
                                          $.copiedRequestId === row.upstream_request_id ? 'check' : 'copy',
                                        size: 'sm',
                                        className: 'components-admin-usage-usage-table__icon-9',
                                      })}
                                    />
                                  }
                                </LiquidButton>
                              }
                            </div>
                          ) : (
                            <span className="components-admin-usage-usage-table__text-12">{'-'}</span>
                          ),
                        'cell-user_agent': ({ row }: any) =>
                          row.user_agent ? (
                            <span
                              {...ui.dom({
                                className: 'components-admin-usage-usage-table__text-28',
                                title: row.user_agent,
                              })}
                            >
                              {ui.text($.formatUserAgent(row.user_agent))}
                            </span>
                          ) : (
                            <span className="components-admin-usage-usage-table__text-12">{'-'}</span>
                          ),
                        'cell-ip_address': ({ row }: any) =>
                          row.ip_address ? (
                            <div>
                              {
                                <span className="components-admin-usage-usage-table__text-29">
                                  {ui.text(row.ip_address)}
                                </span>
                              }
                              {<IpGeoCell {...ui.props({ ip: row.ip_address })} />}
                            </div>
                          ) : (
                            <span className="components-admin-usage-usage-table__text-12">{'-'}</span>
                          ),
                        empty: () => <EmptyState {...ui.props({ message: $.t('usage.noRecords') })} />,
                      },
                    })}
                  />
                }
              </div>
            }
          </div>
        }
        {
          <ui.Portal {...ui.props({ to: 'body' })}>
            {$.tokenTooltipVisible ? (
              <div
                {...ui.dom({
                  ref: ctx.attach('tokenTooltipElement', tokenTooltipElement),
                  className: ['usage-tooltip', `usage-tooltip--${$.tokenTooltipPosition.side}`],
                  role: 'tooltip',
                  style: {
                    left: $.tokenTooltipPosition.x + 'px',
                    top: $.tokenTooltipPosition.y + 'px',
                    '--usage-tooltip-arrow-y': $.tokenTooltipPosition.arrowY + 'px',
                  },
                })}
              >
                {
                  <div className="usage-tooltip__surface">
                    {
                      <div className="usage-tooltip__content">
                        {
                          <div>
                            {<div className="usage-tooltip__title">{ui.text($.t('usage.tokenDetails'))}</div>}
                            {$.tokenTooltipData &&
                            $.tokenTooltipData.input_tokens > 0 &&
                            !$.hasImageInputTokens($.tokenTooltipData) ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.inputTokens'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {ui.text($.tokenTooltipData.input_tokens.toLocaleString())}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tokenTooltipData &&
                            $.hasImageInputTokens($.tokenTooltipData) &&
                            $.textInputTokens($.tokenTooltipData) > 0 ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.inputTokens'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {ui.text($.textInputTokens($.tokenTooltipData).toLocaleString())}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tokenTooltipData && $.hasImageInputTokens($.tokenTooltipData) ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('usage.imageInputTokens'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-31">
                                    {ui.text($.tokenTooltipData.image_input_tokens.toLocaleString())}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tokenTooltipData &&
                            $.tokenTooltipData.output_tokens > 0 &&
                            !$.hasImageOutputTokens($.tokenTooltipData) ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.outputTokens'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {ui.text($.tokenTooltipData.output_tokens.toLocaleString())}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tokenTooltipData &&
                            $.hasImageOutputTokens($.tokenTooltipData) &&
                            $.textOutputTokens($.tokenTooltipData) > 0 ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.outputTokens'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {ui.text($.textOutputTokens($.tokenTooltipData).toLocaleString())}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tokenTooltipData && $.hasImageOutputTokens($.tokenTooltipData) ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('usage.imageOutputTokens'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-32">
                                    {ui.text($.tokenTooltipData.image_output_tokens.toLocaleString())}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tokenTooltipData && $.tokenTooltipData.cache_creation_tokens > 0 ? (
                              <div>
                                {$.tokenTooltipData.cache_creation_5m_tokens > 0 ||
                                $.tokenTooltipData.cache_creation_1h_tokens > 0 ||
                                ($.tokenTooltipData.cache_creation_30m_tokens ?? 0) > 0 ||
                                ($.tokenTooltipData.cache_creation_12h_tokens ?? 0) > 0 ? (
                                  <>
                                    {$.tokenTooltipData.cache_creation_5m_tokens > 0 ? (
                                      <div className="usage-tooltip__row">
                                        {
                                          <span className="components-admin-usage-usage-table__text-33">
                                            {ui.text($.t('admin.usage.cacheCreation5mTokens'))}{' '}
                                            {
                                              <span className="components-admin-usage-usage-table__text-34">
                                                {'5m'}
                                              </span>
                                            }
                                          </span>
                                        }
                                        {
                                          <span className="components-admin-usage-usage-table__text-30">
                                            {ui.text(
                                              $.tokenTooltipData.cache_creation_5m_tokens.toLocaleString(),
                                            )}
                                          </span>
                                        }
                                      </div>
                                    ) : null}
                                    {$.tokenTooltipData.cache_creation_1h_tokens > 0 ? (
                                      <div className="usage-tooltip__row">
                                        {
                                          <span className="components-admin-usage-usage-table__text-33">
                                            {ui.text($.t('admin.usage.cacheCreation1hTokens'))}{' '}
                                            {
                                              <span className="components-admin-usage-usage-table__text-35">
                                                {'1h'}
                                              </span>
                                            }
                                          </span>
                                        }
                                        {
                                          <span className="components-admin-usage-usage-table__text-30">
                                            {ui.text(
                                              $.tokenTooltipData.cache_creation_1h_tokens.toLocaleString(),
                                            )}
                                          </span>
                                        }
                                      </div>
                                    ) : null}
                                  </>
                                ) : (
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('admin.usage.cacheCreationTokens'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {ui.text($.tokenTooltipData.cache_creation_tokens.toLocaleString())}
                                      </span>
                                    }
                                  </div>
                                )}
                              </div>
                            ) : null}
                            {$.tokenTooltipData && $.tokenTooltipData.cache_ttl_overridden ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-33">
                                    {ui.text($.t('usage.cacheTtlOverriddenLabel'))}{' '}
                                    {
                                      <span className="components-admin-usage-usage-table__text-36">
                                        {'R-'}
                                        {ui.text(
                                          $.tokenTooltipData.cache_creation_1h_tokens > 0 ? '5m' : '1H',
                                        )}
                                      </span>
                                    }
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-37">
                                    {ui.text(
                                      $.tokenTooltipData.cache_creation_1h_tokens > 0
                                        ? $.t('usage.cacheTtlOverridden1h')
                                        : $.t('usage.cacheTtlOverridden5m'),
                                    )}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tokenTooltipData && $.tokenTooltipData.cache_read_tokens > 0 ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.cacheReadTokens'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {ui.text($.tokenTooltipData.cache_read_tokens.toLocaleString())}
                                  </span>
                                }
                              </div>
                            ) : null}
                          </div>
                        }
                        {
                          <div className="usage-tooltip__summary">
                            {
                              <span className="components-admin-usage-usage-table__text-14">
                                {ui.text($.t('usage.totalTokens'))}
                              </span>
                            }
                            {
                              <span className="components-admin-usage-usage-table__text-38">
                                {ui.text(
                                  (
                                    ($.tokenTooltipData?.input_tokens || 0) +
                                    ($.tokenTooltipData?.output_tokens || 0) +
                                    ($.tokenTooltipData?.cache_creation_tokens || 0) +
                                    ($.tokenTooltipData?.cache_read_tokens || 0)
                                  ).toLocaleString(),
                                )}
                              </span>
                            }
                          </div>
                        }
                      </div>
                    }
                    {<div className="usage-tooltip__arrow" />}
                  </div>
                }
              </div>
            ) : null}
          </ui.Portal>
        }
        {
          <ui.Portal {...ui.props({ to: 'body' })}>
            {$.tooltipVisible ? (
              <div
                {...ui.dom({
                  ref: ctx.attach('costTooltipElement', costTooltipElement),
                  className: ['usage-tooltip', `usage-tooltip--${$.tooltipPosition.side}`],
                  role: 'tooltip',
                  style: {
                    left: $.tooltipPosition.x + 'px',
                    top: $.tooltipPosition.y + 'px',
                    '--usage-tooltip-arrow-y': $.tooltipPosition.arrowY + 'px',
                  },
                })}
              >
                {
                  <div className="usage-tooltip__surface">
                    {
                      <div className="usage-tooltip__content">
                        {
                          <div className="usage-tooltip__section">
                            {<div className="usage-tooltip__title">{ui.text($.t('usage.costDetails'))}</div>}
                            {$.tooltipData && $.tooltipData.input_cost > 0 ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.inputCost'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {'$'}
                                    {ui.text($.tooltipData.input_cost.toFixed(6))}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tooltipData && $.hasImageInputCost($.tooltipData) ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('usage.imageInputCost'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-31">
                                    {'$'}
                                    {ui.text($.tooltipData.image_input_cost.toFixed(6))}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tooltipData && $.tooltipData.output_cost > 0 ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.outputCost'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {'$'}
                                    {ui.text($.tooltipData.output_cost.toFixed(6))}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tooltipData && $.hasImageOutputCost($.tooltipData) ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('usage.imageOutputCost'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-32">
                                    {'$'}
                                    {ui.text($.tooltipData.image_output_cost.toFixed(6))}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tooltipData &&
                            !$.isImageUsage($.tooltipData) &&
                            (!$.tooltipData.billing_mode ||
                              $.tooltipData.billing_mode === $.BILLING_MODE_TOKEN) ? (
                              <>
                                {$.tooltipData && $.textInputTokens($.tooltipData) > 0 ? (
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.inputTokenPrice'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-39">
                                        {ui.text(
                                          $.formatTokenPricePerMillion(
                                            $.tooltipData.input_cost,
                                            $.textInputTokens($.tooltipData),
                                          ),
                                        )}{' '}
                                        {ui.text($.t('usage.perMillionTokens'))}
                                      </span>
                                    }
                                  </div>
                                ) : null}
                                {$.tooltipData && $.hasImageInputTokens($.tooltipData) ? (
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageInputTokenPrice'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-31">
                                        {ui.text(
                                          $.formatTokenPricePerMillion(
                                            $.tooltipData.image_input_cost ?? 0,
                                            $.tooltipData.image_input_tokens,
                                          ),
                                        )}{' '}
                                        {ui.text($.t('usage.perMillionTokens'))}
                                      </span>
                                    }
                                  </div>
                                ) : null}
                                {$.tooltipData &&
                                $.tooltipData.output_cost > 0 &&
                                $.textOutputTokens($.tooltipData) > 0 ? (
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.outputTokenPrice'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-40">
                                        {ui.text(
                                          $.formatTokenPricePerMillion(
                                            $.tooltipData.output_cost,
                                            $.textOutputTokens($.tooltipData),
                                          ),
                                        )}{' '}
                                        {ui.text($.t('usage.perMillionTokens'))}
                                      </span>
                                    }
                                  </div>
                                ) : null}
                                {$.tooltipData && $.hasImageOutputTokens($.tooltipData) ? (
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageOutputTokenPrice'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-32">
                                        {ui.text(
                                          $.formatTokenPricePerMillion(
                                            $.tooltipData.image_output_cost ?? 0,
                                            $.tooltipData.image_output_tokens,
                                          ),
                                        )}{' '}
                                        {ui.text($.t('usage.perMillionTokens'))}
                                      </span>
                                    }
                                  </div>
                                ) : null}
                              </>
                            ) : $.tooltipData && $.isImageUsage($.tooltipData) ? (
                              <>
                                {
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageCount'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {ui.text($.tooltipData.image_count)}
                                        {ui.text($.t('usage.imageUnit'))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageBillingSize'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {ui.text($.formatImageBillingSize($.tooltipData, $.t))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageSizeSource'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {ui.text($.formatImageSizeSource($.tooltipData, $.t))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageInputSize'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {ui.text($.formatImageInputSize($.tooltipData, $.t))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageOutputSize'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {ui.text($.formatImageOutputSize($.tooltipData, $.t))}
                                      </span>
                                    }
                                  </div>
                                }
                                {$.formatImageSizeBreakdown($.tooltipData) ? (
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageSizeBreakdown'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {ui.text($.formatImageSizeBreakdown($.tooltipData))}
                                      </span>
                                    }
                                  </div>
                                ) : null}
                                {
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageUnitPrice'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-39">
                                        {'$'}
                                        {ui.text($.imageUnitPrice($.tooltipData).toFixed(6))}
                                      </span>
                                    }
                                  </div>
                                }
                                {
                                  <div className="usage-tooltip__row">
                                    {
                                      <span className="components-admin-usage-usage-table__text-14">
                                        {ui.text($.t('usage.imageTotalPrice'))}
                                      </span>
                                    }
                                    {
                                      <span className="components-admin-usage-usage-table__text-30">
                                        {'$'}
                                        {ui.text($.tooltipData.total_cost?.toFixed(6) || '0.000000')}
                                      </span>
                                    }
                                  </div>
                                }
                              </>
                            ) : (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('usage.unitPrice'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-39">
                                    {'$'}
                                    {ui.text($.tooltipData?.total_cost?.toFixed(6) || '0.000000')}
                                  </span>
                                }
                              </div>
                            )}
                            {$.tooltipData && $.tooltipData.cache_creation_cost > 0 ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.cacheCreationCost'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {'$'}
                                    {ui.text($.tooltipData.cache_creation_cost.toFixed(6))}
                                  </span>
                                }
                              </div>
                            ) : null}
                            {$.tooltipData && $.tooltipData.cache_read_cost > 0 ? (
                              <div className="usage-tooltip__row">
                                {
                                  <span className="components-admin-usage-usage-table__text-14">
                                    {ui.text($.t('admin.usage.cacheReadCost'))}
                                  </span>
                                }
                                {
                                  <span className="components-admin-usage-usage-table__text-30">
                                    {'$'}
                                    {ui.text($.tooltipData.cache_read_cost.toFixed(6))}
                                  </span>
                                }
                              </div>
                            ) : null}
                          </div>
                        }
                        {
                          <div className="usage-tooltip__meta">
                            {
                              <span className="components-admin-usage-usage-table__text-14">
                                {ui.text($.t('usage.serviceTier'))}
                              </span>
                            }
                            {
                              <span className="components-admin-usage-usage-table__text-41">
                                {ui.text($.getUsageServiceTierLabel($.tooltipData?.service_tier, $.t))}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div className="usage-tooltip__meta">
                            {
                              <span className="components-admin-usage-usage-table__text-14">
                                {ui.text($.t('usage.rate'))}
                              </span>
                            }
                            {
                              <span className="components-admin-usage-usage-table__text-38">
                                {ui.text($.formatMultiplier($.tooltipData?.rate_multiplier ?? 1))}
                                {'x'}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div className="usage-tooltip__meta">
                            {
                              <span className="components-admin-usage-usage-table__text-14">
                                {ui.text($.t('usage.original'))}
                              </span>
                            }
                            {
                              <span className="components-admin-usage-usage-table__text-30">
                                {'$'}
                                {ui.text($.tooltipData?.total_cost?.toFixed(6) || '0.000000')}
                              </span>
                            }
                          </div>
                        }
                        {
                          <div className="usage-tooltip__meta">
                            {
                              <span className="components-admin-usage-usage-table__text-14">
                                {ui.text($.t('usage.userBilled'))}
                              </span>
                            }
                            {
                              <span className="components-admin-usage-usage-table__text-42">
                                {ui.text($.formatUsagePoints($.tooltipData?.actual_cost))}
                              </span>
                            }
                          </div>
                        }
                        {$.showAccountBilling && $.tooltipData?.account_rate_multiplier != null ? (
                          <div className="usage-tooltip__summary">
                            {
                              <span className="components-admin-usage-usage-table__text-14">
                                {ui.text($.t('usage.accountMultiplier'))}
                              </span>
                            }
                            {
                              <span className="components-admin-usage-usage-table__text-38">
                                {ui.text($.formatMultiplier($.tooltipData?.account_rate_multiplier ?? 1))}
                                {'x'}
                              </span>
                            }
                          </div>
                        ) : null}
                        {$.tooltipData && $.hasAccountBilledPoints($.tooltipData) ? (
                          <div className="usage-tooltip__meta">
                            {
                              <span className="components-admin-usage-usage-table__text-14">
                                {ui.text($.t('usage.accountBilled'))}
                              </span>
                            }
                            {
                              <span className="components-admin-usage-usage-table__text-42">
                                {ui.text($.formatUsageUSD($.accountBilledUSD($.tooltipData)))}
                              </span>
                            }
                          </div>
                        ) : null}
                      </div>
                    }
                    {<div className="usage-tooltip__arrow" />}
                  </div>
                }
              </div>
            ) : null}
          </ui.Portal>
        }
      </>
    )
  },
)

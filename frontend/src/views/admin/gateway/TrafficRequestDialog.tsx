import { observer } from 'mobx-react-lite'
import { useState, type ReactNode } from 'react'
import { useI18n } from '@/i18n'
import { adminUsageAPI } from '@/api/admin/usage'
import type { OpsRequestDetail } from '@/api/admin/ops'
import type { AdminUsageLog } from '@/types'
import { useClipboard } from '@/composables/useClipboard'
import { formatDateTime, formatPointsFixed } from '@/utils/format'
import { formatMultiplier } from '@/utils/formatters'
import ReceiptReview from '@/components/admin/usage/ReceiptReview'
import BaseDialog from '@/components/common/BaseDialog'
import LoadingState from '@/components/common/LoadingState'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { useSample } from './useTraffic'

type Props = { onClose: () => void } & (
  | { record: AdminUsageLog, lookup?: never }
  | { lookup: OpsRequestDetail, record?: never }
)

function milliseconds(value?: number | null) {
  return value == null ? '—' : value.toLocaleString() + ' ms'
}

function Field({ label, children, wide }: { label: string, children?: ReactNode, wide?: boolean }) {
  return (
    <div className={wide ? 'min-w-0 col-span-2' : 'min-w-0'}>
      <dt className="mb-1 text-xs text-muted-foreground">{label}</dt>
      <dd className="break-words text-sm font-medium tabular-nums [overflow-wrap:anywhere]">
        {children === '' || children == null ? '—' : children}
      </dd>
    </div>
  )
}

function Block({ title, children }: { title: string, children: ReactNode }) {
  return (
    <section className="space-y-3 border-t border-border pt-4">
      <h3 className="text-sm font-semibold">{title}</h3>
      <dl className="grid grid-cols-2 gap-x-4 gap-y-3 sm:grid-cols-3">{children}</dl>
    </section>
  )
}

function Identifier({ id }: { id: string }) {
  const { t } = useI18n()
  const { copyToClipboard } = useClipboard()
  return (
    <span className="flex items-center gap-1">
      <code className="min-w-0 break-all text-xs">{id}</code>
      <LiquidButton size="icon-xs" variant="ghost" aria-label={t('gatewayTraffic.copyId')}
        onClick={() => void copyToClipboard(id, t('admin.usage.requestIdCopied'))}>
        <Icon name="copy" size="sm" />
      </LiquidButton>
    </span>
  )
}

const Detail = observer(function Detail({ row }: { row: AdminUsageLog }) {
  const { t } = useI18n()
  const accountCost = row.account_billed_points ?? (row.account_rate_multiplier == null
    ? undefined : (row.account_stats_cost ?? row.total_cost) * row.account_rate_multiplier)
  return (
    <div className="space-y-4">
      <dl className="grid grid-cols-2 gap-x-3 gap-y-4 rounded-xl bg-muted/50 p-4 sm:grid-cols-3">
        <Field label={t('usage.billedPoints')}>{formatPointsFixed(row.actual_cost, 8)}</Field>
        <Field label={t('usage.duration')}>{milliseconds(row.duration_ms)}</Field>
        <Field label={t('usage.firstToken')}>{milliseconds(row.first_token_ms)}</Field>
      </dl>
      <Block title={t('gatewayTraffic.identity')}>
        <Field label={t('usage.time')}>{formatDateTime(row.created_at)}</Field>
        {row.system_test ? <>
          <Field label={t('admin.usage.user')}><LiquidBadge variant="info" size="sm">{t('usage.systemTest')}</LiquidBadge></Field>
          <Field label={t('usage.testPurposeLabel')}>{row.test_purpose && t('usage.testPurpose.' + row.test_purpose)}</Field>
          <Field label={t('usage.testOutcomeLabel')}>{row.test_outcome && t('usage.testOutcome.' + row.test_outcome)}</Field>
        </> : <>
          <Field label={t('admin.usage.user')}>{row.user?.email || row.user?.username || row.user_id}</Field>
          <Field label={t('usage.apiKeyFilter')}>{row.request_type === 'test' ? t('usage.testRequest') : row.api_key?.name}</Field>
        </>}
        <Field label={t('admin.usage.requestId')} wide>{row.request_id && <Identifier id={row.request_id} />}</Field>
        {!row.system_test && <Field label={t('admin.usage.ipAddress')}>{row.ip_address}</Field>}
        {row.upstream_request_id && <Field label={t('admin.usage.upstreamRequestId')} wide>
          <Identifier id={row.upstream_request_id} />
        </Field>}
      </Block>
      <Block title={t('gatewayTraffic.routing')}>
        <Field label={t('usage.requestedModel')}>{row.model}</Field>
        <Field label={t('usage.sentUpstreamModel')}>{row.upstream_model || row.model}</Field>
        <Field label={t('usage.upstreamResponseModel')}>{row.upstream_response_model}</Field>
        <Field label={t('admin.usage.account')}>{row.account?.name || row.account_id}</Field>
        <Field label={t('admin.usage.group')}>{row.group?.name || row.group_id}</Field>
        <Field label={t('usage.type')}>{row.request_type === 'test' ? t('usage.testRequest')
          : row.openai_ws_mode || row.request_type === 'ws_v2' ? t('usage.ws')
            : row.request_type === 'live' ? t('usage.live') : t(row.stream ? 'usage.stream' : 'usage.sync')}</Field>
        <Field label={t('usage.inboundEndpoint')}>{row.inbound_endpoint}</Field>
        <Field label={t('usage.upstreamEndpoint')}>{row.upstream_endpoint}</Field>
        <Field label={t('usage.serviceTier')}>{row.service_tier}</Field>
      </Block>
      <Block title={t('gatewayTraffic.cost')}>
        <Field label={t('admin.usage.inputTokens')}>{row.input_tokens?.toLocaleString()}</Field>
        <Field label={t('admin.usage.outputTokens')}>{row.output_tokens?.toLocaleString()}</Field>
        <Field label={t('admin.usage.cacheReadTokens')}>{row.cache_read_tokens?.toLocaleString()}</Field>
        <Field label={t('admin.usage.cacheCreationTokens')}>{row.cache_creation_tokens?.toLocaleString()}</Field>
        <Field label={t('usage.rate')}>{row.rate_multiplier == null ? null : formatMultiplier(row.rate_multiplier)}</Field>
        <Field label={t('gatewayTraffic.accountCost')}>{accountCost == null ? null : '$' + accountCost.toFixed(8)}</Field>
      </Block>
    </div>
  )
})

// Reuse the row on the records screen. The time-window drilldown only has an ID and context.
export default observer(function TrafficRequestDialog({ record, lookup, onClose }: Props) {
  const { t } = useI18n()
  const [revision, retry] = useState(0)
  const query = lookup?.request_id ? {
    request_id: lookup.request_id, user_id: lookup.user_id || undefined,
    api_key_id: lookup.api_key_id || undefined, account_id: lookup.account_id || undefined,
    scope: 'all' as const, page: 1, page_size: 2, exact_total: true,
  } : null
  const sample = useSample(query && JSON.stringify(query), revision, signal => adminUsageAPI.list(query!, { signal }))
  const result = sample.value
  const ambiguous = result && (result.total > 1 || result.items.length > 1)
  const row = record ?? (!ambiguous && result?.items[0]?.request_id === lookup?.request_id ? result?.items[0] : null)
  return (
    <BaseDialog show title={t('gatewayTraffic.detailTitle')} width="wide" onClose={onClose}
      slots={row && row.request_id === 'client:' + row.id ? { footer: () => <ReceiptReview requestId={row.id} /> } : {}}>
      {row ? <Detail row={row} /> : sample.pending ? <LoadingState variant="page" /> : (
        <div className="grid gap-3">
          <p role="alert" className="text-sm text-muted-foreground">
            {t(sample.failed || sample.disabled ? 'gatewayTraffic.recordsFailed'
              : ambiguous ? 'gatewayTraffic.ambiguous' : 'gatewayTraffic.recordMissing')}
          </p>
          {lookup?.request_id && <Identifier id={lookup.request_id} />}
          {sample.failed && <LiquidButton variant="outline" onClick={() => retry(n => n + 1)}>
            {t('common.tryAgain')}
          </LiquidButton>}
        </div>
      )}
    </BaseDialog>
  )
})

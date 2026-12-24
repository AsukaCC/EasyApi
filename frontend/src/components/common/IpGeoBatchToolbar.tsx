import Icon from '@/components/icons/Icon'
import { LiquidButton } from '@/components/liquid'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { fetchBatch, getEntry } from '@/utils/ipGeoLookup'
import './IpGeoBatchToolbar.css'

import * as ui from '@/ui/view'

export default ui.view('IpGeoBatchToolbar', ['ips', 'compact'], ['onFailed'], ['compact'], (ctx) => {
  // 当前页 IP 批量地理查询工具条:传入原始 IP 列表(可含空值),内部去重;
  // 无 IP 时自身不渲染。批量失败 emit failed,由使用方弹提示。
  const props = ctx.inputs<{
    ips: Array<string | null | undefined>
    compact?: boolean
  }>()

  const emit = ctx.events<{
    (e: 'failed'): void
  }>()

  const { t } = useI18n()

  const uniqueIps = computed(() => Array.from(new Set(props.ips.filter((ip): ip is string => Boolean(ip)))))

  const pendingCount = computed(
    () =>
      uniqueIps.value.filter((ip) => {
        const status = getEntry(ip).status
        return status === 'idle' || status === 'error'
      }).length,
  )

  const loading = ref(false)

  const run = async () => {
    loading.value = true
    try {
      const ok = await fetchBatch(uniqueIps.value)
      if (!ok) emit('failed')
    } finally {
      loading.value = false
    }
  }

  return () => {
    if (!uniqueIps.value.length) return null
    const label = t(loading.value ? 'usage.ipGeo.batchFetching' : 'usage.ipGeo.batchFetch')
    const pending = pendingCount.value ? t('usage.ipGeo.pending', { count: pendingCount.value }) : ''
    if (props.compact) {
      return (
        <LiquidButton type="button" variant="outline" size="icon-sm" title={[label, pending].filter(Boolean).join(' · ')}
          aria-label={label} aria-description={pending || undefined} disabled={loading.value || !pendingCount.value} onClick={run}>
          <Icon name="globe" size="sm" />
        </LiquidButton>
      )
    }
    return (
      <div className="ip-geo-batch-toolbar">
        {pending && <span>{pending}</span>}
        <LiquidButton type="button" size="sm" variant="ghost" disabled={loading.value || !pendingCount.value} onClick={run}>
          {label}
        </LiquidButton>
      </div>
    )
  }
})

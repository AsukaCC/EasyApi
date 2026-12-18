import { LiquidButton } from '@/components/liquid'
import { computed, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { fetchBatch, getEntry } from '@/utils/ipGeoLookup'
import './IpGeoBatchToolbar.css'

import * as ui from '@/ui/view'

export default ui.view('IpGeoBatchToolbar', ['ips'], ['onFailed'], [], (ctx) => {
  // 当前页 IP 批量地理查询工具条:传入原始 IP 列表(可含空值),内部去重;
  // 无 IP 时自身不渲染。批量失败 emit failed,由使用方弹提示。
  const props = ctx.inputs<{
    ips: Array<string | null | undefined>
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

  const $ = ui.bindings({ t, pendingCount, loading, run, uniqueIps })
  return () =>
    $.uniqueIps.length > 0 ? (
      <div data-s-52b24f0d4="" className="ip-geo-batch-toolbar">
        {$.pendingCount > 0 ? (
          <span data-s-52b24f0d4="" className="ip-geo-batch-toolbar__status">
            {ui.text(
              $.t('usage.ipGeo.pending', {
                count: $.pendingCount,
              }),
            )}
          </span>
        ) : null}
        {
          <LiquidButton
            {...ui.props({
              'data-s-52b24f0d4': '',
              variant: 'ghost',
              type: 'button',
              className: 'ip-geo-batch-toolbar__fetch',
              disabled: $.loading || $.pendingCount === 0,
              onClick: $.run,
            })}
          >
            {ui.text($.loading ? $.t('usage.ipGeo.batchFetching') : $.t('usage.ipGeo.batchFetch'))}
          </LiquidButton>
        }
      </div>
    ) : null
})

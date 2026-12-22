import { LiquidButton, LiquidCheckboxField } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import UsageProgressBar from './UsageProgressBar'
import {
  refreshOpenCodeUsage,
  setOpenCodeAutoRefresh,
  type OpenCodeGoUsageState,
} from '@/api/admin/upstreamCapabilities'
import './OpenCodeGoUsageCell.css'

import * as ui from '@/ui/view'

export default ui.view('OpenCodeGoUsageCell', ['account'], ['onUpdated'], [], (ctx) => {
  const props = ctx.inputs<{ account: { id: string; opencode_go_usage?: OpenCodeGoUsageState } }>()
  const emit = ctx.events<{ updated: [value: OpenCodeGoUsageState] }>()
  const { t } = useI18n()
  const state = ref(props.account.opencode_go_usage)
  const busy = ref(false),
    error = ref('')
  let generation = 0
  watch(
    () => [props.account.id, props.account.opencode_go_usage] as const,
    () => {
      generation++
      state.value = props.account.opencode_go_usage
      error.value = ''
      busy.value = false
    },
  )
  const windows = computed(() => {
    const data = state.value?.snapshot?.data
    return [
      { label: '5h', value: data?.rolling, color: 'indigo' as const },
      { label: '7d', value: data?.weekly, color: 'emerald' as const },
      { label: '1m', value: data?.monthly, color: 'amber' as const },
    ]
      .filter((w) => w.value != null)
      .map((w) => ({ ...w, value: w.value! }))
  })
  async function run(action: () => Promise<OpenCodeGoUsageState>) {
    const current = ++generation
    busy.value = true
    error.value = ''
    try {
      const result = await action()
      if (current === generation) {
        state.value = result
        emit('updated', result)
      }
    } catch {
      if (current === generation) error.value = t('upstreamUpdate.queryFailed')
    } finally {
      if (current === generation) busy.value = false
    }
  }
  function refresh() {
    return run(() => refreshOpenCodeUsage(props.account.id))
  }
  function toggle(enabled: boolean) {
    return run(() => setOpenCodeAutoRefresh(props.account.id, enabled))
  }

  const $ = ui.bindings({ windows, t, state, busy, refresh, toggle, error })
  return () => (
    <div data-s-b043b917c="" className="opencode-usage" data-testid="opencode-go-usage-cell">
      {ui.list($.windows, (window) => (
        <UsageProgressBar
          key={window.label}
          {...ui.props({
            'data-s-b043b917c': '',
            label: window.label,
            utilization: window.value.percent,
            resetsAt: window.value.resets_at,
            color: window.color,
          })}
        />
      ))}
      {!$.windows.length ? <span data-s-b043b917c="">{ui.text($.t('upstreamUpdate.unknown'))}</span> : null}
      {$.state?.snapshot?.status !== 'ok' && $.state?.snapshot ? (
        <span data-s-b043b917c="" role="status">
          {ui.text($.t('upstreamUpdate.failed'))}
        </span>
      ) : null}
      {$.state?.snapshot?.fetched_at ? (
        <time {...ui.dom({ 'data-s-b043b917c': '', title: $.t('upstreamUpdate.updated') })}>
          {ui.text(new Date($.state.snapshot.fetched_at).toLocaleString())}
        </time>
      ) : null}
      {
        <div data-s-b043b917c="" className="opencode-usage__controls">
          {
            <LiquidButton
              {...ui.props({
                'data-s-b043b917c': '',
                variant: 'outline',
                type: 'button',
                size: 'xs', className: '',
                title: $.t('upstreamUpdate.refresh'),
                'aria-label': $.t('upstreamUpdate.refresh'),
                disabled: $.busy,
                onClick: $.refresh,
              })}
            >
              {<Icon {...ui.props({ 'data-s-b043b917c': '', name: 'refresh', size: 'sm' })} />}
            </LiquidButton>
          }
          {
            <label data-s-b043b917c="">
              {
                <LiquidCheckboxField
                  {...ui.props({
                    'data-s-b043b917c': '',
                    type: 'checkbox',
                    checked: $.state?.auto_refresh_enabled,
                    disabled: $.busy,
                    onNativeChange: ($event: any) => {
                      $.toggle(($event.target as HTMLInputElement).checked)
                    },
                  })}
                />
              }
              {ui.text($.t('upstreamUpdate.autoRefresh'))}
            </label>
          }
        </div>
      }
      {$.error ? (
        <span data-s-b043b917c="" role="alert">
          {ui.text($.error)}
        </span>
      ) : null}
    </div>
  )
})

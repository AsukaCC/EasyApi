import { computed } from '@/ui/state'
import type { Account } from '@/types'
import UsageProgressBar from './UsageProgressBar'
import './OllamaCloudUsageCell.css'

import * as ui from '@/ui/view'

export default ui.view('OllamaCloudUsageCell', ['account'], [], [], (ctx) => {
  // Only render historical snapshots. Never refresh a retired account.
  const props = ctx.inputs<{ account: Account }>()
  const state = computed(() => props.account.ollama_cloud_usage)
  const snapshot = computed(() => state.value?.snapshot)

  const $ = ui.bindings({ snapshot, state })
  return () =>
    $.state?.eligible ? (
      <div data-s-5b1e71b71="" className="ollama-usage-cell" data-testid="ollama-cloud-usage-cell">
        {$.snapshot?.data?.five_hour ? (
          <UsageProgressBar
            {...ui.props({
              'data-s-5b1e71b71': '',
              label: '5h',
              utilization: $.snapshot.data.five_hour.used_percent,
              resetsAt: $.snapshot.data.five_hour.reset_at,
              color: 'indigo',
              'data-testid': 'ollama-cloud-five-hour',
            })}
          />
        ) : null}
        {$.snapshot?.data?.seven_day ? (
          <UsageProgressBar
            {...ui.props({
              'data-s-5b1e71b71': '',
              label: '7d',
              utilization: $.snapshot.data.seven_day.used_percent,
              resetsAt: $.snapshot.data.seven_day.reset_at,
              color: 'emerald',
              'data-testid': 'ollama-cloud-seven-day',
            })}
          />
        ) : null}
      </div>
    ) : null
})

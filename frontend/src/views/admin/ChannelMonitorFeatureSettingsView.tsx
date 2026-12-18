import { onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import { buttonVariants } from '@asukacc/liquid-sc/button'
import AppLayout from '@/components/layout/AppLayout'
import Icon from '@/components/icons/Icon'
import Toggle from '@/components/common/Toggle'
import MonitorSettingsPanel from '@/features/channel-monitor-v2/MonitorSettingsPanel'
import { adminAPI } from '@/api'
import { useAdminSettingsStore, useAppStore } from '@/stores'
import { RouterLink } from '@/router/navigation'
import './ChannelMonitorFeatureSettingsView.css'

import * as ui from '@/ui/view'

export default ui.view('ChannelMonitorFeatureSettingsView', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const appStore = useAppStore()
  const adminSettingsStore = useAdminSettingsStore()
  const openDashboardLinkClass = buttonVariants({ variant: 'outline', size: 'sm' })
  const hideThroughput = ref(false)
  const loading = ref(true)
  const saving = ref(false)

  async function load() {
    loading.value = true
    try {
      const settings = await adminSettingsStore.loadSettings()
      hideThroughput.value = Boolean(settings.channel_monitor_hide_throughput)
    } catch {
      appStore.showError(t('admin.settings.featureManagement.loadFailed'))
    } finally {
      loading.value = false
    }
  }

  async function updateHideThroughput(next: boolean) {
    if (saving.value) return
    const previous = hideThroughput.value
    hideThroughput.value = next
    saving.value = true
    try {
      const settings = await adminAPI.settings.updateSettings({
        channel_monitor_hide_throughput: next,
      })
      hideThroughput.value = Boolean(settings.channel_monitor_hide_throughput)
      await Promise.all([appStore.fetchPublicSettings(true), adminSettingsStore.fetch(true)])
      appStore.showSuccess(t('common.saved'))
    } catch {
      hideThroughput.value = previous
      appStore.showError(t('admin.settings.featureManagement.saveFailed'))
    } finally {
      saving.value = false
    }
  }

  onMounted(load)

  const $ = ui.bindings({ openDashboardLinkClass, t, hideThroughput, loading, saving, updateHideThroughput })
  return () => (
    <AppLayout
      {...ui.props({
        'data-s-505f29bb7': '',
        slots: {
          'header-actions': () => (
            <RouterLink
              {...ui.props({
                'data-s-505f29bb7': '',
                className: $.openDashboardLinkClass,
                to: '/admin/channels/monitor',
              })}
            >
              {<Icon {...ui.props({ 'data-s-505f29bb7': '', name: 'chart', size: 'sm' })} />}{' '}
              {ui.text($.t('admin.settings.features.channelMonitor.openDashboard'))}
            </RouterLink>
          ),
        },
      })}
    >
      {
        <main data-s-505f29bb7="" className="channel-monitor-feature-settings">
          {
            <section data-s-505f29bb7="" className="card channel-monitor-feature-settings__privacy">
              {
                <div data-s-505f29bb7="" className="channel-monitor-feature-settings__copy">
                  {
                    <h2 data-s-505f29bb7="">
                      {ui.text($.t('admin.settings.features.channelMonitor.hideThroughput'))}
                    </h2>
                  }
                  {
                    <p data-s-505f29bb7="">
                      {ui.text($.t('admin.settings.features.channelMonitor.hideThroughputHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-505f29bb7="" className="channel-monitor-feature-settings__actions">
                  {
                    <Toggle
                      {...ui.props({
                        'data-s-505f29bb7': '',
                        modelValue: $.hideThroughput,
                        disabled: $.loading || $.saving,
                        onUpdateModelValue: $.updateHideThroughput,
                      })}
                    />
                  }
                </div>
              }
            </section>
          }
          {<MonitorSettingsPanel {...ui.props({ 'data-s-505f29bb7': '' })} />}
        </main>
      }
    </AppLayout>
  )
})

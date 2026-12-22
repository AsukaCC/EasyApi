import { LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { onMounted, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import {
  getOpenCodeSettings,
  saveOpenCodeSettings,
  type OpenCodeGoUsageSettings,
} from '@/api/admin/upstreamCapabilities'
import './OpenCodeUsageSettings.css'

import * as ui from '@/ui/view'

export default ui.view('OpenCodeUsageSettings', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const settings = ref<OpenCodeGoUsageSettings>(),
    busy = ref(false),
    error = ref('')
  async function load() {
    busy.value = true
    error.value = ''
    try {
      settings.value = await getOpenCodeSettings()
    } catch {
      error.value = t('upstreamUpdate.loadFailed')
    } finally {
      busy.value = false
    }
  }
  async function save() {
    if (!settings.value) return
    busy.value = true
    error.value = ''
    try {
      settings.value = await saveOpenCodeSettings(settings.value)
    } catch {
      error.value = t('upstreamUpdate.saveFailed')
    } finally {
      busy.value = false
    }
  }
  onMounted(load)

  const $ = ui.bindings({ t, save, settings, busy, load, error })
  return () => (
    <section data-s-e65cceab3="" className="opencode-settings">
      {<h3 data-s-e65cceab3="">{ui.text($.t('upstreamUpdate.openCode'))}</h3>}
      {$.settings ? (
        <form
          {...ui.dom({
            'data-s-e65cceab3': '',
            className: 'opencode-settings__form',
            onSubmit: ui.event(['prevent'], $.save),
          })}
        >
          {
            <label data-s-e65cceab3="">
              {
                <LiquidCheckboxField
                  {...ui.props(
                    { 'data-s-e65cceab3': '', type: 'checkbox' },
                    ui.control(
                      'input',
                      'checkbox',
                      $.settings.enabled,
                      ($next: any) => {
                        $.settings!.enabled = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
              {ui.text($.t('upstreamUpdate.autoRefresh'))}
            </label>
          }
          {
            <label data-s-e65cceab3="">
              {ui.text($.t('upstreamUpdate.interval'))}
              {
                <LiquidInput
                  {...ui.dom(
                    {
                      'data-s-e65cceab3': '',
                      className: 'input',
                      type: 'number',
                      min: '5',
                      max: '1440',
                      required: true,
                    },
                    ui.control(
                      'input',
                      'number',
                      $.settings.interval_minutes,
                      ($next: any) => {
                        $.settings!.interval_minutes = $next
                      },
                      ['number'],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-e65cceab3="">
              {ui.text($.t('upstreamUpdate.debounce'))}
              {
                <LiquidInput
                  {...ui.dom(
                    {
                      'data-s-e65cceab3': '',
                      className: 'input',
                      type: 'number',
                      min: '1',
                      max: '60',
                      required: true,
                    },
                    ui.control(
                      'input',
                      'number',
                      $.settings.debounce_minutes,
                      ($next: any) => {
                        $.settings!.debounce_minutes = $next
                      },
                      ['number'],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <LiquidButton
              {...ui.props({
                'data-s-e65cceab3': '',
                variant: 'outline',
                className: '',
                type: 'submit',
                disabled: $.busy,
              })}
            >
              {ui.text($.t('common.save'))}
            </LiquidButton>
          }
        </form>
      ) : (
        <LiquidButton
          {...ui.props({
            'data-s-e65cceab3': '',
            variant: 'outline',
            className: '',
            disabled: $.busy,
            onClick: $.load,
          })}
        >
          {<Icon {...ui.props({ 'data-s-e65cceab3': '', name: 'refresh', size: 'sm' })} />}
          {ui.text($.t('upstreamUpdate.refresh'))}
        </LiquidButton>
      )}
      {$.error ? (
        <p data-s-e65cceab3="" role="alert">
          {ui.text($.error)}
        </p>
      ) : null}
    </section>
  )
})

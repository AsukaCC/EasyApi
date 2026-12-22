import { LiquidButton, LiquidInput, LiquidCheckboxField } from '@/components/liquid'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import { adminAPI } from '@/api/admin'
import {
  getConfig,
  updateConfig,
  testAPIKeys,
  type ContentModerationConfig,
  type ModerationEngine,
} from '@/api/admin/riskControl'
import type { Proxy } from '@/types'
import './ModerationEngineSettings.css'

import * as ui from '@/ui/view'

export default ui.view('ModerationEngineSettings', [], ['onSaved'], [], (ctx) => {
  const emit = ctx.events<{ saved: [] }>()
  const { t } = useI18n()
  const engines: ModerationEngine[] = ['openai', 'typesafe']
  const selected = ref<ModerationEngine>('openai'),
    activeEngine = ref('openai'),
    busy = ref(false),
    message = ref(''),
    testPrompt = ref('')
  const profiles = ref<Partial<Record<ModerationEngine, ContentModerationConfig>>>({}),
    proxies = ref<Proxy[]>([])
  const keys = reactive({ openai: '', typesafe: '' }),
    clearKeys = reactive({ openai: false, typesafe: false })
  const draft = computed(() => profiles.value[selected.value])
  const proxyOptions = computed(() => [
    { value: null, label: t('upstreamUpdate.direct') },
    ...proxies.value.map((proxy) => ({ value: proxy.id, label: proxy.name })),
  ])
  function apply(config: ContentModerationConfig) {
    activeEngine.value = config.engine || 'openai'
    profiles.value = config.engine_configs || { openai: config }
    keys.openai = ''
    keys.typesafe = ''
    clearKeys.openai = false
    clearKeys.typesafe = false
  }
  async function load() {
    busy.value = true
    message.value = ''
    try {
      const config = await getConfig()
      apply(config)
      selected.value = config.engine || 'openai'
      proxies.value = await adminAPI.proxies.getAll()
    } catch {
      message.value = t('upstreamUpdate.loadFailed')
    } finally {
      busy.value = false
    }
  }
  async function save() {
    if (!draft.value) return
    busy.value = true
    message.value = ''
    const engine = selected.value,
      value = draft.value
    try {
      apply(
        await updateConfig({
          engine,
          engine_configs: {
            [engine]: {
              base_url: value.base_url,
              model: value.model,
              proxy_id: value.proxy_id,
              timeout_ms: value.timeout_ms,
              retry_count: value.retry_count,
              thresholds: value.thresholds,
              ...(keys[engine] ? { api_key: keys[engine] } : {}),
              clear_api_key: clearKeys[engine],
            },
          },
        }),
      )
      emit('saved')
    } catch {
      message.value = t('upstreamUpdate.saveFailed')
    } finally {
      busy.value = false
    }
  }
  async function test() {
    if (!draft.value) return
    busy.value = true
    message.value = ''
    try {
      const result = await testAPIKeys({
        engine: selected.value,
        base_url: draft.value.base_url,
        model: draft.value.model,
        proxy_id: draft.value.proxy_id,
        thresholds: draft.value.thresholds,
        timeout_ms: draft.value.timeout_ms,
        prompt: testPrompt.value,
        ...(keys[selected.value] ? { api_keys: [keys[selected.value]] } : {}),
      })
      message.value = result.items.every((item) => item.status === 'ok')
        ? t('upstreamUpdate.tested')
        : t('upstreamUpdate.queryFailed')
    } catch {
      message.value = t('upstreamUpdate.queryFailed')
    } finally {
      busy.value = false
    }
  }
  onMounted(load)

  const $ = ui.bindings({
    t,
    activeEngine,
    engines,
    selected,
    busy,
    draft,
    proxyOptions,
    keys,
    clearKeys,
    testPrompt,
    test,
    save,
    load,
    message,
  })
  return () => (
    <section data-s-151d9f6bf="" className="engine-settings">
      {<h3 data-s-151d9f6bf="">{ui.text($.t('upstreamUpdate.engine'))}</h3>}
      {
        <p data-s-151d9f6bf="">
          {ui.text($.t('upstreamUpdate.savedEngine'))}
          {': '}
          {ui.text($.activeEngine)}
        </p>
      }
      {
        <div data-s-151d9f6bf="" className="engine-settings__tabs" role="tablist">
          {ui.list($.engines, (engine) => (
            <LiquidButton
              key={engine}
              {...ui.props({
                'data-s-151d9f6bf': '',
                variant: 'outline',
                type: 'button',
                role: 'tab',
                'aria-selected': $.selected === engine,
                disabled: $.busy,
                className: '',
                onClick: () => {
                  $.selected = engine
                },
              })}
            >
              {ui.text(engine === 'typesafe' ? 'TypeSafe' : 'OpenAI')}
            </LiquidButton>
          ))}
        </div>
      }
      {$.draft ? (
        <div data-s-151d9f6bf="" className="engine-settings__fields">
          {
            <label data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.endpoint'))}
              {
                <LiquidInput
                  {...ui.dom(
                    { 'data-s-151d9f6bf': '', type: 'url', className: 'input' },
                    ui.control(
                      'input',
                      'url',
                      $.draft.base_url,
                      ($next: any) => {
                        $.draft!.base_url = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.model'))}
              {
                <LiquidInput
                  {...ui.dom(
                    { 'data-s-151d9f6bf': '', className: 'input' },
                    ui.control(
                      'input',
                      '',
                      $.draft.model,
                      ($next: any) => {
                        $.draft!.model = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <label data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.proxy'))}
              {
                <Select
                  {...ui.props({
                    'data-s-151d9f6bf': '',
                    options: $.proxyOptions,
                    searchable: false,
                    modelValue: $.draft.proxy_id,
                    onUpdateModelValue: ($next: any) => {
                      $.draft!.proxy_id = $next
                    },
                  })}
                />
              }
            </label>
          }
          {
            <label data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.timeout'))}
              {
                <LiquidInput
                  {...ui.dom(
                    { 'data-s-151d9f6bf': '', type: 'number', min: '100', max: '60000', className: 'input' },
                    ui.control(
                      'input',
                      'number',
                      $.draft.timeout_ms,
                      ($next: any) => {
                        $.draft!.timeout_ms = $next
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
            <label data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.retries'))}
              {
                <LiquidInput
                  {...ui.dom(
                    { 'data-s-151d9f6bf': '', type: 'number', min: '0', max: '5', className: 'input' },
                    ui.control(
                      'input',
                      'number',
                      $.draft.retry_count,
                      ($next: any) => {
                        $.draft!.retry_count = $next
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
            <label data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.key'))}
              {
                <LiquidInput passwordToggle={false}
                  {...ui.dom(
                    {
                      'data-s-151d9f6bf': '',
                      type: 'password',
                      autoComplete: 'new-password',
                      className: 'input',
                      placeholder: $.t('upstreamUpdate.keyPlaceholder'),
                    },
                    ui.control(
                      'input',
                      'password',
                      $.keys[$.selected],
                      ($next: any) => {
                        $.keys[$.selected] = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <p data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.configuredKeys'))}
              {': '}
              {ui.text($.draft.api_key_count)}
            </p>
          }
          {
            <label data-s-151d9f6bf="">
              {
                <LiquidCheckboxField
                  {...ui.props(
                    { 'data-s-151d9f6bf': '', type: 'checkbox' },
                    ui.control(
                      'input',
                      'checkbox',
                      $.clearKeys[$.selected],
                      ($next: any) => {
                        $.clearKeys[$.selected] = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
              {ui.text($.t('upstreamUpdate.clearKeys'))}
            </label>
          }
          {
            <details data-s-151d9f6bf="" className="engine-settings__thresholds">
              {<summary data-s-151d9f6bf="">{ui.text($.t('upstreamUpdate.thresholds'))}</summary>}
              {
                <div data-s-151d9f6bf="" className="engine-settings__fields">
                  {ui.list($.draft.thresholds, (_, category) => (
                    <label key={category} data-s-151d9f6bf="">
                      {ui.text(category)}
                      {
                        <LiquidInput
                          {...ui.dom(
                            {
                              'data-s-151d9f6bf': '',
                              className: 'input',
                              type: 'number',
                              min: '0',
                              max: '1',
                              step: '0.01',
                            },
                            ui.control(
                              'input',
                              'number',
                              $.draft!.thresholds[category],
                              ($next: any) => {
                                $.draft!.thresholds[category] = $next
                              },
                              ['number'],
                              undefined,
                            ),
                          )}
                        />
                      }
                    </label>
                  ))}
                </div>
              }
            </details>
          }
          {
            <label data-s-151d9f6bf="">
              {ui.text($.t('upstreamUpdate.testPrompt'))}
              {
                <LiquidInput
                  {...ui.dom(
                    { 'data-s-151d9f6bf': '', className: 'input' },
                    ui.control(
                      'input',
                      '',
                      $.testPrompt,
                      ($next: any) => {
                        $.testPrompt = $next
                      },
                      [],
                      undefined,
                    ),
                  )}
                />
              }
            </label>
          }
          {
            <div data-s-151d9f6bf="" className="engine-settings__actions">
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-151d9f6bf': '',
                    variant: 'outline',
                    type: 'button',
                    className: '',
                    disabled: $.busy || !$.testPrompt.trim(),
                    onClick: $.test,
                  })}
                >
                  {ui.text($.t('upstreamUpdate.test'))}
                </LiquidButton>
              }
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-151d9f6bf': '',
                    type: 'button',
                    className: '',
                    disabled: $.busy,
                    onClick: $.save,
                  })}
                >
                  {ui.text($.t('common.save'))}
                </LiquidButton>
              }
            </div>
          }
        </div>
      ) : (
        <LiquidButton
          {...ui.props({
            'data-s-151d9f6bf': '',
            variant: 'outline',
            className: '',
            disabled: $.busy,
            onClick: $.load,
          })}
        >
          {<Icon {...ui.props({ 'data-s-151d9f6bf': '', name: 'refresh', size: 'sm' })} />}
          {ui.text($.t('upstreamUpdate.refresh'))}
        </LiquidButton>
      )}
      {$.message ? (
        <p data-s-151d9f6bf="" role="status">
          {ui.text($.message)}
        </p>
      ) : null}
    </section>
  )
})

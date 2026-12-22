import LoadingSpinner from './LoadingSpinner'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref, reactive, computed, onMounted, onUnmounted, nextTick, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import Icon from '@/components/icons/Icon'
import type { Proxy } from '@/types'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import './ProxySelector.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ProxySelector',
  ['modelValue', 'proxies', 'disabled'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    const { t } = useI18n()

    interface ProxyTestResult {
      success: boolean
      message: string
      latency_ms?: number
      ip_address?: string
      city?: string
      region?: string
      country?: string
    }

    interface Props {
      modelValue: string | null
      proxies: Proxy[]
      disabled?: boolean
    }

    const props = ctx.defaults<Props>({
      disabled: false,
    })

    const emit = ctx.events<{
      'update:modelValue': [value: string | null]
    }>()

    const isOpen = ref(false)
    const searchQuery = ref('')
    const containerRef = ref<HTMLElement | null>(null)
    const triggerRef = ref<HTMLButtonElement | null>(null)
    const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, isOpen, {
      maxWidth: 480,
      align: 'start',
      minComfortableHeight: 220,
      zIndex: 100000020,
    })
    const searchInputRef = ref<HTMLInputElement | null>(null)

    // Test state
    const testResults = reactive<Record<string, ProxyTestResult>>({})
    const testingProxyIds = reactive(new Set<string>())
    const batchTesting = ref(false)

    const selectedProxy = computed(() => {
      if (props.modelValue == null || props.modelValue === '') return null
      return props.proxies.find((p) => p.id === props.modelValue) || null
    })

    const isNoProxySelected = computed(() => props.modelValue == null || props.modelValue === '')

    const selectedLabel = computed(() => {
      if (!selectedProxy.value) {
        return t('admin.accounts.noProxy')
      }
      const proxy = selectedProxy.value
      return `${proxy.name} (${proxy.protocol}://${proxy.host}:${proxy.port})`
    })

    const filteredProxies = computed(() => {
      if (!searchQuery.value) {
        return props.proxies
      }
      const query = searchQuery.value.toLowerCase()
      return props.proxies.filter((proxy) => {
        const name = proxy.name.toLowerCase()
        const host = proxy.host.toLowerCase()
        return name.includes(query) || host.includes(query)
      })
    })

    const toggle = () => {
      if (props.disabled) return
      isOpen.value = !isOpen.value
      if (isOpen.value) {
        nextTick(() => {
          searchInputRef.value?.focus()
        })
      }
    }

    const selectOption = (value: string | null) => {
      emit('update:modelValue', value)
      isOpen.value = false
      searchQuery.value = ''
    }

    const handleTestProxy = async (proxy: Proxy) => {
      if (testingProxyIds.has(proxy.id)) return

      testingProxyIds.add(proxy.id)
      try {
        const result = await adminAPI.proxies.testProxy(proxy.id)
        testResults[proxy.id] = result
      } catch (error: any) {
        testResults[proxy.id] = {
          success: false,
          message: error.response?.data?.detail || 'Test failed',
        }
      } finally {
        testingProxyIds.delete(proxy.id)
      }
    }

    const handleBatchTest = async () => {
      if (batchTesting.value || props.proxies.length === 0) return

      batchTesting.value = true

      // Test all proxies in parallel
      const testPromises = props.proxies.map(async (proxy) => {
        testingProxyIds.add(proxy.id)
        try {
          const result = await adminAPI.proxies.testProxy(proxy.id)
          testResults[proxy.id] = result
        } catch (error: any) {
          testResults[proxy.id] = {
            success: false,
            message: error.response?.data?.detail || 'Test failed',
          }
        } finally {
          testingProxyIds.delete(proxy.id)
        }
      })

      await Promise.all(testPromises)
      batchTesting.value = false
    }

    const handleClickOutside = (event: MouseEvent) => {
      const target = event.target as Node
      if (containerRef.value?.contains(target) || panelRef.value?.contains(target)) return
      isOpen.value = false
      searchQuery.value = ''
    }

    const handleEscape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && isOpen.value) {
        isOpen.value = false
        searchQuery.value = ''
      }
    }

    onMounted(() => {
      document.addEventListener('click', handleClickOutside)
      document.addEventListener('keydown', handleEscape)
    })

    watch(
      () => props.disabled,
      (disabled) => {
        if (disabled) isOpen.value = false
      },
    )

    onUnmounted(() => {
      document.removeEventListener('click', handleClickOutside)
      document.removeEventListener('keydown', handleEscape)
    })

    const $ = ui.bindings({
      toggle,
      isOpen,
      selectedLabel,
      panelStyle,
      t,
      searchQuery,
      batchTesting,
      handleBatchTest,
      selectOption,
      isNoProxySelected,
      filteredProxies,
      testResults,
      testingProxyIds,
      handleTestProxy,
    })
    return () => (
      <div
        {...ui.dom({
          'data-s-9a544af7d': '',
          className: 'components-common-proxy-selector__panel',
          ref: ctx.attach('containerRef', containerRef),
        })}
      >
        {
          <LiquidButton variant="outline"
            {...ui.dom({
              'data-s-9a544af7d': '',
              ref: ctx.attach('triggerRef', triggerRef),
              type: 'button',
              onClick: $.toggle,
              disabled: ctx.props.disabled,
              className: [
                'select-trigger',
                $.isOpen && 'select-trigger-open',
                ctx.props.disabled && 'select-trigger-disabled',
              ],
            })}
          >
            {
              <span data-s-9a544af7d="" className="select-value">
                {ui.text($.selectedLabel)}
              </span>
            }
            {
              <span data-s-9a544af7d="" className="select-icon">
                {
                  <Icon
                    {...ui.props({
                      'data-s-9a544af7d': '',
                      name: 'chevronDown',
                      size: 'md',
                      className: [
                        'components-common-proxy-selector__icon-6',
                        $.isOpen && 'components-common-proxy-selector__icon-7',
                      ],
                    })}
                  />
                }
              </span>
            }
          </LiquidButton>
        }
        {
          <ui.Portal {...ui.props({ 'data-s-9a544af7d': '', to: 'body' })}>
            {
              <ui.Transition {...ui.props({ 'data-s-9a544af7d': '', name: 'select-dropdown' })}>
                {$.isOpen ? (
                  <div
                    {...ui.dom({
                      'data-s-9a544af7d': '',
                      ref: ctx.attach('panelRef', panelRef),
                      className: 'select-dropdown-portal dropdown dropdown--portal',
                      style: $.panelStyle,
                      onClick: ui.event(['stop'], () => {}),
                    })}
                  >
                    {
                      <div data-s-9a544af7d="" className="select-header">
                        {
                          <div data-s-9a544af7d="" className="select-search">
                            {
                              <Icon
                                {...ui.props({
                                  'data-s-9a544af7d': '',
                                  name: 'search',
                                  size: 'sm',
                                  className: 'components-common-proxy-selector__icon',
                                })}
                              />
                            }
                            {
                              <LiquidInput
                                {...ui.dom(
                                  {
                                    'data-s-9a544af7d': '',
                                    ref: ctx.attach('searchInputRef', searchInputRef),
                                    type: 'text',
                                    placeholder: $.t('admin.proxies.searchProxies'),
                                    className: 'select-search-input',
                                    onClick: ui.event(['stop'], () => {}),
                                  },
                                  ui.control(
                                    'input',
                                    'text',
                                    $.searchQuery,
                                    ($next: any) => {
                                      $.searchQuery = $next
                                    },
                                    [],
                                    undefined,
                                  ),
                                )}
                              />
                            }
                          </div>
                        }
                        {ctx.props.proxies.length > 0 ? (
                          <LiquidButton variant="ghost"
                            {...ui.dom({
                              'data-s-9a544af7d': '',
                              'aria-busy': $.batchTesting,
                              type: 'button',
                              onClick: ui.event(['stop'], $.handleBatchTest),
                              disabled: $.batchTesting,
                              className: 'batch-test-btn',
                              title: $.t('admin.proxies.batchTest'),
                            })}
                          >
                            {$.batchTesting ? (
                              <LoadingSpinner
                                {...ui.props({
                                  'data-s-9a544af7d': '',
                                  size: 'sm',
                                  color: 'inherit',
                                  decorative: true,
                                })}
                              />
                            ) : (
                              <Icon {...ui.props({ 'data-s-9a544af7d': '', name: 'play', size: 'sm' })} />
                            )}
                          </LiquidButton>
                        ) : null}
                      </div>
                    }
                    {
                      <div data-s-9a544af7d="" className="select-options">
                        {
                          <div
                            {...ui.dom({
                              'data-s-9a544af7d': '',
                              onClick: () => {
                                $.selectOption(null)
                              },
                              className: ['select-option', $.isNoProxySelected && 'select-option-selected'],
                            })}
                          >
                            {
                              <span data-s-9a544af7d="" className="select-option-label">
                                {ui.text($.t('admin.accounts.noProxy'))}
                              </span>
                            }
                            {$.isNoProxySelected ? (
                              <Icon
                                {...ui.props({
                                  'data-s-9a544af7d': '',
                                  name: 'check',
                                  size: 'sm',
                                  className: 'components-common-proxy-selector__icon-3',
                                })}
                              />
                            ) : null}
                          </div>
                        }
                        {ui.list($.filteredProxies, (proxy) => (
                          <div
                            key={proxy.id}
                            {...ui.dom({
                              'data-s-9a544af7d': '',
                              onClick: () => {
                                $.selectOption(proxy.id)
                              },
                              className: [
                                'select-option',
                                ctx.props.modelValue === proxy.id && 'select-option-selected',
                              ],
                            })}
                          >
                            {
                              <div data-s-9a544af7d="" className="components-common-proxy-selector__panel-2">
                                {
                                  <div
                                    data-s-9a544af7d=""
                                    className="components-common-proxy-selector__panel-3"
                                  >
                                    {
                                      <span
                                        data-s-9a544af7d=""
                                        className="components-common-proxy-selector__text"
                                      >
                                        {ui.text(proxy.name)}
                                      </span>
                                    }
                                    {proxy.account_count !== undefined ? (
                                      <span
                                        data-s-9a544af7d=""
                                        className="components-common-proxy-selector__text-2"
                                      >
                                        {ui.text(proxy.account_count)}
                                      </span>
                                    ) : null}
                                    {$.testResults[proxy.id] ? (
                                      $.testResults[proxy.id].success ? (
                                        <span
                                          data-s-9a544af7d=""
                                          className="components-common-proxy-selector__text-3"
                                        >
                                          {$.testResults[proxy.id].country ? (
                                            <span data-s-9a544af7d="">
                                              {ui.text($.testResults[proxy.id].country)}
                                            </span>
                                          ) : null}
                                          {$.testResults[proxy.id].latency_ms ? (
                                            <span data-s-9a544af7d="">
                                              {ui.text($.testResults[proxy.id].latency_ms)}
                                              {'ms'}
                                            </span>
                                          ) : null}
                                        </span>
                                      ) : (
                                        <span
                                          data-s-9a544af7d=""
                                          className="components-common-proxy-selector__text-4"
                                        >
                                          {ui.text($.t('admin.proxies.testFailed'))}
                                        </span>
                                      )
                                    ) : null}
                                  </div>
                                }
                                {
                                  <div
                                    data-s-9a544af7d=""
                                    className="components-common-proxy-selector__panel-4"
                                  >
                                    {ui.text(proxy.protocol)}
                                    {'://'}
                                    {ui.text(proxy.host)}
                                    {':'}
                                    {ui.text(proxy.port)}
                                  </div>
                                }
                              </div>
                            }
                            {
                              <LiquidButton variant="ghost"
                                {...ui.dom({
                                  'data-s-9a544af7d': '',
                                  'aria-busy': $.testingProxyIds.has(proxy.id),
                                  type: 'button',
                                  onClick: ui.event(['stop'], () => {
                                    $.handleTestProxy(proxy)
                                  }),
                                  disabled: $.testingProxyIds.has(proxy.id),
                                  className: 'test-btn',
                                  title: $.t('admin.proxies.testConnection'),
                                })}
                              >
                                {$.testingProxyIds.has(proxy.id) ? (
                                  <LoadingSpinner
                                    {...ui.props({
                                      'data-s-9a544af7d': '',
                                      size: 'sm',
                                      color: 'inherit',
                                      decorative: true,
                                    })}
                                  />
                                ) : (
                                  <Icon {...ui.props({ 'data-s-9a544af7d': '', name: 'play', size: 'xs' })} />
                                )}
                              </LiquidButton>
                            }
                            {ctx.props.modelValue === proxy.id ? (
                              <Icon
                                {...ui.props({
                                  'data-s-9a544af7d': '',
                                  name: 'check',
                                  size: 'sm',
                                  className: 'components-common-proxy-selector__icon-5',
                                })}
                              />
                            ) : null}
                          </div>
                        ))}
                        {$.filteredProxies.length === 0 && $.searchQuery ? (
                          <div data-s-9a544af7d="" className="select-empty">
                            {ui.text($.t('common.noOptionsFound'))}
                          </div>
                        ) : null}
                      </div>
                    }
                  </div>
                ) : null}
              </ui.Transition>
            }
          </ui.Portal>
        }
      </div>
    )
  },
)

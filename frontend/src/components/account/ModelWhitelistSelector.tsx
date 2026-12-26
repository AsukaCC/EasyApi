import { LiquidButton, LiquidInput } from '@/components/liquid'
import { ref, computed, onMounted, onBeforeUnmount, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { accountsAPI } from '@/api/admin/accounts'
import type { SyncUpstreamPreviewParams } from '@/api/admin/accounts'
import { useClipboard } from '@/composables/useClipboard'
import ModelIcon from '@/components/common/ModelIcon'
import Icon from '@/components/icons/Icon'
import { allModels, getModelsByPlatform } from '@/composables/useModelWhitelist'
import { useFloatingPanel } from '@/composables/useFloatingPanel'
import { extractApiErrorMessage } from '@/utils/apiError'
import './ModelWhitelistSelector.css'

import * as ui from '@/ui/view'

export default ui.view(
  'ModelWhitelistSelector',
  [
    'showSyncButton',
    'modelValue',
    'platform',
    'platforms',
    'accountId',
    'accountType',
    'syncPlatform',
    'syncCredentials',
  ],
  ['onUpdateModelValue', 'onUpstreamSynced', 'onUpstreamSyncFinished'],
  [],
  (ctx) => {
    const { t } = useI18n()

    const props = ctx.defaults<{
      showSyncButton?: boolean
      modelValue: string[]
      platform?: string
      platforms?: string[]
      accountId?: string
      accountType?: string
      syncPlatform?: string
      syncCredentials?: {
        platform: string
        type: string
        base_url?: string
        api_key: string
        model_mapping?: Record<string, string>
      }
    }>({ showSyncButton: true })

    const emit = ctx.events<{
      'update:modelValue': [value: string[]]
      'upstream-synced': []
      'upstream-sync-finished': []
    }>()

    const appStore = useAppStore()
    const { copyToClipboard } = useClipboard()

    const showDropdown = ref(false)
    const containerRef = ref<HTMLElement | null>(null)
    const triggerRef = ref<HTMLElement | null>(null)
    const { panelRef, style: panelStyle } = useFloatingPanel(triggerRef, showDropdown, {
      maxWidth: 480,
      align: 'start',
      minComfortableHeight: 220,
      zIndex: 100000020,
    })
    const searchQuery = ref('')
    const customModel = ref('')
    const isComposing = ref(false)
    const isSyncingUpstream = ref(false)
    let upstreamSyncVersion = 0
    const syncedModels = ref<string[]>([])
    const normalizedPlatforms = computed(() => {
      const rawPlatforms =
        props.platforms && props.platforms.length > 0
          ? props.platforms
          : props.platform
            ? [props.platform]
            : []

      return Array.from(
        new Set(
          rawPlatforms
            .map((platform) => platform?.trim())
            .filter((platform): platform is string => Boolean(platform)),
        ),
      )
    })

    const canSyncPlatformAccountType = (platform?: string, accountType?: string) =>
      platform === 'openai' && (accountType === 'apikey' || accountType === 'oauth')

    const canSyncUpstream = computed(() => {
      if (props.accountId) {
        const syncPlatform = props.syncPlatform?.trim() || normalizedPlatforms.value[0]
        return canSyncPlatformAccountType(syncPlatform, props.accountType)
      }
      if (props.syncCredentials) {
        return canSyncPlatformAccountType(props.syncCredentials.platform, props.syncCredentials.type)
      }
      return false
    })

    const availableOptions = computed(() => {
      const allowedModels = new Set<string>()
      if (normalizedPlatforms.value.length === 0) {
        for (const model of allModels) allowedModels.add(model.value)
      } else {
        for (const platform of normalizedPlatforms.value) {
          for (const model of getModelsByPlatform(platform)) {
            allowedModels.add(model)
          }
        }
      }

      // Upstream model IDs and existing custom entries are valid whitelist values
      // even when they are not part of the static local catalog.
      for (const model of syncedModels.value) allowedModels.add(model)
      for (const model of props.modelValue) allowedModels.add(model)

      return Array.from(allowedModels, (value) => ({ value, label: value }))
    })

    const filteredModels = computed(() => {
      const query = searchQuery.value.toLowerCase().trim()
      if (!query) return availableOptions.value
      return availableOptions.value.filter(
        (m) => m.value.toLowerCase().includes(query) || m.label.toLowerCase().includes(query),
      )
    })

    const toggleDropdown = () => {
      showDropdown.value = !showDropdown.value
      if (!showDropdown.value) searchQuery.value = ''
    }

    const closeDropdown = () => {
      showDropdown.value = false
      searchQuery.value = ''
    }

    const handleClickOutside = (event: MouseEvent) => {
      const target = event.target as Node
      if (containerRef.value?.contains(target) || panelRef.value?.contains(target)) return
      closeDropdown()
    }

    const handleEscape = (event: KeyboardEvent) => {
      if (event.key === 'Escape' && showDropdown.value) closeDropdown()
    }

    const removeModel = (model: string) => {
      emit(
        'update:modelValue',
        props.modelValue.filter((m) => m !== model),
      )
    }

    const toggleModel = (model: string) => {
      if (props.modelValue.includes(model)) {
        removeModel(model)
      } else {
        emit('update:modelValue', [...props.modelValue, model])
      }
    }

    const copyModelId = async (model: string) => {
      await copyToClipboard(model)
    }

    const addCustom = () => {
      if (props.accountType === 'apikey') return
      const model = customModel.value.trim()
      if (!model) return
      if (props.modelValue.includes(model)) {
        appStore.showInfo(t('admin.accounts.modelExists'))
        return
      }
      emit('update:modelValue', [...props.modelValue, model])
      customModel.value = ''
    }

    const handleEnter = () => {
      if (!isComposing.value) addCustom()
    }

    const syncUpstreamModels = async () => {
      if (!canSyncUpstream.value || isSyncingUpstream.value) return
      if (!props.accountId && !props.syncCredentials) return

      const syncVersion = upstreamSyncVersion
      const accountId = props.accountId
      const isCurrentSync = () => syncVersion === upstreamSyncVersion
      isSyncingUpstream.value = true
      try {
        let result
        if (props.accountId) {
          result = await accountsAPI.syncUpstreamModels(props.accountId)
        } else if (props.syncCredentials) {
          result = await accountsAPI.syncUpstreamModelsPreview(
            props.syncCredentials as SyncUpstreamPreviewParams,
          )
        } else {
          return
        }

        if (!isCurrentSync()) return
        if (result.discovery_source === 'configured_fallback') {
          appStore.showWarning(t('admin.accounts.grokModelDiagnostics.configuredFallback'))
          return
        }
        const upstreamModels = result.models.map((model) => model.trim()).filter(Boolean)
        if (upstreamModels.length === 0) {
          appStore.showInfo(t('admin.accounts.syncUpstreamModelsEmpty'))
          return
        }

        syncedModels.value = Array.from(new Set([...syncedModels.value, ...upstreamModels]))
        const newModels = [...props.modelValue]
        let addedCount = 0
        for (const model of upstreamModels) {
          if (!newModels.includes(model)) {
            newModels.push(model)
            addedCount += 1
          }
        }

        emit('update:modelValue', newModels)
        emit('upstream-synced')
        if (result.warnings?.some((warning) => warning.code === 'upstream_model_metadata_incomplete')) {
          appStore.showWarning(t('admin.accounts.syncUpstreamModelsMetadataIncomplete'))
          return
        }
        if (addedCount > 0) {
          appStore.showSuccess(
            t('admin.accounts.syncUpstreamModelsSuccess', {
              count: addedCount,
              total: upstreamModels.length,
            }),
          )
        } else {
          appStore.showInfo(t('admin.accounts.syncUpstreamModelsNoChanges', { count: upstreamModels.length }))
        }
      } catch (error) {
        if (!isCurrentSync()) return
        const message = extractApiErrorMessage(error, t('admin.accounts.syncUpstreamModelsFailed'))
        appStore.showError(t('admin.accounts.syncUpstreamModelsError', { message }))
      } finally {
        if (isCurrentSync()) {
          isSyncingUpstream.value = false
          if (accountId) emit('upstream-sync-finished')
        }
      }
    }

    const exposedHandle = ctx.expose({ syncUpstreamModels, isSyncingUpstream })

    watch(
      () => props.accountId,
      () => {
        upstreamSyncVersion += 1
        isSyncingUpstream.value = false
        syncedModels.value = []
      },
    )

    const clearAll = () => {
      emit('update:modelValue', [])
    }

    onMounted(() => {
      document.addEventListener('click', handleClickOutside)
      document.addEventListener('keydown', handleEscape)
    })

    onBeforeUnmount(() => {
      upstreamSyncVersion += 1
      document.removeEventListener('click', handleClickOutside)
      document.removeEventListener('keydown', handleEscape)
    })

    const showAllTags = ref(false)
    const $ = ui.bindings({
      showAllTags,
      closeDropdown,
      toggleDropdown,
      showDropdown,
      t,
      removeModel,
      panelStyle,
      searchQuery,
      filteredModels,
      toggleModel,
      copyModelId,
      syncUpstreamModels,
      isSyncingUpstream,
      canSyncUpstream,
      clearAll,
      handleEnter,
      isComposing,
      customModel,
      addCustom,
    })
    return Object.assign(
      () => (
        <div data-s-822d981e6="">
          {
            <div
              {...ui.dom({
                'data-s-822d981e6': '',
                ref: ctx.attach('containerRef', containerRef),
                className: 'model-whitelist__root',
                onKeyDown: ui.event(['esc', 'prevent', 'stop'], $.closeDropdown),
              })}
            >
              {
                <div
                  {...ui.dom({
                    'data-s-822d981e6': '',
                    ref: ctx.attach('triggerRef', triggerRef),
                    onClick: $.toggleDropdown,
                    className: 'model-whitelist__trigger',
                    role: 'button',
                    tabIndex: '0',
                    'aria-expanded': $.showDropdown,
                    'aria-haspopup': 'listbox',
                    'aria-label': $.t('admin.accounts.selectAllowedModels'),
                    onKeyDown: ui.chain(
                      ui.event(['enter', 'self', 'prevent'], $.toggleDropdown),
                      ui.event(['space', 'self', 'prevent'], $.toggleDropdown),
                    ),
                  })}
                >
                  {
                    <div data-s-822d981e6="" className="model-whitelist__tags">
                      {ctx.props.modelValue.length === 0 ? (
                        <span data-s-822d981e6="" className="model-whitelist__placeholder">
                          {ui.text($.t('common.selectOption'))}
                        </span>
                      ) : null}
                      {ui.list($.showAllTags ? ctx.props.modelValue : ctx.props.modelValue.slice(0, 3), (model) => (
                        <span key={model} data-s-822d981e6="" className="model-whitelist__tag">
                          {
                            <span data-s-822d981e6="" className="model-whitelist__tag-content">
                              {
                                <ModelIcon
                                  {...ui.props({ 'data-s-822d981e6': '', model: model, size: '14px' })}
                                />
                              }
                              {
                                <span data-s-822d981e6="" className="model-whitelist__tag-label">
                                  {ui.text(model)}
                                </span>
                              }
                            </span>
                          }
                          {
                            <button
                              {...ui.dom({
                                'data-s-822d981e6': '',
                                type: 'button',
                                onClick: ui.event(['stop'], () => {
                                  $.removeModel(model)
                                }),
                                'aria-label': `${$.t('common.delete')} ${model}`,
                                className: 'model-whitelist__remove',
                              })}
                            >
                              {
                                <Icon
                                  {...ui.props({
                                    'data-s-822d981e6': '',
                                    name: 'x',
                                    size: 'xs',
                                    className: 'model-whitelist__remove-icon',
                                    strokeWidth: 2,
                                  })}
                                />
                              }
                            </button>
                          }
                        </span>
                      ))}
                    </div>
                  }
                  {
                    <div data-s-822d981e6="" className="model-whitelist__summary">
                      {
                        <span data-s-822d981e6="" className="model-whitelist__count">
                          {ui.text(
                            $.t('admin.accounts.modelCount', {
                              count: ctx.props.modelValue.length,
                            }),
                          )}
                        </span>
                      }
                      {
                        <svg
                          data-s-822d981e6=""
                          className="model-whitelist__chevron"
                          fill="none"
                          viewBox="0 0 24 24"
                          stroke="currentColor"
                        >
                          {
                            <path
                              {...ui.dom({
                                'data-s-822d981e6': '',
                                strokeLinecap: 'round',
                                strokeLinejoin: 'round',
                                strokeWidth: '2',
                                d: 'M19 9l-7 7-7-7',
                              })}
                            />
                          }
                        </svg>
                      }
                    </div>
                  }
                </div>
              }
              {
                <ui.Portal {...ui.props({ 'data-s-822d981e6': '', to: 'body' })}>
                  {$.showDropdown ? (
                    <div
                      {...ui.dom({
                        'data-s-822d981e6': '',
                        ref: ctx.attach('panelRef', panelRef),
                        style: $.panelStyle,
                        className: 'model-whitelist__dropdown dropdown dropdown--portal',
                        role: 'listbox',
                        'aria-multiselectable': 'true',
                        'aria-label': $.t('admin.accounts.selectAllowedModels'),
                        onClick: ui.event(['stop'], () => {}),
                      })}
                    >
                      {
                        <div data-s-822d981e6="" className="model-whitelist__search">
                          {
                            <LiquidInput
                              {...ui.dom(
                                {
                                  'data-s-822d981e6': '',
                                  type: 'text',
                                  className: 'model-whitelist__search-input input',
                                  placeholder: $.t('admin.accounts.searchModels'),
                                  'aria-label': $.t('admin.accounts.searchModels'),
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
                      {
                        <div data-s-822d981e6="" className="model-whitelist__options">
                          {ui.list($.filteredModels, (model) => (
                            <div
                              key={model.value}
                              data-s-822d981e6=""
                              data-testid="model-option"
                              className="model-whitelist__option"
                            >
                              {
                                <button
                                  {...ui.dom({
                                    'data-s-822d981e6': '',
                                    type: 'button',
                                    'data-testid': 'select-model',
                                    className: 'model-whitelist__select',
                                    role: 'option',
                                    'aria-selected': ctx.props.modelValue.includes(model.value),
                                    onClick: () => {
                                      $.toggleModel(model.value)
                                    },
                                  })}
                                >
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-822d981e6': '',
                                        className: [
                                          'model-whitelist__checkbox',
                                          ctx.props.modelValue.includes(model.value)
                                            ? 'model-whitelist__checked'
                                            : 'model-whitelist__unchecked',
                                        ],
                                      })}
                                    >
                                      {ctx.props.modelValue.includes(model.value) ? (
                                        <svg
                                          data-s-822d981e6=""
                                          className="model-whitelist__check-icon"
                                          fill="none"
                                          viewBox="0 0 24 24"
                                          stroke="currentColor"
                                        >
                                          {
                                            <path
                                              {...ui.dom({
                                                'data-s-822d981e6': '',
                                                strokeLinecap: 'round',
                                                strokeLinejoin: 'round',
                                                strokeWidth: '3',
                                                d: 'M5 13l4 4L19 7',
                                              })}
                                            />
                                          }
                                        </svg>
                                      ) : null}
                                    </span>
                                  }
                                  {
                                    <ModelIcon
                                      {...ui.props({
                                        'data-s-822d981e6': '',
                                        model: model.value,
                                        size: '18px',
                                      })}
                                    />
                                  }
                                  {
                                    <span data-s-822d981e6="" className="model-whitelist__model-name">
                                      {ui.text(model.value)}
                                    </span>
                                  }
                                </button>
                              }
                              {
                                <LiquidButton
                                  {...ui.props({
                                    'data-s-822d981e6': '',
                                    variant: 'ghost',
                                    type: 'button',
                                    'data-testid': 'copy-model-id',
                                    className: 'model-whitelist__copy',
                                    title: `${$.t('common.copy')} ${model.value}`,
                                    'aria-label': `${$.t('common.copy')} ${model.value}`,
                                    onClick: () => {
                                      $.copyModelId(model.value)
                                    },
                                  })}
                                >
                                  {
                                    <Icon
                                      {...ui.props({ 'data-s-822d981e6': '', name: 'copy', size: 'sm' })}
                                    />
                                  }
                                </LiquidButton>
                              }
                            </div>
                          ))}
                          {$.filteredModels.length === 0 ? (
                            <div data-s-822d981e6="" className="model-whitelist__empty">
                              {ui.text($.t('admin.accounts.noMatchingModels'))}
                            </div>
                          ) : null}
                        </div>
                      }
                    </div>
                  ) : null}
                </ui.Portal>
              }
            </div>
          }
          {
            <div data-s-822d981e6="" className="model-whitelist__actions">
              {ctx.props.modelValue.length > 3 && (
                <LiquidButton type="button" variant="ghost" size="sm" aria-expanded={$.showAllTags}
                  onClick={() => { $.showAllTags = !$.showAllTags }}>
                  {$.t($.showAllTags ? 'common.collapse' : 'common.expand')} ({ctx.props.modelValue.length})
                </LiquidButton>
              )}
              {$.canSyncUpstream && ctx.props.showSyncButton ? (
                <LiquidButton
                  {...ui.props({
                    'data-s-822d981e6': '',
                    variant: 'ghost',
                    type: 'button',
                    'data-testid': 'sync-upstream-models',
                    onClick: $.syncUpstreamModels,
                    disabled: $.isSyncingUpstream,
                    className: 'model-whitelist__sync',
                  })}
                >
                  {ui.text(
                    $.isSyncingUpstream
                      ? $.t('admin.accounts.syncUpstreamModelsLoading')
                      : $.t('admin.accounts.syncUpstreamModels'),
                  )}
                </LiquidButton>
              ) : null}
              {
                <LiquidButton
                  {...ui.props({
                    'data-s-822d981e6': '',
                    variant: 'ghost',
                    type: 'button',
                    onClick: $.clearAll,
                    className: 'model-whitelist__clear',
                  })}
                >
                  {ui.text($.t('admin.accounts.clearAllModels'))}
                </LiquidButton>
              }
            </div>
          }
          {ctx.props.accountType !== 'apikey' && (
            <div data-s-822d981e6="" className="model-whitelist__custom">
              {
                <label data-s-822d981e6="" className="model-whitelist__label">
                  {ui.text($.t('admin.accounts.customModelName'))}
                </label>
              }
              {
                <div data-s-822d981e6="" className="model-whitelist__custom-row">
                  {
                    <LiquidInput
                      {...ui.dom(
                        {
                          'data-s-822d981e6': '',
                          type: 'text',
                          className: 'model-whitelist__custom-input input',
                          placeholder: $.t('admin.accounts.enterCustomModelName'),
                          onKeyDown: ui.event(['enter', 'prevent'], $.handleEnter),
                          onCompositionStart: () => {
                            $.isComposing = true
                          },
                          onCompositionEnd: () => {
                            $.isComposing = false
                          },
                        },
                        ui.control(
                          'input',
                          'text',
                          $.customModel,
                          ($next: any) => {
                            $.customModel = $next
                          },
                          [],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-822d981e6': '',
                        variant: 'ghost',
                        type: 'button',
                        onClick: $.addCustom,
                        className: 'model-whitelist__add',
                      })}
                    >
                      {ui.text($.t('admin.accounts.addModel'))}
                    </LiquidButton>
                  }
                </div>
              }
            </div>
          )}
        </div>
      ),
      { handle: exposedHandle },
    )
  },
)

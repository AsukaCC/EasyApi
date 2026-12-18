import { ref, computed, watch, onMounted, onUnmounted, nextTick } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
export interface SelectOption {
  value: string | number | boolean | null
  label: string
  disabled?: boolean
  [key: string]: unknown
}
import './Select.css'
import './Select1.css'

import * as ui from '@/ui/view'

export default ui.view(
  'Select',
  [
    'modelValue',
    'options',
    'placeholder',
    'disabled',
    'error',
    'searchable',
    'searchPlaceholder',
    'emptyText',
    'valueKey',
    'labelKey',
    'creatable',
    'creatablePrefix',
    'clearable',
    'id',
    'ariaLabel',
    'ariaDescribedby',
    'remote',
    'loading',
  ],
  ['onUpdateModelValue', 'onChange', 'onSearch'],
  [],
  (ctx) => {
    const { t } = useI18n()

    // Instance ID for unique click-outside detection
    const instanceId = `select-${Math.random().toString(36).substring(2, 9)}`

    interface Props {
      modelValue: string | number | boolean | null | undefined
      options: SelectOption[] | Array<Record<string, unknown>>
      placeholder?: string
      disabled?: boolean
      error?: boolean
      searchable?: boolean | 'auto'
      searchPlaceholder?: string
      emptyText?: string
      valueKey?: string
      labelKey?: string
      creatable?: boolean
      creatablePrefix?: string
      clearable?: boolean
      id?: string
      ariaLabel?: string
      ariaDescribedby?: string
      /** 远程搜索模式：输入不在本地过滤 options，而是防抖后 emit('search', query)，由父组件请求数据更新 options */
      remote?: boolean
      /** 远程搜索模式下的加载态：options 为空时下拉显示 loading 文案 */
      loading?: boolean
    }

    interface Emits {
      (e: 'update:modelValue', value: string | number | boolean | null): void
      (e: 'change', value: string | number | boolean | null, option: SelectOption | null): void
      (e: 'search', query: string): void
    }

    const props = ctx.defaults<Props>({
      disabled: false,
      error: false,
      searchable: 'auto',
      creatable: false,
      creatablePrefix: '',
      clearable: false,
      valueKey: 'value',
      labelKey: 'label',
      remote: false,
      loading: false,
    })

    const emit = ctx.events<Emits>()

    const isOpen = ref(false)
    const searchQuery = ref('')
    const focusedIndex = ref(-1)
    const containerRef = ref<HTMLElement | null>(null)
    const triggerRef = ref<HTMLButtonElement | null>(null)
    const searchInputRef = ref<HTMLInputElement | null>(null)
    const dropdownRef = ref<HTMLElement | null>(null)
    const optionsListRef = ref<HTMLElement | null>(null)
    const dropdownPosition = ref<'bottom' | 'top'>('bottom')
    const triggerRect = ref<DOMRect | null>(null)
    const dropdownViewportPadding = 8
    const dropdownMinimumWidth = 200

    // i18n placeholders
    const placeholderText = computed(() => props.placeholder ?? t('common.selectOption'))
    const searchPlaceholderText = computed(() => props.searchPlaceholder ?? t('common.searchPlaceholder'))
    const emptyTextDisplay = computed(() => props.emptyText ?? t('common.noOptionsFound'))

    // 远程搜索的防抖间隔（对齐 OpenAIFastPolicyUserSelector 的 300ms 惯例）。
    const REMOTE_SEARCH_DEBOUNCE_MS = 300
    let remoteSearchTimer: ReturnType<typeof setTimeout> | null = null

    const isSearchable = computed(() => {
      // 远程搜索模式始终显示搜索框（选项只是服务端结果的一页）。
      if (props.remote) return true
      if (props.searchable === 'auto') return props.options.length > 5
      return props.searchable
    })

    // Computed style for teleported dropdown
    const dropdownStyle = computed(() => {
      if (!triggerRect.value) return {}

      const rect = triggerRect.value
      const viewportRight = Math.max(dropdownViewportPadding, window.innerWidth - dropdownViewportPadding)
      const left = Math.min(Math.max(dropdownViewportPadding, rect.left), viewportRight)
      const availableWidth = Math.max(0, viewportRight - left)
      const preferredMinWidth = Math.max(dropdownMinimumWidth, rect.width)
      const minWidth = Math.min(preferredMinWidth, availableWidth)
      const style: Record<string, string> = {
        position: 'fixed',
        left: `${left}px`,
        minWidth: `${minWidth}px`,
        maxWidth: `${availableWidth}px`,
        zIndex: '100000020',
      }

      if (dropdownPosition.value === 'top') {
        style.bottom = `${window.innerHeight - rect.top + 4}px`
      } else {
        style.top = `${rect.bottom + 4}px`
      }

      return style
    })

    const getOptionValue = (option: any): any => {
      if (typeof option === 'object' && option !== null) {
        return option[props.valueKey]
      }
      return option
    }

    const getOptionLabel = (option: any): string => {
      if (typeof option === 'object' && option !== null) {
        return String(option[props.labelKey] ?? '')
      }
      return String(option ?? '')
    }

    const isOptionDisabled = (option: any): boolean => {
      if (typeof option === 'object' && option !== null) {
        return !!option.disabled
      }
      return false
    }

    const isGroupHeaderOption = (option: any): boolean => {
      if (typeof option === 'object' && option !== null) {
        return option.kind === 'group'
      }
      return false
    }

    const selectedOption = computed(() => {
      return (
        props.options.find((opt) => {
          const optionValue = getOptionValue(opt)
          return optionValue === props.modelValue || (optionValue == null && props.modelValue == null)
        }) || null
      )
    })

    const selectedLabel = computed(() => {
      if (selectedOption.value) {
        return getOptionLabel(selectedOption.value)
      }
      // In creatable mode, show the raw value if no matching option
      if (props.creatable && props.modelValue) {
        return String(props.modelValue)
      }
      return placeholderText.value
    })

    const hasValue = computed(
      () => props.modelValue !== null && props.modelValue !== undefined && props.modelValue !== '',
    )

    const filteredOptions = computed(() => {
      let opts = props.options as any[]
      // 远程搜索模式不在本地过滤（选项即服务端搜索结果的一页）。
      if (isSearchable.value && searchQuery.value && !props.remote) {
        const query = searchQuery.value.toLowerCase()
        opts = opts.filter((opt) => {
          // Match label
          if (getOptionLabel(opt).toLowerCase().includes(query)) return true
          // Also match description if present
          if (opt.description && String(opt.description).toLowerCase().includes(query)) return true
          return false
        })
        // In creatable mode, always prepend a fuzzy search option
        if (props.creatable && searchQuery.value.trim()) {
          const trimmed = searchQuery.value.trim()
          const prefix = props.creatablePrefix || t('common.search')
          opts = [
            { [props.valueKey]: trimmed, [props.labelKey]: `${prefix} "${trimmed}"`, _creatable: true },
            ...opts,
          ]
        }
      }
      return opts
    })

    const isSelected = (option: any): boolean => {
      return getOptionValue(option) === props.modelValue
    }

    const findNextEnabledIndex = (startIndex: number): number => {
      const opts = filteredOptions.value
      if (opts.length === 0) return -1
      for (let offset = 0; offset < opts.length; offset++) {
        const idx = (startIndex + offset) % opts.length
        if (!isOptionDisabled(opts[idx])) return idx
      }
      return -1
    }

    const findPrevEnabledIndex = (startIndex: number): number => {
      const opts = filteredOptions.value
      if (opts.length === 0) return -1
      for (let offset = 0; offset < opts.length; offset++) {
        const idx = (startIndex - offset + opts.length) % opts.length
        if (!isOptionDisabled(opts[idx])) return idx
      }
      return -1
    }

    watch(filteredOptions, () => {
      if (!isOpen.value) return
      focusedIndex.value = findNextEnabledIndex(0)
      if (focusedIndex.value >= 0) scrollToFocused()
    })

    const handleOptionMouseEnter = (option: any, index: number) => {
      if (isOptionDisabled(option) || isGroupHeaderOption(option)) return
      focusedIndex.value = index
    }

    // Update trigger rect periodically while open to follow scroll/resize
    const updateTriggerRect = () => {
      if (containerRef.value) {
        triggerRect.value = containerRef.value.getBoundingClientRect()
      }
    }

    const calculateDropdownPosition = () => {
      if (!containerRef.value) return
      updateTriggerRect()

      nextTick(() => {
        if (!dropdownRef.value || !triggerRect.value) return
        const dropdownHeight = dropdownRef.value.offsetHeight || 240
        const spaceBelow = window.innerHeight - triggerRect.value.bottom
        const spaceAbove = triggerRect.value.top

        if (spaceBelow < dropdownHeight && spaceAbove > dropdownHeight) {
          dropdownPosition.value = 'top'
        } else {
          dropdownPosition.value = 'bottom'
        }
      })
    }

    const toggle = () => {
      if (props.disabled) return
      isOpen.value = !isOpen.value
    }

    watch(
      () => props.disabled,
      (disabled) => {
        if (disabled) isOpen.value = false
      },
    )

    watch(isOpen, (open) => {
      if (open) {
        calculateDropdownPosition()
        // Reset focused index to current selection or first item
        if (filteredOptions.value.length === 0) {
          focusedIndex.value = -1
        } else {
          const selectedIdx = filteredOptions.value.findIndex(isSelected)
          const initialIdx = selectedIdx >= 0 ? selectedIdx : 0
          focusedIndex.value = isOptionDisabled(filteredOptions.value[initialIdx])
            ? findNextEnabledIndex(initialIdx + 1)
            : initialIdx
        }

        if (isSearchable.value) {
          nextTick(() => searchInputRef.value?.focus())
        } else {
          nextTick(() => dropdownRef.value?.focus())
        }
        // Add scroll listener to update position
        window.addEventListener('scroll', updateTriggerRect, { capture: true, passive: true })
        window.addEventListener('resize', calculateDropdownPosition)
      } else {
        searchQuery.value = ''
        focusedIndex.value = -1
        // 关闭时取消仍在排队的远程搜索（避免关闭后尾随 emit 一次 search(''))。
        if (remoteSearchTimer) {
          clearTimeout(remoteSearchTimer)
          remoteSearchTimer = null
        }
        window.removeEventListener('scroll', updateTriggerRect, { capture: true })
        window.removeEventListener('resize', calculateDropdownPosition)
      }
    })

    // 远程搜索：输入防抖后交给父组件请求（!isOpen 抑制关闭重置 searchQuery 触发的空 query）。
    watch(searchQuery, (query) => {
      if (!props.remote || !isOpen.value) return
      if (remoteSearchTimer) clearTimeout(remoteSearchTimer)
      remoteSearchTimer = setTimeout(() => {
        remoteSearchTimer = null
        emit('search', query.trim())
      }, REMOTE_SEARCH_DEBOUNCE_MS)
    })

    const selectOption = (option: any) => {
      const value = getOptionValue(option) ?? null
      emit('update:modelValue', value)
      emit('change', value, option)
      isOpen.value = false
      triggerRef.value?.focus()
    }

    const clearSelection = () => {
      if (props.disabled) return
      emit('update:modelValue', null)
      emit('change', null, null)
    }

    // Keyboards
    const onTriggerKeyDown = () => {
      if (!isOpen.value) {
        isOpen.value = true
      }
    }

    const onDropdownKeyDown = (e: KeyboardEvent) => {
      if (e.isComposing) return
      switch (e.key) {
        case 'ArrowDown':
          e.preventDefault()
          focusedIndex.value = findNextEnabledIndex(focusedIndex.value + 1)
          if (focusedIndex.value >= 0) scrollToFocused()
          break
        case 'ArrowUp':
          e.preventDefault()
          focusedIndex.value = findPrevEnabledIndex(focusedIndex.value - 1)
          if (focusedIndex.value >= 0) scrollToFocused()
          break
        case 'Enter':
          e.preventDefault()
          if (focusedIndex.value >= 0 && focusedIndex.value < filteredOptions.value.length) {
            const opt = filteredOptions.value[focusedIndex.value]
            if (!isOptionDisabled(opt)) selectOption(opt)
          }
          break
        case 'Escape':
          e.preventDefault()
          isOpen.value = false
          triggerRef.value?.focus()
          break
        case 'Tab':
          isOpen.value = false
          break
      }
    }

    const scrollToFocused = () => {
      nextTick(() => {
        const list = optionsListRef.value
        if (!list) return
        const focusedEl = list.children[focusedIndex.value] as HTMLElement
        if (!focusedEl) return

        if (focusedEl.offsetTop < list.scrollTop) {
          list.scrollTop = focusedEl.offsetTop
        } else if (focusedEl.offsetTop + focusedEl.offsetHeight > list.scrollTop + list.offsetHeight) {
          list.scrollTop = focusedEl.offsetTop + focusedEl.offsetHeight - list.offsetHeight
        }
      })
    }

    const handleClickOutside = (event: MouseEvent) => {
      const target = event.target as HTMLElement
      // Check if click is inside THIS specific instance's dropdown or trigger
      const isInDropdown = !!target.closest(`.${instanceId}`)
      const isInTrigger = containerRef.value?.contains(target)

      if (!isInDropdown && !isInTrigger && isOpen.value) {
        isOpen.value = false
      }
    }

    onMounted(() => {
      document.addEventListener('click', handleClickOutside)
    })

    onUnmounted(() => {
      document.removeEventListener('click', handleClickOutside)
      window.removeEventListener('scroll', updateTriggerRect, { capture: true })
      window.removeEventListener('resize', calculateDropdownPosition)
      if (remoteSearchTimer) {
        clearTimeout(remoteSearchTimer)
        remoteSearchTimer = null
      }
    })

    const $ = ui.bindings({
      toggle,
      isOpen,
      t,
      onTriggerKeyDown,
      selectedOption,
      selectedLabel,
      clearSelection,
      hasValue,
      instanceId,
      dropdownStyle,
      onDropdownKeyDown,
      searchPlaceholderText,
      searchQuery,
      isSearchable,
      filteredOptions,
      getOptionValue,
      isSelected,
      isOptionDisabled,
      selectOption,
      handleOptionMouseEnter,
      isGroupHeaderOption,
      focusedIndex,
      getOptionLabel,
      props,
      emptyTextDisplay,
    })
    return () => (
      <div
        {...ui.dom({
          'data-s-5b45ba745': '',
          className: 'app-select',
          ref: ctx.attach('containerRef', containerRef),
        })}
      >
        {
          <button
            {...ui.dom({
              'data-s-5b45ba745': '',
              ref: ctx.attach('triggerRef', triggerRef),
              type: 'button',
              onClick: $.toggle,
              disabled: ctx.props.disabled,
              'aria-expanded': $.isOpen,
              'aria-haspopup': true,
              id: ctx.props.id,
              'aria-label': ctx.props.ariaLabel ?? $.t('common.selectOption'),
              'aria-describedby': ctx.props.ariaDescribedby,
              className: [
                'select-trigger',
                $.isOpen && 'select-trigger-open',
                ctx.props.error && 'select-trigger-error',
                ctx.props.disabled && 'select-trigger-disabled',
              ],
              onKeyDown: ui.chain(
                ui.event(['down', 'prevent'], $.onTriggerKeyDown),
                ui.event(['up', 'prevent'], $.onTriggerKeyDown),
              ),
            })}
          >
            {
              <span data-s-5b45ba745="" className="select-value">
                {ctx.slot('selected', { 'data-s-5b45ba745': '', option: $.selectedOption }, () =>
                  ui.text($.selectedLabel),
                )}
              </span>
            }
            {ctx.props.clearable && $.hasValue && !ctx.props.disabled ? (
              <span
                {...ui.dom({
                  'data-s-5b45ba745': '',
                  className: 'select-clear',
                  role: 'button',
                  tabIndex: '-1',
                  'aria-label': $.t('common.clearSelection'),
                  onClick: ui.event(['stop'], $.clearSelection),
                  onMouseDown: ui.event(['stop'], () => {}),
                  onKeyDown: ui.event(['enter', 'stop', 'prevent'], $.clearSelection),
                })}
              >
                {<Icon {...ui.props({ 'data-s-5b45ba745': '', name: 'x', size: 'sm' })} />}
              </span>
            ) : null}
            {
              <span data-s-5b45ba745="" className="select-icon">
                {
                  <Icon
                    {...ui.props({
                      'data-s-5b45ba745': '',
                      name: 'chevronDown',
                      size: 'md',
                      className: ['app-select__chevron', $.isOpen && 'app-select__chevron--open'],
                    })}
                  />
                }
              </span>
            }
          </button>
        }
        {
          <ui.Portal {...ui.props({ 'data-s-5b45ba745': '', to: 'body' })}>
            {
              <ui.Transition {...ui.props({ 'data-s-5b45ba745': '', name: 'select-dropdown' })}>
                {$.isOpen ? (
                  <div
                    {...ui.dom({
                      'data-s-5b45ba745': '',
                      ref: ctx.attach('dropdownRef', dropdownRef),
                      className: ['select-dropdown-portal dropdown dropdown--portal', [$.instanceId]],
                      style: $.dropdownStyle,
                      role: 'listbox',
                      tabIndex: '-1',
                      onClick: ui.event(['stop'], () => {}),
                      onMouseDown: ui.event(['stop'], () => {}),
                      onKeyDown: $.onDropdownKeyDown,
                    })}
                  >
                    {$.isSearchable ? (
                      <div data-s-5b45ba745="" className="select-search">
                        {
                          <Icon
                            {...ui.props({
                              'data-s-5b45ba745': '',
                              name: 'search',
                              size: 'sm',
                              className: 'select-dropdown__search-icon',
                            })}
                          />
                        }
                        {
                          <input
                            {...ui.dom(
                              {
                                'data-s-5b45ba745': '',
                                ref: ctx.attach('searchInputRef', searchInputRef),
                                type: 'text',
                                placeholder: $.searchPlaceholderText,
                                'aria-label': $.searchPlaceholderText,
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
                    ) : null}
                    {
                      <div
                        {...ui.dom({
                          'data-s-5b45ba745': '',
                          className: 'select-options',
                          ref: ctx.attach('optionsListRef', optionsListRef),
                        })}
                      >
                        {ui.list($.filteredOptions, (option, index) => (
                          <div
                            key={`${typeof $.getOptionValue(option)}:${String($.getOptionValue(option) ?? '')}`}
                            {...ui.dom({
                              'data-s-5b45ba745': '',
                              role: 'option',
                              'aria-selected': $.isSelected(option),
                              'aria-disabled': $.isOptionDisabled(option),
                              onClick: ui.event(['stop'], () => {
                                !$.isOptionDisabled(option) && $.selectOption(option)
                              }),
                              onMouseEnter: () => {
                                $.handleOptionMouseEnter(option, index)
                              },
                              className: [
                                'select-option',
                                $.isGroupHeaderOption(option) && 'select-option-group',
                                $.isSelected(option) && 'select-option-selected',
                                $.isOptionDisabled(option) &&
                                  !$.isGroupHeaderOption(option) &&
                                  'select-option-disabled',
                                $.focusedIndex === index &&
                                  !$.isGroupHeaderOption(option) &&
                                  'select-option-focused',
                              ],
                            })}
                          >
                            {ctx.slot(
                              'option',
                              { 'data-s-5b45ba745': '', option: option, selected: $.isSelected(option) },
                              () => (
                                <>
                                  {option._creatable ? (
                                    <Icon
                                      {...ui.props({
                                        'data-s-5b45ba745': '',
                                        name: 'search',
                                        size: 'sm',
                                        className: 'select-dropdown__create-icon',
                                      })}
                                    />
                                  ) : null}
                                  {
                                    <span
                                      {...ui.dom({
                                        'data-s-5b45ba745': '',
                                        className: [
                                          'select-option-label',
                                          option._creatable && 'select-dropdown__create-label',
                                        ],
                                      })}
                                    >
                                      {ui.text($.getOptionLabel(option))}
                                    </span>
                                  }
                                  {$.isSelected(option) ? (
                                    <Icon
                                      {...ui.props({
                                        'data-s-5b45ba745': '',
                                        name: 'check',
                                        size: 'sm',
                                        className: 'select-dropdown__check',
                                        strokeWidth: 2,
                                      })}
                                    />
                                  ) : null}
                                </>
                              ),
                            )}
                          </div>
                        ))}
                        {$.filteredOptions.length === 0 ? (
                          <div data-s-5b45ba745="" className="select-empty">
                            {ui.text($.props.loading ? $.t('common.loading') : $.emptyTextDisplay)}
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

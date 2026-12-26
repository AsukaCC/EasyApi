import type { ComponentProps } from 'react'
import { useLoadingFeedback } from '@/composables/useLoadingFeedback'
import LoadingState from './LoadingState'
import {
  Select as LiquidSelect,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from '@asukacc/liquid-sc/select'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxGroup,
  ComboboxInput,
  ComboboxItem,
  ComboboxLabel,
  ComboboxList,
  ComboboxTrigger,
  ComboboxValue,
} from '@asukacc/liquid-sc/combobox'
import { LiquidButton } from '@/components/liquid'
import Icon from '@/components/icons/Icon'
import { useI18n } from '@/i18n'
import { onUnmounted, ref, watch } from '@/ui/state'
import * as ui from '@/ui/view'
import './Select.css'

function SearchInput({ loading, ...props }: ComponentProps<typeof ComboboxInput>) {
  const visible = useLoadingFeedback(Boolean(loading))
  return <ComboboxInput {...props} aria-busy={loading || undefined} loading={visible} />
}

export interface SelectOption {
  value: string | number | boolean | null
  label: string
  disabled?: boolean
  [key: string]: unknown
}

type Value = SelectOption['value']
type Option = Record<string, unknown> | Value

interface Props {
  modelValue: Value | undefined
  options: Option[]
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
  remote?: boolean
  loading?: boolean
}

interface Item {
  key: string
  option: Option
  value: Value
  label: string
  disabled: boolean
  hidden: boolean
  group: boolean
  description: string
}

export default ui.view(
  'Select',
  [
    'modelValue', 'options', 'placeholder', 'disabled', 'error', 'searchable', 'searchPlaceholder',
    'emptyText', 'valueKey', 'labelKey', 'creatable', 'creatablePrefix', 'clearable', 'id',
    'ariaLabel', 'ariaDescribedby', 'remote', 'loading', 'aria-label', 'aria-describedby', 'aria-labelledby',
  ],
  ['onUpdateModelValue', 'onChange', 'onSearch'],
  [],
  (ctx) => {
    const { t } = useI18n()
    const props = ctx.defaults<Props>({
      options: () => [],
      searchable: 'auto',
      valueKey: 'value',
      labelKey: 'label',
    })
    const emit = ctx.events<{
      (e: 'update:modelValue', value: Value): void
      (e: 'change', value: Value, option: Option): void
      (e: 'search', query: string): void
    }>()
    const open = ref(false)
    const query = ref('')
    let timer: ReturnType<typeof setTimeout> | undefined
    const cancelSearch = () => clearTimeout(timer)
    const setOpen = (next: boolean) => {
      open.value = next && !props.disabled
      if (!open.value) {
        cancelSearch()
        query.value = ''
      }
    }
    watch(() => props.disabled, disabled => {
      if (disabled) setOpen(false)
    }, { flush: 'sync' })
    onUnmounted(cancelSearch)

    const search = (text: string) => {
      query.value = text
      cancelSearch()
      if (!props.remote || !open.value) return
      timer = setTimeout(() => {
        if (props.remote && open.value && !props.disabled) emit('search', text.trim())
      }, 300)
    }

    // Base UI reserves null for no selection. Keep real null options and e.g. 1 / '1' distinct.
    const toItem = (option: Option): Item => {
      const record = typeof option === 'object' && option !== null ? option : null
      const value = (record ? record[props.valueKey] ?? null : option) as Value
      return {
        option,
        key: `${typeof value}:${value}`,
        value,
        label: String((record ? record[props.labelKey] : option) ?? ''),
        disabled: !!record?.disabled,
        hidden: !!record?.hidden,
        group: record?.kind === 'group',
        description: String(record?.description ?? ''),
      }
    }
    const commit = (item: Item | null) => {
      if (props.disabled || item?.disabled || item?.group || item?.hidden) return
      const value = item?.value ?? null
      emit('update:modelValue', value)
      emit('change', value, item?.option ?? null)
    }

    return () => {
      const searchable = props.remote || (props.searchable === 'auto' ? props.options.length > 5 : props.searchable)
      const items = props.options.map(toItem)
      const selected = items.find(item => !item.group && item.value === (props.modelValue ?? null))
      const hasValue = props.modelValue != null && props.modelValue !== ''
      const label = selected?.label ?? (props.creatable && hasValue
        ? String(props.modelValue)
        : props.placeholder ?? t('common.selectOption'))
      const selectedContent = ctx.slot('selected', { option: selected?.option ?? null }, () => label)
      const clearable = props.clearable && hasValue && !props.disabled
      const filter = searchable && !props.remote ? query.value.toLowerCase() : ''
      const groups: { header?: Item; items: Item[] }[] = [{ items: [] }]
      const trimmed = query.value.trim()
      if (filter && props.creatable && trimmed) {
        const create = toItem({
          [props.valueKey]: trimmed,
          [props.labelKey]: `${props.creatablePrefix || t('common.search')} "${trimmed}"`,
          _creatable: true,
        })
        groups[0].items.push({ ...create, key: `create:${trimmed}` })
      }
      for (const item of items) {
        if (item.hidden) continue
        if (item.group) {
          groups.push({ header: item, items: [] })
        } else if (!filter || item.label.toLowerCase().includes(filter) || item.description.toLowerCase().includes(filter)) {
          groups[groups.length - 1].items.push(item)
        }
      }
      const visible = groups.flatMap(group => group.items)
      const byKey = new Map(visible.map(item => [item.key, item]))
      const root = {
        disabled: props.disabled,
        open: open.value && !props.disabled,
        onOpenChange: setOpen,
        value: selected?.key ?? null,
        onValueChange: (key: string | null) => {
          const item = key === null ? undefined : byKey.get(key)
          if (item) commit(item)
        },
      }
      const trigger = {
        id: props.id,
        'aria-label': props.ariaLabel ?? ctx.props['aria-label'] ?? t('common.selectOption'),
        'aria-describedby': props.ariaDescribedby ?? ctx.props['aria-describedby'],
        'aria-labelledby': ctx.props['aria-labelledby'],
        'aria-invalid': props.error || undefined,
        'aria-busy': props.loading || undefined,
        className: 'select-trigger w-full min-w-0 justify-between',
      }
      const valueContent = <span className={clearable ? 'min-w-0 flex-1 truncate pe-6 text-start' : 'min-w-0 flex-1 truncate text-start'}>
        {props.loading && props.disabled && !selected ? <LoadingState variant="inline" /> : selectedContent}
      </span>
      const renderOption = (item: Item) => ctx.slot('option', {
        option: item.option,
        selected: selected?.key === item.key,
      }, () => <span className="truncate">{item.label}</span>)
      const Group = searchable ? ComboboxGroup : SelectGroup
      const Label = searchable ? ComboboxLabel : SelectLabel
      const options = groups.map(({ header, items }) => items.length > 0 && (
        <Group key={header?.key ?? 'ungrouped'}>
          {header && <Label>{renderOption(header)}</Label>}
          {items.map(item => searchable ? (
            <ComboboxItem key={item.key} value={item.key} disabled={item.disabled}>
              {renderOption(item)}
            </ComboboxItem>
          ) : (
            <SelectItem key={item.key} value={item.key} label={item.label} disabled={item.disabled}>
              {renderOption(item)}
            </SelectItem>
          ))}
        </Group>
      ))
      const empty = props.loading ? <LoadingState variant="inline" /> : props.emptyText ?? t('common.noOptionsFound')
      const searchPlaceholder = props.searchPlaceholder ?? t('common.searchPlaceholder')
      return (
        <div className="app-select relative min-w-0">
          {searchable ? (
            <Combobox<string>
              {...root}
              items={[...byKey.keys()]}
              itemToStringLabel={key => byKey.get(key)?.label ?? selected?.label ?? ''}
              filter={null}
              autoHighlight
              inputValue={query.value}
              onInputValueChange={(text, details) => {
                if (details.reason === 'input-change') search(text)
              }}
            >
              <ComboboxTrigger {...trigger} render={<LiquidButton variant="outline" type="button" />}>
                <ComboboxValue>{valueContent}</ComboboxValue>
              </ComboboxTrigger>
              <ComboboxContent className="min-w-52">
                <SearchInput
                  showTrigger={false}
                  loading={props.loading && visible.length > 0}
                  placeholder={searchPlaceholder}
                  aria-label={searchPlaceholder}
                  onKeyDownCapture={event => {
                    // Base UI otherwise commits the highlighted row or submits the enclosing form.
                    if (event.nativeEvent.isComposing) {
                      event.stopPropagation()
                    } else if (event.key === 'Enter' && !visible.length) {
                      event.preventDefault()
                      event.stopPropagation()
                    }
                  }}
                />
                <ComboboxEmpty>{empty}</ComboboxEmpty>
                <ComboboxList>{options}</ComboboxList>
              </ComboboxContent>
            </Combobox>
          ) : (
            <LiquidSelect<string> {...root} modal={false}>
              <SelectTrigger {...trigger}>
                <SelectValue className="min-w-0">{valueContent}</SelectValue>
              </SelectTrigger>
              <SelectContent align="start" alignItemWithTrigger={false} className="min-w-52">
                {visible.length ? options : <div role={props.loading ? undefined : 'status'} className="p-2 text-center text-sm text-muted-foreground">{empty}</div>}
              </SelectContent>
            </LiquidSelect>
          )}
          {clearable && (
            <LiquidButton
              type="button"
              variant="ghost"
              size="icon-xs"
              className="absolute end-7 top-1/2 -translate-y-1/2"
              aria-label={t('common.clearSelection')}
              onClick={event => {
                event.stopPropagation()
                commit(null)
              }}
            >
              <Icon name="x" size="sm" />
            </LiquidButton>
          )}
        </div>
      )
    }
  },
)

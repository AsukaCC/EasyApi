import { LiquidButton } from '@/components/liquid'
import { computed } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import Select from '@/components/common/Select'
import {
  defaultOpenCodeRules,
  openCodeBaseUrl,
  type OpenCodeSettings,
  type OpenCodeProtocol,
  type OpenCodeRule,
} from './openCodeCredentials'
import './OpenCodeAccountFields.css'

import * as ui from '@/ui/view'

export default ui.view(
  'OpenCodeAccountFields',
  ['modelValue', 'baseUrl'],
  ['onUpdateModelValue', 'onUpdateBaseUrl'],
  [],
  (ctx) => {
    const props = ctx.inputs<{ modelValue: OpenCodeSettings; baseUrl: string }>()
    const emit = ctx.events<{ 'update:modelValue': [OpenCodeSettings]; 'update:baseUrl': [string] }>()
    const { t } = useI18n()
    const modeOptions = [
      { value: 'zen', label: 'Zen' },
      { value: 'go', label: 'GO' },
    ]
    const protocolOptions = computed(() => [
      { value: 'adaptive', label: t('admin.accounts.opencode.adaptive') },
      { value: 'chat_completions', label: 'Chat Completions' },
      { value: 'responses', label: 'Responses' },
      { value: 'anthropic', label: 'Anthropic Messages' },
    ])
    const ruleProtocolOptions = [
      { value: 'chat_completions', label: 'Chat Completions' },
      { value: 'responses', label: 'Responses' },
      { value: 'anthropic', label: 'Anthropic Messages' },
    ]
    const rules = computed(
      () => props.modelValue.protocol_rules ?? defaultOpenCodeRules(props.modelValue.account_mode),
    )
    function changeMode(mode: string | number | boolean | null) {
      const next = mode === 'zen' ? 'zen' : 'go'
      if (!props.baseUrl || props.baseUrl === openCodeBaseUrl(props.modelValue.account_mode))
        emit('update:baseUrl', openCodeBaseUrl(next))
      emit('update:modelValue', { ...props.modelValue, account_mode: next })
    }
    function changeProtocol(protocol: string | number | boolean | null) {
      emit('update:modelValue', {
        ...props.modelValue,
        api_protocol: String(protocol ?? 'adaptive') as OpenCodeProtocol,
      })
    }
    function setRules(protocol_rules?: OpenCodeRule[]) {
      emit('update:modelValue', { ...props.modelValue, protocol_rules })
    }
    function resetRules() {
      setRules(undefined)
    }
    function addRule() {
      setRules([...rules.value, { pattern: '', protocol: 'chat_completions' }])
    }
    function removeRule(index: number) {
      setRules(rules.value.filter((_, i) => i !== index))
    }
    function updateRule(index: number, field: keyof OpenCodeRule, value: string) {
      setRules(rules.value.map((rule, i) => (i === index ? { ...rule, [field]: value } : { ...rule })))
    }

    const $ = ui.bindings({
      t,
      modeOptions,
      changeMode,
      protocolOptions,
      changeProtocol,
      resetRules,
      rules,
      updateRule,
      ruleProtocolOptions,
      removeRule,
      addRule,
    })
    return () => (
      <div data-s-c7cda4e12="" className="opencode-fields">
        {
          <label data-s-c7cda4e12="">
            {
              <span data-s-c7cda4e12="" className="input-label">
                {ui.text($.t('admin.accounts.opencode.mode'))}
              </span>
            }
            {
              <Select
                {...ui.props({
                  'data-s-c7cda4e12': '',
                  modelValue: ctx.props.modelValue.account_mode,
                  options: $.modeOptions,
                  searchable: false,
                  onUpdateModelValue: $.changeMode,
                })}
              />
            }
          </label>
        }
        {
          <label data-s-c7cda4e12="">
            {
              <span data-s-c7cda4e12="" className="input-label">
                {ui.text($.t('admin.accounts.opencode.protocol'))}
              </span>
            }
            {
              <Select
                {...ui.props({
                  'data-s-c7cda4e12': '',
                  modelValue: ctx.props.modelValue.api_protocol,
                  options: $.protocolOptions,
                  searchable: false,
                  onUpdateModelValue: $.changeProtocol,
                })}
              />
            }
          </label>
        }
        {ctx.props.modelValue.api_protocol === 'adaptive' ? (
          <div data-s-c7cda4e12="" className="opencode-rules">
            {
              <div data-s-c7cda4e12="" className="opencode-rule-heading">
                {
                  <span data-s-c7cda4e12="" className="input-label">
                    {ui.text($.t('admin.accounts.opencode.rules'))}
                  </span>
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-c7cda4e12': '',
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      onClick: $.resetRules,
                    })}
                  >
                    {ui.text($.t('admin.accounts.opencode.defaults'))}
                  </LiquidButton>
                }
              </div>
            }
            {ui.list($.rules, (rule, index) => (
              <div key={index} data-s-c7cda4e12="" className="opencode-rule">
                {
                  <input
                    {...ui.dom({
                      'data-s-c7cda4e12': '',
                      className: 'input',
                      value: rule.pattern,
                      'aria-label': $.t('admin.accounts.opencode.pattern'),
                      maxLength: '128',
                      onInput: ($event: any) => {
                        $.updateRule(index, 'pattern', ($event.target as HTMLInputElement).value)
                      },
                    })}
                  />
                }
                {
                  <Select
                    {...ui.props({
                      'data-s-c7cda4e12': '',
                      modelValue: rule.protocol,
                      options: $.ruleProtocolOptions,
                      searchable: false,
                      'aria-label': $.t('admin.accounts.opencode.protocol'),
                      onUpdateModelValue: (value: any) =>
                        $.updateRule(index, 'protocol', String(value ?? '')),
                    })}
                  />
                }
                {
                  <LiquidButton
                    {...ui.props({
                      'data-s-c7cda4e12': '',
                      variant: 'outline',
                      type: 'button',
                      className: 'btn btn-secondary',
                      title: $.t('common.delete'),
                      'aria-label': $.t('common.delete'),
                      onClick: () => {
                        $.removeRule(index)
                      },
                    })}
                  >
                    {<Icon {...ui.props({ 'data-s-c7cda4e12': '', name: 'trash', size: 'sm' })} />}
                  </LiquidButton>
                }
              </div>
            ))}
            {
              <LiquidButton
                {...ui.props({
                  'data-s-c7cda4e12': '',
                  variant: 'outline',
                  type: 'button',
                  className: 'btn btn-secondary',
                  disabled: $.rules.length >= 64,
                  onClick: $.addRule,
                })}
              >
                {<Icon {...ui.props({ 'data-s-c7cda4e12': '', name: 'plus', size: 'sm' })} />}
                {ui.text($.t('admin.accounts.opencode.addRule'))}
              </LiquidButton>
            }
          </div>
        ) : null}
      </div>
    )
  },
)

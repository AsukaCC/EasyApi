import { LiquidButton, LiquidInput } from '@/components/liquid'
import { computed, onUnmounted, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { useClipboard } from '@/composables/useClipboard'
import { useAccountTotp } from '@/composables/useAccountTotp'
import { getAccountLoginCredentials, type AccountLoginCredentials } from '@/api/admin/accountLogin'
import type { Account } from '@/types'
import './AccountLoginFields.css'

import * as ui from '@/ui/view'

export default ui.view(
  'AccountLoginFields',
  ['modelValue', 'account', 'active', 'readonly', 'compact'],
  ['onUpdateModelValue'],
  [],
  (ctx) => {
    const props = ctx.defaults<{
      modelValue?: AccountLoginCredentials
      account?: Account | null
      active?: boolean
      readonly?: boolean
      compact?: boolean
    }>({
      modelValue: () => ({}),
      account: null,
      active: true,
      readonly: false,
      compact: false,
    })
    const emit = ctx.events<{ 'update:modelValue': [value: AccountLoginCredentials] }>()
    const { t } = useI18n()
    const { copyToClipboard } = useClipboard()
    type FieldKey = keyof AccountLoginCredentials
    const fields = computed<{ key: FieldKey; label: string; secret: boolean }[]>(() => [
      { key: 'login_username', label: t(props.compact ? 'admin.accounts.loginInfo.account' : 'admin.accounts.loginInfo.username'), secret: false },
      { key: 'login_password', label: t(props.compact ? 'admin.accounts.loginInfo.shortPassword' : 'admin.accounts.loginInfo.password'), secret: true },
      { key: 'login_totp_secret', label: props.compact ? '2FA' : t('admin.accounts.loginInfo.secret'), secret: true },
    ])
    const loaded = ref<AccountLoginCredentials>({})
    const revealed = ref<Partial<Record<FieldKey, boolean>>>({})
    const loading = ref(false)
    const loadFailed = ref(false)
    const retry = ref(0)
    let controller: AbortController | undefined
    function valueFor(key: FieldKey) {
      return props.modelValue[key] ?? loaded.value[key] ?? ''
    }
    function setValue(key: FieldKey, value: string) {
      emit('update:modelValue', { ...props.modelValue, [key]: value })
    }
    const { code, remaining, invalid, refresh } = useAccountTotp(
      computed(() => valueFor('login_totp_secret')),
      computed(() => props.active),
    )
    function copyCode() {
      refresh()
      if (code.value) void copyToClipboard(code.value)
    }
    watch(
      [() => props.active, () => props.account?.id, retry],
      async ([active, id], _, onCleanup) => {
        controller?.abort()
        loaded.value = {}
        revealed.value = {}
        loadFailed.value = false
        loading.value = false
        if (
          !active ||
          !id ||
          !fields.value.some((field) => props.account?.credentials_status?.[`has_${field.key}`])
        )
          return
        const request = new AbortController()
        controller = request
        onCleanup(() => request.abort())
        loading.value = true
        try {
          const result = await getAccountLoginCredentials(id, request.signal)
          if (!request.signal.aborted) loaded.value = result
        } catch {
          if (!request.signal.aborted) loadFailed.value = true
        } finally {
          if (!request.signal.aborted) loading.value = false
        }
      },
      { immediate: true },
    )
    onUnmounted(() => {
      controller?.abort()
      loaded.value = {}
    })

    const $ = ui.bindings({
      t,
      loading,
      retry,
      loadFailed,
      fields,
      valueFor,
      revealed,
      setValue,
      copyToClipboard,
      invalid,
      code,
      remaining,
      copyCode,
    })
    return () => (
      <section data-s-7578b9763="" className="account-login-fields">
        {!props.compact && <h3 data-s-7578b9763="">{$.t('admin.accounts.loginInfo.title')}</h3>}
        {$.loading ? (
          <p data-s-7578b9763="" role="status">
            {ui.text($.t('common.loading'))}
          </p>
        ) : null}
        {$.loadFailed ? (
          <div data-s-7578b9763="" className="account-login-error" role="alert">
            {ui.text($.t('admin.accounts.loginInfo.loadFailed'))}{' '}
            {
              <LiquidButton
                {...ui.props({
                  'data-s-7578b9763': '',
                  variant: 'outline',
                  size: 'sm',
                  type: 'button',
                  className: '',
                  title: $.t('common.retry'),
                  'aria-label': $.t('common.retry'),
                  onClick: () => {
                    $.retry++
                  },
                })}
              >
                {<Icon {...ui.props({ 'data-s-7578b9763': '', name: 'refresh', size: 'sm' })} />}
              </LiquidButton>
            }
          </div>
        ) : null}
        {ui.list($.fields, (field) => (
          <div key={field.key} data-s-7578b9763="" className="account-login-field">
            {
              <label data-s-7578b9763="">
                {
                  <span data-s-7578b9763="" className="input-label">
                    {ui.text(field.label)}
                  </span>
                }
                {
                  <span data-s-7578b9763="" className="account-login-input">
                    {
                      <LiquidInput passwordToggle={false}
                        {...ui.dom({
                          'data-s-7578b9763': '',
                          name: field.key,
                          value: $.valueFor(field.key),
                          type: field.secret && !$.revealed[field.key] ? 'password' : 'text',
                          readOnly: ctx.props.readonly,
                          disabled: $.loading,
                          className: 'input',
                          maxLength: '4096',
                          autoComplete: field.secret ? 'new-password' : 'off',
                          spellCheck: 'false',
                          placeholder:
                            field.key === 'login_totp_secret'
                              ? $.t('admin.accounts.loginInfo.secretPlaceholder')
                              : '',
                          onInput: ($event: any) => {
                            $.setValue(field.key, ($event.target as HTMLInputElement).value)
                          },
                        })}
                      />
                    }
                    {field.secret ? (
                      <LiquidButton
                        {...ui.props({
                          'data-s-7578b9763': '',
                          variant: 'outline',
                          type: 'button',
                          className: '',
                          title: $.revealed[field.key]
                            ? $.t('admin.accounts.loginInfo.hide')
                            : $.t('admin.accounts.loginInfo.show'),
                          'aria-label': $.revealed[field.key]
                            ? $.t('admin.accounts.loginInfo.hide')
                            : $.t('admin.accounts.loginInfo.show'),
                          'aria-pressed': !!$.revealed[field.key],
                          onClick: () => {
                            $.revealed[field.key] = !$.revealed[field.key]
                          },
                        })}
                      >
                        {
                          <Icon
                            {...ui.props({
                              'data-s-7578b9763': '',
                              name: $.revealed[field.key] ? 'eyeOff' : 'eye',
                              size: 'sm',
                            })}
                          />
                        }
                      </LiquidButton>
                    ) : null}
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-7578b9763': '',
                          variant: 'outline',
                          type: 'button',
                          className: '',
                          disabled: !$.valueFor(field.key),
                          title: $.t('common.copy'),
                          'aria-label': $.t('common.copy'),
                          onClick: () => {
                            $.copyToClipboard($.valueFor(field.key))
                          },
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-7578b9763': '', name: 'copy', size: 'sm' })} />}
                      </LiquidButton>
                    }
                  </span>
                }
              </label>
            }
          </div>
        ))}
        {$.invalid ? (
          <p data-s-7578b9763="" className="account-login-error" role="alert">
            {ui.text($.t('admin.accounts.loginInfo.invalidSecret'))}
          </p>
        ) : null}
        {$.code || props.compact ? (
          <div data-s-7578b9763="" className="account-login-code">
            <span>{$.t(props.compact ? 'admin.accounts.loginInfo.shortCode' : 'admin.accounts.loginInfo.code')}</span>
            <output data-s-7578b9763="">{$.code || '—'}</output>
            {$.code && <span>{$.t('admin.accounts.loginInfo.remaining', { seconds: $.remaining })}</span>}
            {
              <LiquidButton
                {...ui.props({
                  'data-s-7578b9763': '',
                  variant: 'outline',
                  type: 'button',
                  className: '',
                  title: $.t('common.copy'),
                  'aria-label': $.t('common.copy'),
                  disabled: !$.code,
                  onClick: $.copyCode,
                })}
              >
                {<Icon {...ui.props({ 'data-s-7578b9763': '', name: 'copy', size: 'sm' })} />}
              </LiquidButton>
            }
          </div>
        ) : null}
      </section>
    )
  },
)

import { LiquidButton } from '@/components/liquid'
import { computed, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import type { Account } from '@/types'
import {
  accountProtection,
  type IntegrityMode,
  type ProtectionPreview,
  type ProtectionStrategy,
} from '@/api/admin/accountProtection'
import ConfirmDialog from '@/components/common/ConfirmDialog'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import './AccountProtectionPanel.css'

import * as ui from '@/ui/view'

export default ui.view(
  'AccountProtectionPanel',
  ['account', 'compact'],
  ['onUpdated', 'onBusy'],
  ['compact'],
  (ctx) => {
    const props = ctx.inputs<{ account: Account; compact?: boolean }>()
    const emit = ctx.events<{ updated: [account: Account]; busy: [value: boolean] }>()
    const { t } = useI18n()
    const current = ref(props.account)
    const selected = ref('legacy')
    const strategies = ref<ProtectionStrategy[]>([])
    const diagnostics = ref(false)
    const busy = ref(false)
    const error = ref('')
    const confirm = ref<'apply' | 'enable' | 'disable' | null>(null)
    const preview = ref<ProtectionPreview | null>(null)
    const runtime = ref<ProtectionPreview['runtime']>()
    const integrityModes: IntegrityMode[] = ['off', 'observe', 'enforce']
    const integrity = computed((): IntegrityMode => {
      const mode = current.value.extra?.request_integrity_mode ?? runtime.value?.integrity_mode
      return mode === 'observe' || mode === 'enforce' ? mode : 'off'
    })
    const eligibleStrategies = computed(() =>
      strategies.value.filter(
        (s) =>
          s.apply_supported &&
          (!s.diagnostic_only || diagnostics.value) &&
          (!s.requires_openai ||
            (current.value.platform === 'openai' && ['oauth', 'setup-token'].includes(current.value.type))),
      ),
    )
    const strategyOptions = computed(() =>
      eligibleStrategies.value.map((strategy) => ({
        value: strategy.id,
        label: modeName(strategy.id),
      })),
    )
    const integrityOptions = computed(() =>
      integrityModes.map((mode) => ({
        value: mode,
        label: t('admin.accounts.protection.' + mode),
      })),
    )
    const modeName = (mode: string) => t('admin.accounts.protection.modes.' + mode)
    const formatValue = (value: unknown) =>
      value == null ? '-' : typeof value === 'object' ? JSON.stringify(value) : String(value)

    async function run(action: () => Promise<void>) {
      if (busy.value) return
      busy.value = true
      emit('busy', true)
      error.value = ''
      try {
        await action()
      } catch (e) {
        error.value = (e as { message?: string }).message || t('common.error')
      } finally {
        busy.value = false
        emit('busy', false)
      }
    }
    async function refresh() {
      const id = current.value.id
      const result = await accountProtection.preview(id)
      if (current.value.id === id) runtime.value = result.runtime
    }
    watch(
      () => props.account,
      (account) => {
        current.value = account
      },
      { immediate: true },
    )
    watch(
      () => props.account.id,
      () => {
        confirm.value = null
        preview.value = null
        if (!props.compact)
          void run(async () => {
            strategies.value = await accountProtection.strategies()
            await refresh()
          })
      },
      { immediate: true },
    )
    function requestToggle(event: Event) {
      ;(event.target as HTMLInputElement).checked = current.value.anti_degradation === true
      preview.value = null
      confirm.value = current.value.anti_degradation ? 'disable' : 'enable'
    }
    async function previewStrategy() {
      await run(async () => {
        preview.value = await accountProtection.preview(current.value.id, selected.value)
        if (preview.value.eligible) confirm.value = 'apply'
        else error.value = preview.value.reason || ''
      })
    }
    async function commit() {
      const action = confirm.value
      if (!action) return
      await run(async () => {
        const id = current.value.id
        const updated =
          action === 'apply'
            ? await accountProtection.apply(id, selected.value)
            : await accountProtection.set(id, action === 'enable')
        if (current.value.id === id) current.value = updated
        confirm.value = null
        emit('updated', updated)
        if (!props.compact) await refresh()
      })
    }
    async function saveIntegrity(mode: string | number | boolean | null) {
      const next = String(mode ?? 'off') as IntegrityMode
      await run(async () => {
        const id = current.value.id
        const updated = await accountProtection.integrity(id, next)
        if (current.value.id === id) current.value = updated
        emit('updated', updated)
        await refresh()
      })
    }

    const $ = ui.bindings({
      busy,
      current,
      requestToggle,
      t,
      modeName,
      strategyOptions,
      selected,
      previewStrategy,
      integrity,
      integrityOptions,
      saveIntegrity,
      diagnostics,
      runtime,
      error,
      confirm,
      commit,
      preview,
      formatValue,
    })
    return () => (
      <>
        {
          <fieldset {...ui.dom({ 'data-s-0dc64fe6d': '', className: 'protection-panel', disabled: $.busy })}>
            {
              <div data-s-0dc64fe6d="" className="protection-heading">
                {
                  <label data-s-0dc64fe6d="" className="protection-toggle">
                    {
                      <input
                        {...ui.dom({
                          'data-s-0dc64fe6d': '',
                          type: 'checkbox',
                          checked: $.current.anti_degradation === true,
                          onNativeChange: $.requestToggle,
                        })}
                      />
                    }
                    {<span data-s-0dc64fe6d="">{ui.text($.t('admin.accounts.protection.title'))}</span>}
                  </label>
                }
                {$.current.anti_degradation ? (
                  <span data-s-0dc64fe6d="">
                    {ui.text($.modeName($.current.protection_mode || 'legacy'))}
                  </span>
                ) : null}
              </div>
            }
            {!ctx.props.compact ? (
              <>
                {
                  <div data-s-0dc64fe6d="" className="protection-controls">
                    {
                      <label data-s-0dc64fe6d="">
                        {
                          <span data-s-0dc64fe6d="" className="input-label">
                            {ui.text($.t('admin.accounts.protection.strategy'))}
                          </span>
                        }
                        {
                          <Select
                            {...ui.props({
                              'data-s-0dc64fe6d': '',
                              options: $.strategyOptions,
                              searchable: false,
                              modelValue: $.selected,
                              onUpdateModelValue: ($next: any) => {
                                $.selected = $next
                              },
                            })}
                          />
                        }
                      </label>
                    }
                    {
                      <LiquidButton
                        {...ui.props({
                          'data-s-0dc64fe6d': '',
                          variant: 'outline',
                          type: 'button',
                          className: 'btn btn-secondary',
                          onClick: $.previewStrategy,
                        })}
                      >
                        {<Icon {...ui.props({ 'data-s-0dc64fe6d': '', name: 'shield', size: 'sm' })} />}
                        {ui.text($.t('admin.accounts.protection.preview'))}
                      </LiquidButton>
                    }
                    {$.current.platform === 'openai' ? (
                      <label data-s-0dc64fe6d="">
                        {
                          <span data-s-0dc64fe6d="" className="input-label">
                            {ui.text($.t('admin.accounts.protection.integrity'))}
                          </span>
                        }
                        {
                          <Select
                            {...ui.props({
                              'data-s-0dc64fe6d': '',
                              modelValue: $.integrity,
                              options: $.integrityOptions,
                              searchable: false,
                              onUpdateModelValue: $.saveIntegrity,
                            })}
                          />
                        }
                      </label>
                    ) : null}
                  </div>
                }
                {
                  <label data-s-0dc64fe6d="" className="protection-toggle">
                    {
                      <input
                        {...ui.dom(
                          { 'data-s-0dc64fe6d': '', type: 'checkbox' },
                          ui.control(
                            'input',
                            'checkbox',
                            $.diagnostics,
                            ($next: any) => {
                              $.diagnostics = $next
                            },
                            [],
                            undefined,
                          ),
                        )}
                      />
                    }
                    {ui.text($.t('admin.accounts.protection.diagnostics'))}
                  </label>
                }
                {$.runtime ? (
                  <dl data-s-0dc64fe6d="" className="protection-runtime">
                    {<dt data-s-0dc64fe6d="">{ui.text($.t('admin.accounts.protection.configuredTLS'))}</dt>}
                    {<dd data-s-0dc64fe6d="">{ui.text($.runtime.configured_tls)}</dd>}
                    {<dt data-s-0dc64fe6d="">{ui.text($.t('admin.accounts.protection.effectiveTLS'))}</dt>}
                    {<dd data-s-0dc64fe6d="">{ui.text($.runtime.effective_tls)}</dd>}
                    {<dt data-s-0dc64fe6d="">{ui.text($.t('admin.accounts.protection.observation'))}</dt>}
                    {
                      <dd data-s-0dc64fe6d="">
                        {ui.text(
                          $.t(
                            'admin.accounts.protection.' + ($.runtime.observed ? 'observed' : 'unverified'),
                          ),
                        )}
                      </dd>
                    }
                    {<dt data-s-0dc64fe6d="">{ui.text($.t('admin.accounts.protection.concurrency'))}</dt>}
                    {<dd data-s-0dc64fe6d="">{ui.text($.runtime.concurrency)}</dd>}
                  </dl>
                ) : null}
                {$.runtime?.tls_reason ? (
                  <p data-s-0dc64fe6d="" className="text-sm text-amber-600">
                    {ui.text($.runtime.tls_reason)}
                  </p>
                ) : null}
              </>
            ) : null}
            {$.error ? (
              <p data-s-0dc64fe6d="" role="alert" className="text-sm text-red-600">
                {ui.text($.error)}
              </p>
            ) : null}
          </fieldset>
        }
        {
          <ConfirmDialog
            {...ui.props({
              'data-s-0dc64fe6d': '',
              show: $.confirm !== null,
              title: $.t('admin.accounts.protection.title'),
              message: $.t(
                'admin.accounts.protection.' + ($.confirm === 'disable' ? 'disableConfirm' : 'applyConfirm'),
              ),
              danger: $.confirm === 'disable',
              onCancel: () => {
                $.confirm = null
              },
              onConfirm: $.commit,
            })}
          >
            {$.preview ? (
              <div data-s-0dc64fe6d="" className="protection-preview">
                {$.preview.reason ? <p data-s-0dc64fe6d="">{ui.text($.preview.reason)}</p> : null}
                {ui.list($.preview.issues || [], (issue) => (
                  <p key={issue} data-s-0dc64fe6d="" className="text-amber-600">
                    {ui.text(issue)}
                  </p>
                ))}
                {ui.list($.preview.changes, (change) => (
                  <div key={change.key} data-s-0dc64fe6d="">
                    {<strong data-s-0dc64fe6d="">{ui.text(change.key)}</strong>}
                    {': '}
                    {ui.text($.formatValue(change.from))}
                    {' → '}
                    {ui.text($.formatValue(change.to))}
                  </div>
                ))}
              </div>
            ) : null}
          </ConfirmDialog>
        }
      </>
    )
  },
)

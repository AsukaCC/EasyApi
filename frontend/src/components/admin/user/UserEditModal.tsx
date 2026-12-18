import { LiquidButton } from '@/components/liquid'
import { ref, reactive, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { useClipboard } from '@/composables/useClipboard'
import { adminAPI } from '@/api/admin'
import type { AdminUser, UserAttributeValuesMap } from '@/types'
import type { UserLevelRule } from '@/api/admin/users'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import UserAttributeForm from '@/components/user/UserAttributeForm'
import Icon from '@/components/icons/Icon'
import { useStepUp, isStepUpBlocked, isStepUpCancelled, stepUpBlockReason } from '@/composables/useStepUp'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import './UserEditModal.css'

import * as ui from '@/ui/view'

export default ui.view('UserEditModal', ['show', 'user'], ['onClose', 'onSuccess'], ['show'], (ctx) => {
  const props = ctx.inputs<{ show: boolean; user: AdminUser | null }>()
  const emit = ctx.emit
  const { t } = useI18n()
  const appStore = useAppStore()
  const { copyToClipboard } = useClipboard()

  const submitting = ref(false)
  const passwordCopied = ref(false)
  const form = reactive({
    email: '',
    password: '',
    username: '',
    notes: '',
    role: 'user',
    concurrency: 1,
    rpm_limit: 0,
    customAttributes: {} as UserAttributeValuesMap,
  })
  const levelRules = ref<UserLevelRule[]>([])
  const selectedLevelRuleIDs = ref<string[]>([])
  const levelRulesLoading = ref(false)
  const levelRulesLoaded = ref(false)

  watch(
    () => props.user,
    (u) => {
      if (u) {
        Object.assign(form, {
          email: u.email,
          password: '',
          username: u.username || '',
          notes: u.notes || '',
          role: u.role || 'user',
          concurrency: u.concurrency,
          rpm_limit: u.rpm_limit ?? 0,
          customAttributes: {},
        })
        passwordCopied.value = false
        selectedLevelRuleIDs.value = []
        levelRulesLoaded.value = false
        if (props.show) void loadLevelRules(u.id)
      }
    },
    { immediate: true },
  )

  watch(
    () => props.show,
    (show) => {
      if (show && props.user) void loadLevelRules(props.user.id)
    },
  )

  async function loadLevelRules(userId: string) {
    levelRulesLoading.value = true
    try {
      const [available, assigned] = await Promise.all([
        adminAPI.users.listLevelRules(),
        adminAPI.users.getUserLevelRules(userId),
      ])
      levelRules.value = available
      selectedLevelRuleIDs.value = assigned.map((rule) => rule.id)
      levelRulesLoaded.value = true
    } catch {
      levelRulesLoaded.value = false
    } finally {
      levelRulesLoading.value = false
    }
  }

  function toggleLevelRule(ruleID: string, checked: boolean) {
    if (checked) selectedLevelRuleIDs.value = [ruleID]
  }

  const generatePassword = () => {
    const chars = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789!@#$%^&*'
    let p = ''
    for (let i = 0; i < 16; i++) p += chars.charAt(Math.floor(Math.random() * chars.length))
    form.password = p
  }
  const copyPassword = async () => {
    if (form.password && (await copyToClipboard(form.password, t('admin.users.passwordCopied')))) {
      passwordCopied.value = true
      setTimeout(() => (passwordCopied.value = false), 2000)
    }
  }
  const stepUp = useStepUp()

  const handleUpdateUser = async () => {
    if (!props.user) return
    if (!form.email.trim()) {
      appStore.showError(t('admin.users.emailRequired'))
      return
    }
    if (form.concurrency < 1) {
      appStore.showError(t('admin.users.concurrencyMin'))
      return
    }
    const userId = props.user.id
    submitting.value = true
    try {
      const data: any = {
        email: form.email,
        username: form.username,
        notes: form.notes,
        role: form.role,
        concurrency: form.concurrency,
        rpm_limit: form.rpm_limit,
      }
      if (form.password.trim()) data.password = form.password.trim()
      // 提升为管理员属敏感操作：后端返回 STEP_UP_REQUIRED 时弹 TOTP 验证并重试
      await stepUp.run(() => adminAPI.users.update(userId, data))
      if (levelRulesLoaded.value) {
        await adminAPI.users.replaceUserLevelRules(userId, selectedLevelRuleIDs.value)
      }
      if (Object.keys(form.customAttributes).length > 0)
        await adminAPI.userAttributes.updateUserAttributeValues(userId, form.customAttributes)
      appStore.showSuccess(t('admin.users.userUpdated'))
      emit('success')
      emit('close')
    } catch (e: any) {
      if (isStepUpCancelled(e)) {
        // 用户主动取消二次验证：静默返回，表单保持打开。
      } else if (isStepUpBlocked(e)) {
        appStore.showError(
          stepUpBlockReason(e) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
            ? t('stepUp.adminApiKeyForbidden')
            : t('stepUp.notEnabled'),
        )
      } else {
        appStore.showError(e?.message || t('admin.users.failedToUpdate'))
      }
    } finally {
      submitting.value = false
    }
  }

  const $ = ui.bindings({
    t,
    submitting,
    handleUpdateUser,
    form,
    copyPassword,
    passwordCopied,
    generatePassword,
    levelRulesLoading,
    levelRules,
    selectedLevelRuleIDs,
    toggleLevelRule,
    stepUp,
  })
  return () => (
    <>
      {
        <BaseDialog
          {...ui.props({
            'data-s-9ef8cb475': '',
            show: ctx.props.show,
            title: $.t('admin.users.editUser'),
            width: 'normal',
            onClose: () => {
              ctx.emit('close')
            },
            slots: {
              footer: () => (
                <div data-s-9ef8cb475="" className="components-admin-user-user-edit-modal__panel-3">
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-9ef8cb475': '',
                        variant: 'outline',
                        onClick: () => {
                          ctx.emit('close')
                        },
                        type: 'button',
                        className: 'btn btn-secondary',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <button
                      {...ui.dom({
                        'data-s-9ef8cb475': '',
                        type: 'submit',
                        form: 'edit-user-form',
                        disabled: $.submitting,
                        className: 'btn btn-primary',
                      })}
                    >
                      {ui.text($.submitting ? $.t('admin.users.updating') : $.t('common.update'))}
                    </button>
                  }
                </div>
              ),
            },
          })}
        >
          {ctx.props.user ? (
            <form
              {...ui.dom({
                'data-s-9ef8cb475': '',
                id: 'edit-user-form',
                onSubmit: ui.event(['prevent'], $.handleUpdateUser),
                className: 'components-admin-user-user-edit-modal__form',
              })}
            >
              {
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.email'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        { 'data-s-9ef8cb475': '', type: 'email', className: 'input' },
                        ui.control(
                          'input',
                          'email',
                          $.form.email,
                          ($next: any) => {
                            $.form.email = $next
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
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.password'))}
                    </label>
                  }
                  {
                    <div data-s-9ef8cb475="" className="components-admin-user-user-edit-modal__panel">
                      {
                        <div data-s-9ef8cb475="" className="components-admin-user-user-edit-modal__panel-2">
                          {
                            <input
                              {...ui.dom(
                                {
                                  'data-s-9ef8cb475': '',
                                  type: 'text',
                                  className: 'components-admin-user-user-edit-modal__field input',
                                  placeholder: $.t('admin.users.enterNewPassword'),
                                },
                                ui.control(
                                  'input',
                                  'text',
                                  $.form.password,
                                  ($next: any) => {
                                    $.form.password = $next
                                  },
                                  [],
                                  undefined,
                                ),
                              )}
                            />
                          }
                          {$.form.password ? (
                            <LiquidButton
                              {...ui.props({
                                'data-s-9ef8cb475': '',
                                variant: 'ghost',
                                type: 'button',
                                onClick: $.copyPassword,
                                className: [
                                  'components-admin-user-user-edit-modal__action',
                                  $.passwordCopied
                                    ? 'components-admin-user-user-edit-modal__action-3'
                                    : 'components-admin-user-user-edit-modal__action-4',
                                ],
                              })}
                            >
                              {$.passwordCopied ? (
                                <svg
                                  {...ui.dom({
                                    'data-s-9ef8cb475': '',
                                    className: 'components-admin-user-user-edit-modal__icon',
                                    fill: 'none',
                                    stroke: 'currentColor',
                                    viewBox: '0 0 24 24',
                                    strokeWidth: '2',
                                  })}
                                >
                                  {
                                    <path
                                      data-s-9ef8cb475=""
                                      strokeLinecap="round"
                                      strokeLinejoin="round"
                                      d="M5 13l4 4L19 7"
                                    />
                                  }
                                </svg>
                              ) : (
                                <svg
                                  {...ui.dom({
                                    'data-s-9ef8cb475': '',
                                    className: 'components-admin-user-user-edit-modal__icon',
                                    fill: 'none',
                                    stroke: 'currentColor',
                                    viewBox: '0 0 24 24',
                                    strokeWidth: '1.5',
                                  })}
                                >
                                  {
                                    <path
                                      data-s-9ef8cb475=""
                                      strokeLinecap="round"
                                      strokeLinejoin="round"
                                      d="M15.666 3.888A2.25 2.25 0 0013.5 2.25h-3c-1.03 0-1.9.693-2.166 1.638m7.332 0c.055.194.084.4.084.612v0a.75.75 0 01-.75.75H9a.75.75 0 01-.75-.75v0c0-.212.03-.418.084-.612m7.332 0c.646.049 1.288.11 1.927.184 1.1.128 1.907 1.077 1.907 2.185V19.5a2.25 2.25 0 01-2.25 2.25H6.75A2.25 2.25 0 014.5 19.5V6.257c0-1.108.806-2.057 1.907-2.185a48.208 48.208 0 011.927-.184"
                                    />
                                  }
                                </svg>
                              )}
                            </LiquidButton>
                          ) : null}
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            'data-s-9ef8cb475': '',
                            variant: 'outline',
                            type: 'button',
                            onClick: $.generatePassword,
                            className: 'components-admin-user-user-edit-modal__action-2 btn btn-secondary',
                          })}
                        >
                          {<Icon {...ui.props({ 'data-s-9ef8cb475': '', name: 'refresh', size: 'md' })} />}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.username'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        { 'data-s-9ef8cb475': '', type: 'text', className: 'input' },
                        ui.control(
                          'input',
                          'text',
                          $.form.username,
                          ($next: any) => {
                            $.form.username = $next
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
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.form.roleLabel'))}
                    </label>
                  }
                  {
                    <Select
                      {...ui.props({
                        'data-s-9ef8cb475': '',
                        options: [
                          {
                            value: 'user',
                            label: $.t('admin.users.roles.user'),
                          },
                          {
                            value: 'admin',
                            label: $.t('admin.users.roles.admin'),
                          },
                        ],
                        modelValue: $.form.role,
                        onUpdateModelValue: ($next: any) => {
                          $.form.role = $next
                        },
                      })}
                    />
                  }
                </div>
              }
              {
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.notes'))}
                    </label>
                  }
                  {
                    <textarea
                      {...ui.dom(
                        { 'data-s-9ef8cb475': '', rows: '3', className: 'input' },
                        ui.control(
                          'textarea',
                          '',
                          $.form.notes,
                          ($next: any) => {
                            $.form.notes = $next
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
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.columns.concurrency'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        { 'data-s-9ef8cb475': '', type: 'number', className: 'input' },
                        ui.control(
                          'input',
                          'number',
                          $.form.concurrency,
                          ($next: any) => {
                            $.form.concurrency = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                </div>
              }
              {
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.form.rpmLimit'))}
                    </label>
                  }
                  {
                    <input
                      {...ui.dom(
                        {
                          'data-s-9ef8cb475': '',
                          type: 'number',
                          min: '0',
                          step: '1',
                          className: 'input',
                          placeholder: $.t('admin.users.form.rpmLimitPlaceholder'),
                        },
                        ui.control(
                          'input',
                          'number',
                          $.form.rpm_limit,
                          ($next: any) => {
                            $.form.rpm_limit = $next
                          },
                          ['number'],
                          undefined,
                        ),
                      )}
                    />
                  }
                  {
                    <p data-s-9ef8cb475="" className="input-hint">
                      {ui.text($.t('admin.users.form.rpmLimitHint'))}
                    </p>
                  }
                </div>
              }
              {
                <div data-s-9ef8cb475="" className="user-edit-modal__level-rules">
                  {
                    <label data-s-9ef8cb475="" className="input-label" id="user-level-rules-label">
                      {ui.text($.t('admin.users.levels.assignedRules'))}
                    </label>
                  }
                  {
                    <div
                      {...ui.dom({
                        'data-s-9ef8cb475': '',
                        className: 'user-edit-modal__rule-list',
                        role: 'group',
                        'aria-labelledby': 'user-level-rules-label',
                        'aria-busy': $.levelRulesLoading,
                      })}
                    >
                      {$.levelRulesLoading ? (
                        <p data-s-9ef8cb475="" className="user-edit-modal__rule-empty">
                          {ui.text($.t('common.loading'))}
                        </p>
                      ) : $.levelRules.length === 0 ? (
                        <p data-s-9ef8cb475="" className="user-edit-modal__rule-empty">
                          {ui.text($.t('admin.users.levels.empty'))}
                        </p>
                      ) : null}
                      {ui.list($.levelRules, (rule) => (
                        <label key={rule.id} data-s-9ef8cb475="" className="user-edit-modal__rule">
                          {
                            <input
                              {...ui.dom({
                                'data-s-9ef8cb475': '',
                                type: 'radio',
                                name: 'user-level-rule',
                                value: rule.id,
                                checked: $.selectedLevelRuleIDs.includes(rule.id),
                                disabled: $.levelRulesLoading || !rule.enabled,
                                onNativeChange: ($event: any) => {
                                  $.toggleLevelRule(rule.id, ($event.target as HTMLInputElement).checked)
                                },
                              })}
                            />
                          }
                          {
                            <span data-s-9ef8cb475="" className="user-edit-modal__rule-name">
                              {ui.text(rule.name)}
                            </span>
                          }
                          {
                            <span data-s-9ef8cb475="" className="user-edit-modal__rule-window">
                              {ui.text(rule.window_days)}
                              {'d'}
                            </span>
                          }
                        </label>
                      ))}
                    </div>
                  }
                  {
                    <p data-s-9ef8cb475="" className="input-hint">
                      {ui.text($.t('admin.users.levels.assignmentHint'))}
                    </p>
                  }
                </div>
              }
              {
                <UserAttributeForm
                  {...ui.props({
                    'data-s-9ef8cb475': '',
                    userId: ctx.props.user?.id,
                    modelValue: $.form.customAttributes,
                    onUpdateModelValue: ($next: any) => {
                      $.form.customAttributes = $next
                    },
                  })}
                />
              }
            </form>
          ) : null}
        </BaseDialog>
      }
      {<TotpStepUpDialog {...ui.props({ 'data-s-9ef8cb475': '', controller: $.stepUp })} />}
    </>
  )
})

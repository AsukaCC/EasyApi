import { LiquidButton } from '@/components/liquid'
import { computed, reactive, ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api/admin'
import { useAppStore } from '@/stores/app'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import { useStepUp, isStepUpBlocked, isStepUpCancelled, stepUpBlockReason } from '@/composables/useStepUp'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import type { UserLevelRule } from '@/api/admin/users'

import * as ui from '@/ui/view'

export default ui.view('UserCreateModal', ['show'], ['onClose', 'onSuccess'], ['show'], (ctx) => {
  const props = ctx.inputs<{ show: boolean }>()
  const emit = ctx.emit
  const { t } = useI18n()
  const appStore = useAppStore()

  const form = reactive({
    email: '',
    password: '',
    username: '',
    notes: '',
    role: 'user' as 'user' | 'admin',
    balance: '',
    balance_type: 'bonus' as 'recharge' | 'bonus',
    bonus_validity_days: 90,
    concurrency: 1,
    rpm_limit: 0,
  })

  const stepUp = useStepUp()
  const loading = ref(false)
  const rulesLoading = ref(false)
  const levelRules = ref<UserLevelRule[]>([])
  const selectedRuleID = ref('')
  const createdUserID = ref('')
  const ruleOptions = computed(() => [
    { value: '', label: t('admin.users.levels.defaultRule') },
    ...levelRules.value.filter((rule) => rule.enabled).map((rule) => ({ value: rule.id, label: rule.name })),
  ])
  watch(
    () => props.show,
    async (show) => {
      if (!show) return
      createdUserID.value = ''
      selectedRuleID.value = ''
      rulesLoading.value = true
      try {
        levelRules.value = await adminAPI.users.listLevelRules()
      } catch {
        levelRules.value = []
        appStore.showError(t('admin.users.levels.loadFailed'))
      } finally {
        rulesLoading.value = false
      }
    },
    { immediate: true },
  )

  const submit = async () => {
    if (loading.value) return
    loading.value = true
    try {
      const { balance: rawBalance, ...rest } = { ...form }
      const balance = String(rawBalance).trim()
      const payload: typeof rest & { balance?: number } = { ...rest }
      if (balance !== '') {
        payload.balance = Number(balance)
      }
      // 创建管理员属敏感操作：后端返回 STEP_UP_REQUIRED 时弹 TOTP 验证并重试
      if (!createdUserID.value) {
        const user = await stepUp.run(() => adminAPI.users.create(payload))
        createdUserID.value = user.id
      }
      if (selectedRuleID.value) {
        await adminAPI.users.replaceUserLevelRules(createdUserID.value, [selectedRuleID.value])
      }
      appStore.showSuccess(t('admin.users.userCreated'))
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
        appStore.showError(e?.message || t('admin.users.failedToCreate'))
      }
    } finally {
      loading.value = false
    }
  }

  watch(
    () => props.show,
    (v) => {
      if (v)
        Object.assign(form, {
          email: '',
          password: '',
          username: '',
          notes: '',
          role: 'user',
          balance: '',
          balance_type: 'bonus',
          bonus_validity_days: 90,
          concurrency: 1,
          rpm_limit: 0,
        })
    },
  )

  const generateRandomPassword = () => {
    const chars = 'ABCDEFGHJKLMNPQRSTUVWXYZabcdefghjkmnpqrstuvwxyz23456789!@#$%^&*'
    let p = ''
    for (let i = 0; i < 16; i++) p += chars.charAt(Math.floor(Math.random() * chars.length))
    form.password = p
  }

  const $ = ui.bindings({
    t,
    loading,
    submit,
    form,
    generateRandomPassword,
    ruleOptions,
    rulesLoading,
    selectedRuleID,
    createdUserID,
    stepUp,
  })
  return () => (
    <>
      {
        <BaseDialog
          {...ui.props({
            show: ctx.props.show,
            title: $.t('admin.users.createUser'),
            width: 'normal',
            onClose: () => {
              ctx.emit('close')
            },
            slots: {
              footer: () => (
                <div className="components-admin-user-user-create-modal__panel-4">
                  {
                    <LiquidButton
                      {...ui.props({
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
                        type: 'submit',
                        form: 'create-user-form',
                        disabled: $.loading,
                        className: 'btn btn-primary',
                      })}
                    >
                      {ui.text($.loading ? $.t('admin.users.creating') : $.t('common.create'))}
                    </button>
                  }
                </div>
              ),
            },
          })}
        >
          {
            <form
              {...ui.dom({
                id: 'create-user-form',
                onSubmit: ui.event(['prevent'], $.submit),
                className: 'components-admin-user-user-create-modal__form',
              })}
            >
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.email'))}</label>}
                  {
                    <input
                      {...ui.dom(
                        {
                          type: 'email',
                          required: true,
                          className: 'input',
                          placeholder: $.t('admin.users.enterEmail'),
                        },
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
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.password'))}</label>}
                  {
                    <div className="components-admin-user-user-create-modal__panel">
                      {
                        <div className="components-admin-user-user-create-modal__panel-2">
                          {
                            <input
                              {...ui.dom(
                                {
                                  type: 'text',
                                  required: true,
                                  className: 'components-admin-user-user-create-modal__field input',
                                  placeholder: $.t('admin.users.enterPassword'),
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
                        </div>
                      }
                      {
                        <LiquidButton
                          {...ui.props({
                            variant: 'outline',
                            type: 'button',
                            onClick: $.generateRandomPassword,
                            className: 'components-admin-user-user-create-modal__action btn btn-secondary',
                          })}
                        >
                          {<Icon {...ui.props({ name: 'refresh', size: 'md' })} />}
                        </LiquidButton>
                      }
                    </div>
                  }
                </div>
              }
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.username'))}</label>}
                  {
                    <input
                      {...ui.dom(
                        { type: 'text', className: 'input', placeholder: $.t('admin.users.enterUsername') },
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
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.form.roleLabel'))}</label>}
                  {
                    <Select
                      {...ui.props({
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
                <div className="components-admin-user-user-create-modal__panel-3">
                  {
                    <div>
                      {<label className="input-label">{ui.text($.t('admin.users.columns.balance'))}</label>}
                      {
                        <input
                          {...ui.dom(
                            { type: 'number', step: 'any', className: 'input' },
                            ui.control(
                              'input',
                              'number',
                              $.form.balance,
                              ($next: any) => {
                                $.form.balance = $next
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
                    <div>
                      {
                        <label className="input-label">
                          {ui.text($.t('admin.users.columns.concurrency'))}
                        </label>
                      }
                      {
                        <input
                          {...ui.dom(
                            { type: 'number', className: 'input' },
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
                </div>
              }
              {$.form.balance !== '' ? (
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.balanceType'))}</label>}
                  {
                    <Select
                      {...ui.props({
                        options: [
                          {
                            value: 'bonus',
                            label: $.t('admin.users.bonusBalance'),
                          },
                          {
                            value: 'recharge',
                            label: $.t('admin.users.rechargeBalance'),
                          },
                        ],
                        modelValue: $.form.balance_type,
                        onUpdateModelValue: ($next: any) => {
                          $.form.balance_type = $next
                        },
                      })}
                    />
                  }
                </div>
              ) : null}
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.form.rpmLimit'))}</label>}
                  {
                    <input
                      {...ui.dom(
                        {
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
                  {<p className="input-hint">{ui.text($.t('admin.users.form.rpmLimitHint'))}</p>}
                </div>
              }
              {
                <div>
                  {<label className="input-label">{ui.text($.t('admin.users.levels.assignedRules'))}</label>}
                  {
                    <Select
                      {...ui.props({
                        options: $.ruleOptions,
                        disabled: $.loading || $.rulesLoading,
                        searchable: false,
                        modelValue: $.selectedRuleID,
                        onUpdateModelValue: ($next: any) => {
                          $.selectedRuleID = $next
                        },
                      })}
                    />
                  }
                  {$.createdUserID ? (
                    <p role="status">{ui.text($.t('admin.users.levels.createdPendingBinding'))}</p>
                  ) : null}
                </div>
              }
            </form>
          }
        </BaseDialog>
      }
      {<TotpStepUpDialog {...ui.props({ controller: $.stepUp })} />}
    </>
  )
})

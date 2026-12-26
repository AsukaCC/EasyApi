import { LiquidButton, LiquidInput, LiquidTextarea } from '@/components/liquid'
import { ref, reactive, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import type { AdminUser, UserAttributeValuesMap } from '@/types'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import UserAttributeForm from '@/components/user/UserAttributeForm'
import UserPasswordField from './UserPasswordField'
import { passwordIssue } from '@/utils/passwordPolicy'
import { useStepUp, isStepUpBlocked, isStepUpCancelled, stepUpBlockReason } from '@/composables/useStepUp'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'

import * as ui from '@/ui/view'

export default ui.view('UserEditModal', ['show', 'user'], ['onClose', 'onSuccess'], ['show'], (ctx) => {
  const props = ctx.inputs<{ show: boolean; user: AdminUser | null }>()
  const emit = ctx.emit
  const { t } = useI18n()
  const appStore = useAppStore()

  const submitting = ref(false)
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
      }
    },
    { immediate: true },
  )

  const stepUp = useStepUp()

  const handleUpdateUser = async () => {
    if (!props.user || submitting.value || (form.password && passwordIssue(form.password))) return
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
      if (form.password) data.password = form.password
      // 提升为管理员属敏感操作：后端返回 STEP_UP_REQUIRED 时弹 TOTP 验证并重试
      await stepUp.run(() => adminAPI.users.update(userId, data))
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
                        className: '',
                      })}
                    >
                      {ui.text($.t('common.cancel'))}
                    </LiquidButton>
                  }
                  {
                    <LiquidButton
                      {...ui.props({
                        'data-s-9ef8cb475': '',
                        type: 'submit',
                        form: 'edit-user-form',
                        disabled: $.submitting || Boolean($.form.password && passwordIssue($.form.password)),
                        className: '',
                      })}
                    >
                      {ui.text($.submitting ? $.t('admin.users.updating') : $.t('common.update'))}
                    </LiquidButton>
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
                    <LiquidInput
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
              <UserPasswordField optional value={$.form.password} disabled={$.submitting}
                onChange={value => { $.form.password = value }} />
              {
                <div data-s-9ef8cb475="">
                  {
                    <label data-s-9ef8cb475="" className="input-label">
                      {ui.text($.t('admin.users.username'))}
                    </label>
                  }
                  {
                    <LiquidInput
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
                    <LiquidTextarea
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
                    <LiquidInput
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
                    <LiquidInput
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

import { LiquidButton } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import LoadingState from '@/components/common/LoadingState'
import { TotpCodeFields } from '@/components/auth/TotpFields'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores'
import { totpErrorKey } from '@/utils/totpError'

import * as ui from '@/ui/view'

export default ui.view(
  'TotpLoginModal',
  ['tempToken', 'userEmailMasked'],
  ['onVerify', 'onCancel'],
  [],
  (ctx) => {
    ctx.inputs<{
      tempToken: string
      userEmailMasked?: string
    }>()

    const emit = ctx.events<{
      verify: [code: string]
      cancel: []
    }>()

    const { t } = useI18n()
    const appStore = useAppStore()

    const verifying = ref(false)
    const codeUsed = ref(false)
    const code = ref<string[]>([])

    // Watch for code changes and auto-submit when 6 digits are entered
    watch(
      () => code.value.join(''),
      (newCode) => {
        if (newCode.length === 6 && !verifying.value) {
          emit('verify', newCode)
        }
      },
    )

    const exposedHandle = ctx.expose({
      setVerifying: (value: boolean) => {
        verifying.value = value
      },
      setError: (error: unknown) => {
        const key = totpErrorKey(error)
        verifying.value = false
        code.value = []
        codeUsed.value = key === 'auth.totp.codeUsed'
        if (!codeUsed.value) appStore.showError(t(key))
        if (key === 'auth.totp.loginExpired') emit('cancel')
      },
    })

    return Object.assign(
      () => (
        <BaseDialog show width="narrow" title={t('auth.totp.loginTitle')} showCloseButton={false}
          closeOnClickOutside onClose={() => { if (!verifying.value) emit('cancel') }}
          slots={{ footer: () => (
            <LiquidButton type="button" variant="outline" disabled={verifying.value} onClick={() => emit('cancel')}>
              {t('common.cancel')}
            </LiquidButton>
          ) }}>
          <div className="grid min-w-0 gap-4 text-center">
            <p role="status" className="text-sm text-muted-foreground">
              {t(codeUsed.value ? 'auth.totp.codeUsed' : 'auth.totp.loginHint')}
            </p>
            {ctx.props.userEmailMasked && <p className="text-sm font-medium">{ctx.props.userEmailMasked}</p>}
            <TotpCodeFields disabled={verifying.value} digits={code.value} onChange={next => { code.value = next }} />
            {verifying.value && <LoadingState variant="inline" size="sm" label={t('common.verifying')} />}
          </div>
        </BaseDialog>
      ),
      { handle: exposedHandle },
    )
  },
)

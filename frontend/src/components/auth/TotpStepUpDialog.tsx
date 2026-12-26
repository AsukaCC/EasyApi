import { LiquidButton } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import LoadingState from '@/components/common/LoadingState'
import { TotpCodeFields } from '@/components/auth/TotpFields'
import { ref, watch } from '@/ui/state'
import { useI18n } from '@/i18n'
import { totpErrorKey } from '@/utils/totpError'
import { useAppStore } from '@/stores'
import { totpAPI } from '@/api'
import type { StepUpController } from '@/composables/useStepUp'

import * as ui from '@/ui/view'

export default ui.view('TotpStepUpDialog', ['controller'], [], [], (ctx) => {
  const props = ctx.inputs<{
    controller: StepUpController
  }>()

  const { t } = useI18n()
  const appStore = useAppStore()

  const verifying = ref(false)
  const code = ref<string[]>([])

  watch(() => props.controller.visible.value, () => { code.value = [] })

  // Auto-submit once 6 digits are entered.
  watch(
    () => code.value.join(''),
    (newCode) => {
      if (newCode.length === 6 && !verifying.value) {
        submit(newCode)
      }
    },
  )

  async function submit(otp: string) {
    verifying.value = true
    try {
      await totpAPI.stepUp(otp)
      verifying.value = false
      code.value = []
      props.controller.onVerified()
    } catch (err) {
      verifying.value = false
      appStore.showError(t(totpErrorKey(err, 'stepUp.verifyFailed')))
      code.value = []
    }
  }

  function handleCancel() {
    if (verifying.value) return
    props.controller.onCancel()
  }

  return () => props.controller.visible.value ? (
    <BaseDialog show width="narrow" title={t('stepUp.title')} showCloseButton={false} zIndex={120}
      closeOnClickOutside onClose={handleCancel}
      slots={{ footer: () => (
        <LiquidButton type="button" variant="outline" disabled={verifying.value} onClick={handleCancel}>
          {t('common.cancel')}
        </LiquidButton>
      ) }}>
      <div className="grid min-w-0 gap-4 text-center">
        <p className="text-sm text-muted-foreground">{t('stepUp.hint')}</p>
        <TotpCodeFields disabled={verifying.value} digits={code.value} onChange={next => { code.value = next }} />
        {verifying.value && <LoadingState variant="inline" size="sm" label={t('common.verifying')} />}
      </div>
    </BaseDialog>
  ) : null
})

import LoadingState from '@/components/common/LoadingState'
import { LiquidBadge, LiquidButton, LiquidCard } from '@/components/liquid'
import { formatDateWithOptions } from '@/utils/datetime'
import { ref, onMounted } from '@/ui/state'
import { useI18n } from '@/i18n'
import { totpAPI } from '@/api'
import type { TotpStatus } from '@/types'
import TotpSetupModal from './TotpSetupModal'
import TotpDisableDialog from './TotpDisableDialog'

import { useProfileSignIn } from './useProfileSignIn'
import * as ui from '@/ui/view'

export default ui.view('ProfileTotpCard', [], [], [], (_ctx) => {
  const { t } = useI18n()
  const signInAgain = useProfileSignIn()

  const loading = ref(true)
  const status = ref<TotpStatus | null>(null)
  const showSetupModal = ref(false)
  const showDisableDialog = ref(false)

  const loadStatus = async () => {
    loading.value = true
    try {
      status.value = await totpAPI.getStatus()
    } catch {
      status.value = null
    } finally {
      loading.value = false
    }
  }

  const afterFactorChange = () => {
    showSetupModal.value = false
    showDisableDialog.value = false
    void signInAgain()
  }

  const formatDate = (timestamp: number) => {
    // Backend returns Unix timestamp in seconds, convert to milliseconds
    const date = new Date(timestamp * 1000)
    return formatDateWithOptions(
      date,
      {
        year: 'numeric',
        month: 'long',
        day: 'numeric',
        hour: '2-digit',
        minute: '2-digit',
      },
      undefined,
    )
  }

  onMounted(() => {
    loadStatus()
  })

  return () => (
    <LiquidCard glass={false} className="flex-row flex-wrap items-center justify-between gap-3 p-5">
      <div className="min-w-0 space-y-1.5">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-base font-semibold">{t('profile.totp.title')}</h2>
          {status.value && (
            <LiquidBadge size="sm" variant={status.value.enabled ? 'success' : 'secondary'}>
              {t(status.value.enabled ? 'profile.totp.enabled' : 'profile.totp.notEnabled')}
            </LiquidBadge>
          )}
        </div>
        <p className="text-sm text-muted-foreground">
          {status.value?.enabled && status.value.enabled_at
            ? t('profile.totp.enabledAt') + ' ' + formatDate(status.value.enabled_at)
            : t(!loading.value && !status.value ? 'profile.loadFailed' : 'profile.totp.description')}
        </p>
      </div>
      {!status.value && loading.value ? (
        <LoadingState variant="inline" />
      ) : !status.value ? (
        <LiquidButton variant="outline" onClick={loadStatus}>
          {t('common.retry')}
        </LiquidButton>
      ) : status.value.enabled ? (
        <LiquidButton variant="outline" disabled={loading.value} onClick={() => { showDisableDialog.value = true }}>
          {t('profile.totp.disable')}
        </LiquidButton>
      ) : (
        <LiquidButton variant="outline" disabled={loading.value} onClick={() => { showSetupModal.value = true }}>
          {t('profile.totp.enable')}
        </LiquidButton>
      )}
      {showSetupModal.value && <TotpSetupModal onClose={() => { showSetupModal.value = false }} onSuccess={afterFactorChange} />}
      {showDisableDialog.value && <TotpDisableDialog onClose={() => { showDisableDialog.value = false }} onSuccess={afterFactorChange} />}
    </LiquidCard>
  )
})

import { Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@asukacc/liquid-sc/dialog'
import { RadioGroup, RadioGroupItem } from '@asukacc/liquid-sc/radio-group'
import { Label } from '@asukacc/liquid-sc/label'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import { adminAPI } from '@/api/admin'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import type { Account } from '@/types'
import { ref } from '@/ui/state'
import * as ui from '@/ui/view'
import { dayjs } from '@/utils/datetime'
import { parseDateTimeLocalInput } from '@/utils/format'

export default ui.view('SubscriptionRenewalDialog', ['account'], ['onClose', 'onUpdated', 'onConflict'], [], ctx => {
  const { t } = useI18n()
  const app = useAppStore()
  const emit = ctx.events<{
    (event: 'close'): void
    (event: 'updated', account: Account): void
    (event: 'conflict'): void
  }>()
  const account = ctx.props.account as Account
  const previous = account.expires_at ?? 0
  const custom = ref(false)
  const date = ref('')
  const saving = ref(false)
  const base = () => Math.max(previous, dayjs().unix())
  const customDeadline = () => parseDateTimeLocalInput(date.value + 'T23:59:59')

  async function renew() {
    if (saving.value) return
    const until = customDeadline()
    if (custom.value && (!until || until <= base())) {
      app.showError(t('admin.accounts.renewInvalid'))
      return
    }
    saving.value = true
    try {
      const updated = await adminAPI.accounts.update(account.id, {
        subscription_renewal: custom.value && until ? { previous, until } : { previous, days: 30 },
      })
      app.showSuccess(t('admin.accounts.renewSaved'))
      emit('updated', updated)
      emit('close')
    } catch (error) {
      if ((error as { status?: number })?.status === 409) {
        app.showError(t('admin.accounts.renewConflict'))
        emit('close')
        emit('conflict')
      } else {
        app.showError(t('admin.accounts.renewFailed'))
      }
    } finally {
      saving.value = false
    }
  }

  return () => {
    const deadline = custom.value ? customDeadline() : base() + 30 * 86400
    return (
      <Dialog open onOpenChange={open => { if (!open && !saving.value) emit('close') }}>
        <DialogContent showCloseButton={!saving.value}>
          <DialogHeader>
            <DialogTitle>{t('admin.accounts.renewSubscription')}</DialogTitle>
            <DialogDescription className="break-words">
              {account.name} · {previous ? dayjs.unix(previous).format('YYYY-MM-DD HH:mm') : '—'}
            </DialogDescription>
          </DialogHeader>
          <DialogBody className="space-y-3 p-1">
            <RadioGroup
              aria-label={t('admin.accounts.renewSubscription')}
              value={custom.value ? 'custom' : 'month'}
              onValueChange={value => { custom.value = value === 'custom' }}
              disabled={saving.value}
            >
              <Label><RadioGroupItem value="month" />{t('admin.accounts.renewThirtyDays')}</Label>
              <Label><RadioGroupItem value="custom" />{t('admin.accounts.renewCustom')}</Label>
            </RadioGroup>
            {custom.value && (
              <LiquidInput type="date" aria-label={t('admin.accounts.expiresAt')}
                min={dayjs.unix(base() + 1).format('YYYY-MM-DD')} max="9999-12-31"
                disabled={saving.value} value={date.value} onChange={event => { date.value = event.currentTarget.value }} />
            )}
            {deadline && (
              <p aria-live="polite" className="text-sm text-muted-foreground">
                {deadline > base()
                  ? t('admin.accounts.renewUntil', { time: dayjs.unix(deadline).format('YYYY-MM-DD HH:mm:ss') })
                  : t('admin.accounts.renewInvalid')}
              </p>
            )}
          </DialogBody>
          <DialogFooter>
            <LiquidButton variant="outline" disabled={saving.value} onClick={() => emit('close')}>
              {t('common.cancel')}
            </LiquidButton>
            <LiquidButton loading={saving.value} disabled={!deadline || deadline <= base()} onClick={renew}>
              {t('common.confirm')}
            </LiquidButton>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    )
  }
})

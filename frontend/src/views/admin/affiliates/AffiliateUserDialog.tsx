import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { LiquidButton, LiquidInput, LiquidLabel } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import { affiliatesAPI, type AffiliateAdminEntry, type SimpleUser, type UpdateAffiliateUserRequest } from '@/api/admin/affiliates'
import { useAppStore } from '@/stores'
import { useI18n } from '@/i18n'
import { computed, onUnmounted, ref } from '@/ui/state'
import { extractApiErrorMessage } from '@/utils/apiError'
import { formatRuleAmount, validRuleAmount } from './AffiliateRules'
import * as ui from '@/ui/view'

export type EditTarget = { kind: 'add' } | { kind: 'edit'; entry: AffiliateAdminEntry } | { kind: 'batch'; ids: string[] }

export default ui.view('AffiliateUserDialog', ['target'], ['onClose', 'onSaved'], [], (ctx) => {
  const { target } = ctx.inputs<{ target: EditTarget }>()
  const emit = ctx.events<{ (e: 'close'): void; (e: 'saved'): void }>()
  const { t } = useI18n()
  const app = useAppStore()
  const label = (key: string) => t('admin.settings.features.affiliate.' + key)
  const editing = target.kind === 'edit' ? target.entry : null
  const code = ref(editing?.aff_code_custom ? editing.aff_code : '')
  const rate = ref(editing?.aff_rebate_rate_percent == null ? '' : formatRuleAmount(editing.aff_rebate_rate_percent))
  const selected = ref<SimpleUser | null>(null)
  const matches = ref<SimpleUser[]>([])
  const searching = ref(false)
  const saving = ref(false)
  const error = ref('')
  let searchId = 0
  onUnmounted(() => { ++searchId })

  const canSave = computed(() => {
    if (saving.value) return false
    if (target.kind === 'batch') return target.ids.length > 0
    if (target.kind === 'add' && !selected.value) return false
    return Boolean(code.value.trim() || rate.value.trim() || editing?.aff_rebate_rate_percent != null)
  })

  async function lookup(query: string) {
    const id = ++searchId
    matches.value = []
    searching.value = Boolean(query)
    error.value = ''
    if (!query) return
    try {
      const found = await affiliatesAPI.lookupUsers(query)
      if (id === searchId) matches.value = found
    } catch {
      if (id === searchId) error.value = label('modal.lookupFailed')
    } finally {
      if (id === searchId) searching.value = false
    }
  }

  async function submit() {
    if (!canSave.value) return
    const raw = rate.value.trim()
    const invite = code.value.trim().toUpperCase()
    // The custom rate column stores two decimals. Avoid rounding a positive rate down to zero.
    if (raw && (!validRuleAmount(raw, 'rate') || /\.\d{3}/.test(raw))) {
      error.value = label('modal.invalidRate')
      return
    }
    if (invite && !/^[A-Z0-9_-]{4,32}$/.test(invite)) {
      error.value = label('modal.codeInvalid')
      return
    }
    saving.value = true
    error.value = ''
    try {
      if (target.kind === 'batch') {
        await affiliatesAPI.batchSetRate({
          user_ids: target.ids,
          ...(raw ? { aff_rebate_rate_percent: Number(raw) } : { clear: true }),
        })
      } else {
        const userId = editing?.user_id ?? selected.value?.id
        if (!userId) return
        const change: UpdateAffiliateUserRequest = {}
        if (invite) change.aff_code = invite
        if (raw) change.aff_rebate_rate_percent = Number(raw)
        else if (editing?.aff_rebate_rate_percent != null) change.clear_rebate_rate = true
        await affiliatesAPI.updateUserSettings(userId, change)
      }
      app.showSuccess(t('common.saved'))
      emit('saved')
    } catch (reason) {
      error.value = extractApiErrorMessage(reason, label('saveError'), {
        AFFILIATE_CODE_INVALID: label('modal.codeInvalid'),
        AFFILIATE_CODE_TAKEN: label('modal.codeTaken'),
      })
    } finally {
      saving.value = false
    }
  }

  const close = () => { if (!saving.value) emit('close') }
  return () => (
    <BaseDialog show width="narrow" title={target.kind === 'batch'
      ? t('admin.settings.features.affiliate.batchModal.title', { count: target.ids.length })
      : label(editing ? 'modal.editTitle' : 'modal.addTitle')}
      onClose={close} slots={{
        default: () => (
          <form id="affiliate-edit" className="grid min-w-0 gap-4" onSubmit={event => { event.preventDefault(); void submit() }}>
            {target.kind !== 'batch' && (
              <>
                <div className="grid min-w-0 gap-1.5">
                  <LiquidLabel htmlFor="affiliate-user">{label('modal.userLabel')}</LiquidLabel>
                  {editing || selected.value ? (
                    <div className="flex min-w-0 items-center justify-between gap-2 rounded-lg bg-muted px-3 py-2 text-sm">
                      <span className="min-w-0 break-all">{editing?.email ?? selected.value?.email}</span>
                      {!editing && (
                        <LiquidButton type="button" variant="ghost" size="sm" disabled={saving.value}
                          onClick={() => { selected.value = null; matches.value = [] }}>
                          {label('modal.changeUser')}
                        </LiquidButton>
                      )}
                    </div>
                  ) : (
                    <Select id="affiliate-user" remote ariaLabel={label('modal.userLabel')} modelValue={null}
                      loading={searching.value} placeholder={label('modal.userPlaceholder')}
                      searchPlaceholder={label('modal.userPlaceholder')} emptyText={label('customUsers.noMatch')}
                      options={matches.value.map(user => ({
                        value: user.id, label: user.email, description: user.username,
                      }))} onSearch={lookup} onUpdateModelValue={(id: string) => {
                        selected.value = matches.value.find(user => user.id === id) ?? null
                      }} />
                  )}
                </div>
                <div className="grid min-w-0 gap-1.5">
                  <LiquidLabel htmlFor="affiliate-code">{label('modal.codeLabel')}</LiquidLabel>
                  <LiquidInput id="affiliate-code" autoComplete="off" maxLength={32} value={code.value}
                    disabled={saving.value} placeholder={label('modal.codePlaceholder')}
                    onChange={event => { code.value = event.currentTarget.value.toUpperCase(); error.value = '' }} />
                  <p className="text-xs leading-5 text-muted-foreground">{label('modal.codeHint')}</p>
                </div>
              </>
            )}
            <div className="grid min-w-0 gap-1.5">
              <LiquidLabel htmlFor="affiliate-special-rate">{label('modal.rateLabel')}</LiquidLabel>
              <InputGroup>
                <InputGroupInput id="affiliate-special-rate" type="text" inputMode="decimal" autoComplete="off"
                  value={rate.value} disabled={saving.value} placeholder={label('modal.ratePlaceholder')}
                  onChange={event => { rate.value = event.currentTarget.value; error.value = '' }} />
                <InputGroupAddon align="inline-end">%</InputGroupAddon>
              </InputGroup>
              <p className="text-xs leading-5 text-muted-foreground">
                {label(target.kind === 'batch' ? 'batchModal.clearHint' : 'modal.rateHint')}
              </p>
            </div>
            {error.value && <span role="alert" className="text-sm text-destructive">{error.value}</span>}
          </form>
        ),
        footer: () => (
          <>
            <LiquidButton type="button" variant="outline" disabled={saving.value} onClick={close}>{t('common.cancel')}</LiquidButton>
            <LiquidButton type="submit" form="affiliate-edit" disabled={!canSave.value}>
              {t(saving.value ? 'common.saving' : 'common.save')}
            </LiquidButton>
          </>
        ),
      }} />
  )
})

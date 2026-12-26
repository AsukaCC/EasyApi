import { InputGroup, InputGroupAddon, InputGroupInput } from '@asukacc/liquid-sc/input-group'
import { LiquidButton, LiquidCard, LiquidLabel } from '@/components/liquid'
import LoadingState from '@/components/common/LoadingState'
import Icon from '@/components/icons/Icon'
import TotpStepUpDialog from '@/components/auth/TotpStepUpDialog'
import { isStepUpBlocked, isStepUpCancelled, stepUpBlockReason, useStepUp } from '@/composables/useStepUp'
import { getSettings, updateSettings, type SystemSettings } from '@/api/admin/settings'
import { useAppStore, useAdminSettingsStore } from '@/stores'
import { useI18n } from '@/i18n'
import { computed, onMounted, reactive, ref } from '@/ui/state'
import { extractApiErrorMessage } from '@/utils/apiError'
import * as ui from '@/ui/view'

const fields = {
  inviterPoints: 'affiliate_inviter_binding_reward_points',
  inviteePoints: 'affiliate_invitee_binding_reward_points',
  rate: 'affiliate_rebate_rate',
  cap: 'affiliate_rebate_per_invitee_cap',
} as const
type Field = keyof typeof fields
const names = Object.keys(fields) as Field[]

export function formatRuleAmount(value: number) {
  return value.toLocaleString('en-US', { useGrouping: false, maximumFractionDigits: 8 })
}

export function validRuleAmount(value: string, field: Field) {
  if (!value.trim()) return false
  if (!/^(?:\d{1,12}(?:\.\d{0,8})?|\.\d{1,8})$/.test(value)) return false
  if (field === 'cap') return true
  const [whole, fraction] = value.split('.')
  const max = field === 'rate' ? 100 : 1_000_000_000
  return Number(whole) < max || (Number(whole) === max && !/[1-9]/.test(fraction ?? ''))
}

export default ui.view('AffiliateRules', [], [], [], () => {
  const { t } = useI18n()
  const label = (key: string) => t('admin.settings.features.affiliate.' + key)
  const app = useAppStore()
  const admin = useAdminSettingsStore()
  const stepUp = useStepUp()
  const draft = reactive({ inviterPoints: '', inviteePoints: '', rate: '', cap: '' })
  const initial = ref({ ...draft })
  const loading = ref(true)
  const failed = ref(false)
  const saving = ref(false)
  const invalid = ref<Field | null>(null)
  const dirty = computed(() => names.some(name => draft[name] !== initial.value[name]))

  function populate(data: SystemSettings) {
    for (const name of names) {
      const value = data[fields[name]]
      if (!Number.isFinite(value)) throw new Error(label('loadError'))
      draft[name] = formatRuleAmount(value)
    }
    initial.value = { ...draft }
    invalid.value = null
  }

  async function load() {
    loading.value = true
    failed.value = false
    try {
      populate(await getSettings({ force: true }))
    } catch {
      failed.value = true
    } finally {
      loading.value = false
    }
  }
  onMounted(() => void load())

  async function save() {
    if (saving.value || loading.value || failed.value || !dirty.value) return
    invalid.value = names.find(name => !validRuleAmount(draft[name], name)) ?? null
    if (invalid.value) {
      document.getElementById('affiliate-' + invalid.value)?.focus()
      return
    }
    const changes = Object.fromEntries(names.filter(name => draft[name] !== initial.value[name])
      .map(name => [fields[name], Number(draft[name])]))
    saving.value = true
    try {
      const updated = await stepUp.run(() => updateSettings(changes))
      populate(updated)
      app.showSuccess(t('admin.settings.settingsSaved'))
      await Promise.allSettled([app.fetchPublicSettings(true), admin.fetch(true)])
    } catch (error) {
      if (isStepUpCancelled(error)) return
      if (isStepUpBlocked(error)) {
        app.showError(t(stepUpBlockReason(error) === 'STEP_UP_ADMIN_API_KEY_FORBIDDEN'
          ? 'stepUp.adminApiKeyForbidden' : 'stepUp.notEnabled'))
        return
      }
      app.showError(extractApiErrorMessage(error, label('saveError')))
    } finally {
      saving.value = false
    }
  }

  function amountField(name: Field) {
    const id = 'affiliate-' + name
    const error = invalid.value === name
    return (
      <div className="row-span-3 grid min-w-0 grid-rows-subgrid">
        <LiquidLabel htmlFor={id} className="flex items-end pb-1.5 text-sm leading-5">
          {label(name)}
        </LiquidLabel>
        <InputGroup>
          <InputGroupInput id={id} type="text" inputMode="decimal" className="tabular-nums"
            value={draft[name]} disabled={saving.value} autoComplete="off" aria-invalid={error}
            aria-describedby={error ? id + '-error' : undefined}
            onChange={event => {
              draft[name] = event.currentTarget.value.trim()
              if (invalid.value === name) invalid.value = null
            }} />
          <InputGroupAddon align="inline-end" className="text-xs text-muted-foreground">
            {name === 'rate' ? '%' : label('points')}
          </InputGroupAddon>
        </InputGroup>
        {error && (
          <span role="alert" id={id + '-error'} className="pt-1.5 text-xs text-destructive">
            {label(name === 'rate' ? 'invalidRate' : name === 'cap' ? 'invalidCap' : 'invalidPoints')}
          </span>
        )}
      </div>
    )
  }

  return () => (
    <>
      <LiquidCard glass={false} className="shrink-0 gap-0 overflow-hidden p-0">
        {loading.value ? <LoadingState variant="section" /> : failed.value ? (
          <div role="alert" className="flex items-center justify-center gap-3 p-5 text-sm text-destructive">
            {label('loadError')}
            <LiquidButton variant="outline" type="button" onClick={load}>{t('common.retry')}</LiquidButton>
          </div>
        ) : (
          <form onSubmit={event => { event.preventDefault(); void save() }}>
            <div className="grid min-w-0 gap-4 p-4 sm:p-5 xl:grid-cols-2 xl:gap-6">
              <section className="grid min-w-0 content-start gap-3" aria-labelledby="affiliate-binding">
                <h2 id="affiliate-binding" className="flex items-center gap-2 text-base font-semibold">
                  <Icon name="gift" size="md" className="text-primary" />{label('bindingTitle')}
                </h2>
                <div className="grid min-w-0 grid-cols-2 gap-x-3">
                  {amountField('inviterPoints')}
                  {amountField('inviteePoints')}
                </div>
                <p className="text-xs leading-5 text-muted-foreground">{label('bindingHint')}</p>
              </section>
              <section className="grid min-w-0 content-start gap-3 border-t border-border pt-4 xl:border-t-0 xl:border-l xl:pt-0 xl:pl-6"
                aria-labelledby="affiliate-rebate">
                <h2 id="affiliate-rebate" className="flex flex-wrap items-center gap-2 text-base font-semibold">
                  <Icon name="creditCard" size="md" className="text-primary" />{label('rebateTitle')}
                </h2>
                <div className="grid min-w-0 grid-cols-2 gap-x-3">
                  {amountField('rate')}
                  {amountField('cap')}
                </div>
                <p className="text-xs leading-5 text-muted-foreground">{label('rebateHint')}</p>
              </section>
            </div>
            <div className="flex items-center justify-between gap-2 border-t border-border bg-muted/30 px-4 py-3 sm:px-5">
              <span className="inline-flex min-w-0 items-center gap-1.5 text-pretty text-xs leading-5 text-muted-foreground">
                <Icon name="clock" size="sm" className="shrink-0" />{label('freeze')}
              </span>
              <LiquidButton type="submit" className="ml-auto shrink-0" disabled={!dirty.value || saving.value}>
                {saving.value ? t('common.saving') : t('admin.settings.saveSettings')}
              </LiquidButton>
            </div>
          </form>
        )}
      </LiquidCard>
      <TotpStepUpDialog controller={stepUp} />
    </>
  )
})

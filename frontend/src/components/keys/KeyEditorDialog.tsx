import { useId, type ComponentProps, type ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import { LiquidButton, LiquidInput, LiquidLabel, LiquidSwitch, LiquidTextarea } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import DateTimePicker from '@/components/common/DateTimePicker'
import GroupOptionItem from '@/components/common/GroupOptionItem'
import LoadingButtonContent from '@/components/common/LoadingButtonContent'
import Select from '@/components/common/Select'
import Icon from '@/components/icons/Icon'
import { useI18n } from '@/i18n'
import type { ApiKey, Group } from '@/types'
import { formatDateTime, formatPointAmount, formatPoints } from '@/utils/format'

export function newKeyDraft() {
  return {
    name: '',
    group_id: '',
    status: 'active' as 'active' | 'inactive',
    use_custom_key: false,
    custom_key: '',
    enable_ip_restriction: false,
    ip_whitelist: '',
    ip_blacklist: '',
    quota: null as number | null,
    enable_rate_limit: false,
    rate_limit_5h: null as number | null,
    rate_limit_1d: null as number | null,
    rate_limit_7d: null as number | null,
    enable_expiration: false,
    expiration_preset: 'custom' as '7' | '30' | '90' | 'custom',
    expiration_date: '',
  }
}

interface Props {
  show: boolean
  editing: ApiKey | null
  form: ReturnType<typeof newKeyDraft>
  groups: Group[]
  rates: Record<string, number>
  customKeyError: string
  saving: boolean
  onClose: () => void
  onSubmit: () => Promise<void>
  onResetQuota: () => void
  onResetRates: () => void
  onPreset: (days: number) => void
}

const limits = [
  ['rate_limit_5h', 'usage_5h', 'keys.rateLimit5h'],
  ['rate_limit_1d', 'usage_1d', 'keys.rateLimit1d'],
  ['rate_limit_7d', 'usage_7d', 'keys.rateLimit7d'],
] as const

const pair = 'grid min-w-0 gap-3 sm:grid-cols-2'
const field = 'grid min-w-0 content-start gap-1.5'
const hint = 'text-xs leading-relaxed text-muted-foreground'

function Option({ label, icon, checked, onChange, children }: {
  label: string
  icon: ComponentProps<typeof Icon>['name']
  checked: boolean
  onChange: (checked: boolean) => void
  children: ReactNode
}) {
  const id = useId()
  return (
    <div className="min-w-0">
      <LiquidLabel htmlFor={id} className="flex min-h-11 w-full cursor-pointer items-center justify-between gap-4 px-3">
        <span className="inline-flex min-w-0 items-center gap-2.5">
          <Icon name={icon} size="sm" className="shrink-0 text-muted-foreground" />
          {label}
        </span>
        <LiquidSwitch id={id} checked={checked} onCheckedChange={onChange} className="shrink-0" aria-label={label} />
      </LiquidLabel>
      {checked && <div className="grid min-w-0 gap-2 px-3 pb-3">{children}</div>}
    </div>
  )
}

function PointsInput({ id, value, onChange, placeholder = '0' }: {
  id: string
  value: number | null
  onChange: (value: number | null) => void
  placeholder?: string
}) {
  return (
    <LiquidInput id={id} type="number" step="0.01" min="0" placeholder={placeholder} value={value ?? ''}
      className="min-w-0 tabular-nums" onChange={event => {
        const input = event.currentTarget
        onChange(input.value === '' ? null : input.valueAsNumber)
      }} />
  )
}

function RateUsage({ used, limit }: { used: number; limit: number }) {
  const percent = Math.min(100, Math.max(0, 100 * used / limit))
  const tone = percent >= 100 ? 'text-destructive' : percent >= 80 ? 'text-warning' : 'text-primary'
  return (
    <div className={`grid gap-1 text-xs tabular-nums ${tone}`}>
      <span>{formatPointAmount(used)} / {formatPoints(limit)}</span>
      <div aria-hidden className="h-1 overflow-hidden rounded-full bg-muted">
        <div className="h-full rounded-full bg-current" style={{ width: percent + '%' }} />
      </div>
    </div>
  )
}

export default observer(function KeyEditorDialog({
  show, editing, form, groups, rates, saving, customKeyError, onClose, onSubmit, onResetQuota, onResetRates, onPreset,
}: Props) {
  const { t } = useI18n()
  const groupOptions = groups.map(group => ({ value: group.id, label: group.name, description: group.description, group }))
  const noGroups = !groups.length && !form.group_id
  const statusOptions = [
    { value: 'active', label: t('common.active') },
    { value: 'inactive', label: t('common.inactive') },
  ]
  return (
    <BaseDialog show={show} width="wide" title={t(editing ? 'keys.editKey' : 'keys.createKey')}
      onClose={onClose} slots={{
        footer: () => (
          <div className="flex flex-wrap items-center justify-end gap-2">
            <LiquidButton variant="outline" type="button" onClick={onClose}>{t('common.cancel')}</LiquidButton>
            <LiquidButton form="key-form" type="submit" disabled={saving || noGroups} aria-busy={saving} data-tour="key-form-submit">
              <LoadingButtonContent loading={saving} loadingText={t('keys.saving')}>
                {t(editing ? 'common.update' : 'common.create')}
              </LoadingButtonContent>
            </LiquidButton>
          </div>
        ),
      }}>
      <form id="key-form" className="grid min-w-0 grid-cols-1 gap-4" onSubmit={event => {
        event.preventDefault()
        if (!saving && !noGroups) void onSubmit()
      }}>
        <div className={pair}>
          <div className={field}>
            <LiquidLabel htmlFor="key-name">{t('keys.nameLabel')}</LiquidLabel>
            <LiquidInput id="key-name" required value={form.name} placeholder={t('keys.namePlaceholder')}
              data-tour="key-form-name" onChange={event => { form.name = event.currentTarget.value }} />
          </div>
          <div className={field} data-tour="key-form-group">
            <LiquidLabel htmlFor="key-group">{t('keys.groupLabel')}</LiquidLabel>
            <Select id="key-group" ariaLabel={t('keys.groupLabel')} modelValue={form.group_id}
              disabled={noGroups} options={groupOptions}
              placeholder={t(noGroups ? 'keys.noAvailableGroups' : 'keys.selectGroup')}
              onUpdateModelValue={(value: unknown) => { if (typeof value === 'string') form.group_id = value }}
              slots={{
                option: ({ option: { group }, selected }: { option: { group: Group }; selected: boolean }) => (
                  <GroupOptionItem name={group.name} description={group.description} platform={group.platform}
                    subscriptionType={group.subscription_type} rateMultiplier={group.rate_multiplier}
                    userRateMultiplier={rates[group.id] ?? null} effectiveRateMultiplier={group.effective_rate_multiplier}
                    peakRateEnabled={group.peak_rate_enabled} peakStart={group.peak_start} peakEnd={group.peak_end}
                    peakRateMultiplier={group.peak_rate_multiplier} selected={selected} showCheckmark={false} />
                ),
              }} />
          </div>
          <div className={editing ? field : field + ' sm:col-span-2'}>
            <div className="flex flex-wrap items-center justify-between gap-1">
              <LiquidLabel htmlFor="key-quota">{t('keys.quotaAmount')}</LiquidLabel>
              <span className={hint}>{t('keys.unlimitedHint')}</span>
            </div>
            <PointsInput id="key-quota" value={form.quota} onChange={value => { form.quota = value }} />
            {editing && editing.quota > 0 && (
              <div className="flex flex-wrap items-center justify-between gap-1 text-xs tabular-nums">
                <span>{t('keys.quotaUsed')} {formatPointAmount(editing.quota_used)} / {formatPoints(editing.quota)}</span>
                <LiquidButton type="button" variant="ghost" size="sm" title={t('keys.resetQuotaUsed')} onClick={onResetQuota}>
                  {t('keys.reset')}
                </LiquidButton>
              </div>
            )}
          </div>
          {editing ? (
            <div className={field}>
              <LiquidLabel htmlFor="key-status">{t('keys.statusLabel')}</LiquidLabel>
              <Select id="key-status" ariaLabel={t('keys.statusLabel')} modelValue={form.status} options={statusOptions}
                onUpdateModelValue={(value: unknown) => {
                  if (value === 'active' || value === 'inactive') form.status = value
                }} />
            </div>
          ) : null}
        </div>
        <div className="min-w-0 divide-y divide-border rounded-xl border border-border bg-muted/25">
          {!editing && (
            <Option label={t('keys.customKeyLabel')} icon="key" checked={form.use_custom_key}
              onChange={checked => { form.use_custom_key = checked }}>
              <LiquidInput type="password" autoComplete="new-password" aria-label={t('keys.customKeyLabel')}
                aria-invalid={Boolean(customKeyError)} aria-describedby="custom-key-hint" value={form.custom_key}
                placeholder={t('keys.customKeyPlaceholder')} onChange={event => { form.custom_key = event.currentTarget.value }} />
              <p id="custom-key-hint" className={customKeyError ? 'text-xs text-destructive' : hint}>
                {customKeyError || t('keys.customKeyHint')}
              </p>
            </Option>
          )}
          <Option label={t('keys.ipRestriction')} icon="shield" checked={form.enable_ip_restriction}
            onChange={checked => { form.enable_ip_restriction = checked }}>
            <div className={pair}>
              {([['ip_whitelist', 'ipWhitelist'], ['ip_blacklist', 'ipBlacklist']] as const).map(([key, label]) => (
                <div key={key} className={field}>
                  <LiquidLabel htmlFor={key}>{t('keys.' + label)}</LiquidLabel>
                  <LiquidTextarea id={key} rows={2} value={form[key]} className="min-h-16 resize-y font-mono"
                    placeholder={t('keys.' + label + 'Placeholder')}
                    onChange={event => { form[key] = event.currentTarget.value }} />
                </div>
              ))}
            </div>
            <p className={hint}>{t('keys.ipListHint')}</p>
          </Option>
          <Option label={t('keys.rateLimitSection')} icon="bolt" checked={form.enable_rate_limit}
            onChange={checked => { form.enable_rate_limit = checked }}>
            <div className="grid min-w-0 gap-3 sm:grid-cols-3">
              {limits.map(([key, used, label]) => (
                <div key={key} className={field}>
                  <LiquidLabel htmlFor={key}>{t(label)}</LiquidLabel>
                  <PointsInput id={key} value={form[key]} onChange={value => { form[key] = value }} />
                  {editing && editing[key] > 0 && <RateUsage limit={editing[key]} used={editing[used]} />}
                </div>
              ))}
            </div>
            <div className="flex flex-wrap items-center justify-between gap-1">
              <span className={hint}>{t('keys.unlimitedHint')}</span>
              {editing && limits.some(([key]) => editing[key] > 0) && (
                <LiquidButton variant="outline" size="sm" type="button" onClick={onResetRates}>
                  {t('keys.resetRateLimitUsage')}
                </LiquidButton>
              )}
            </div>
          </Option>
          <Option label={t('keys.expiration')} icon="clock" checked={form.enable_expiration}
            onChange={checked => { form.enable_expiration = checked }}>
            <div className="flex flex-wrap items-center gap-1.5">
              {(['7', '30', '90'] as const).map(days => (
                <LiquidButton type="button" key={days} size="sm" aria-pressed={form.expiration_preset === days}
                  variant={form.expiration_preset === days ? 'default' : 'outline'} onClick={() => onPreset(Number(days))}>
                  {t(editing ? 'keys.extendDays' : 'keys.expiresInDays', { days })}
                </LiquidButton>
              ))}
              <LiquidButton type="button" size="sm" aria-pressed={form.expiration_preset === 'custom'}
                variant={form.expiration_preset === 'custom' ? 'default' : 'outline'}
                onClick={() => { form.expiration_preset = 'custom' }}>
                {t('keys.customDate')}
              </LiquidButton>
            </div>
            <DateTimePicker type="datetime-local" aria-label={t('keys.expirationDate')}
              modelValue={form.expiration_date} onUpdateModelValue={(value: string) => {
                form.expiration_date = value
                form.expiration_preset = 'custom'
              }} />
            {editing?.expires_at && (
              <span className={hint}>{t('keys.currentExpiration')} {formatDateTime(editing.expires_at)}</span>
            )}
          </Option>
        </div>
      </form>
    </BaseDialog>
  )
})

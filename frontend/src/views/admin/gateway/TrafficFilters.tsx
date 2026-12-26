import { useState } from 'react'
import { observer } from 'mobx-react-lite'
import { useI18n } from '@/i18n'
import { adminAPI } from '@/api'
import { useSample } from './useTraffic'
import { queryModes, ranges, validPeriod, type Filters } from './traffic'
import { LiquidButton } from '@/components/liquid'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import DateTimePicker from '@/components/common/DateTimePicker'
import Icon from '@/components/icons/Icon'
import { formatDateValue } from '@/utils/datetime'

interface Props {
  runtime?: boolean
  filters: Filters
  onChange: (filters: Filters) => void
  onRequests?: () => void
  onErrors?: () => void
}

export default observer(function TrafficFilters({ runtime, filters, onChange, onRequests, onErrors }: Props) {
  const { t } = useI18n()
  const [advanced, setAdvanced] = useState(false)
  const [period, setPeriod] = useState<{ start: string, end: string } | null>(null)
  const [retry, setRetry] = useState(0)
  const groups = useSample('openai', retry, () => adminAPI.groups.getAll('openai'))
  const groupOptions = [
    { value: '', label: t('gatewayTraffic.allGroups') },
    ...(groups.value ?? []).map(group => ({ value: group.id, label: group.name })),
  ]
  const rangeLabel = t('admin.ops.timeRange.custom')
  const custom = filters.timeRange === 'custom'
  const openPeriod = () => {
    setPeriod({
      start: formatDateValue(filters.start ?? new Date(Date.now() - 1800000).toISOString(), 'YYYY-MM-DDTHH:mm'),
      end: formatDateValue(filters.end ?? new Date().toISOString(), 'YYYY-MM-DDTHH:mm'),
    })
  }
  const changeRange = (next: unknown) => {
    if (next === 'custom') return openPeriod()
    const timeRange = ranges.find(r => r === next)
    if (timeRange) onChange({ ...filters, timeRange, start: undefined, end: undefined })
  }
  const apply = () => {
    if (!period || !validPeriod(period.start, period.end)) return
    onChange({ ...filters, timeRange: 'custom',
      start: new Date(period.start).toISOString(), end: new Date(period.end).toISOString() })
    setPeriod(null)
  }

  const actions = <>
    {onRequests && <LiquidButton variant="outline" size="sm" className={runtime ? 'runtime-range' : undefined} onClick={onRequests}>
      {runtime && <Icon name="document" size="sm" />}
      {t('gatewayTraffic.rangeRequests')}
    </LiquidButton>}
    {onErrors && <LiquidButton variant="outline" size="sm" className={runtime ? 'runtime-range' : undefined} onClick={onErrors}>
      {runtime && <Icon name="exclamationCircle" size="sm" />}
      {t('gatewayTraffic.rangeErrors')}
    </LiquidButton>}
  </>

  return (
    <section aria-label={t('gatewayTraffic.history')} className={runtime ? 'runtime-filters grid min-w-0 basis-full gap-2 border-t border-border px-1 pt-2.5' : 'grid gap-2'}>
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        {!runtime && <h2 className="mr-auto text-sm font-semibold">{t('gatewayTraffic.history')}</h2>}
        {!runtime && actions}
        <div className={runtime ? 'runtime-filters__select' : 'grid min-w-0 basis-full grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto] items-center gap-2 xl:basis-auto xl:grid-cols-[12rem_10rem_auto]'}>
          <Select modelValue={filters.groupId} options={groupOptions} ariaLabel={t('gatewayTraffic.group')}
            onUpdateModelValue={(v: unknown) => onChange({ ...filters, groupId: String(v ?? '') })} />
          <Select modelValue={filters.timeRange} ariaLabel={t('gatewayTraffic.range')}
            options={[...ranges, 'custom'].map(value => ({ value, label: t('admin.ops.timeRange.' + value) }))}
            onUpdateModelValue={changeRange} />
          <LiquidButton type="button" size="icon-sm" variant={advanced || filters.platform || filters.mode !== 'auto' ? 'secondary' : 'outline'}
            aria-label={t('gatewayTraffic.filters')} title={t('gatewayTraffic.filters')} aria-expanded={advanced}
            onClick={() => setAdvanced(!advanced)}>
            <Icon name="filter" size="sm" />
          </LiquidButton>
        </div>
        {runtime && <div className="runtime-filters__actions">{actions}</div>}
      </div>
      {custom && <LiquidButton variant="outline" size="sm" className="justify-self-start tabular-nums" onClick={openPeriod}>
        <Icon name="calendar" size="sm" />
        {formatDateValue(filters.start, 'MM-DD HH:mm')} – {formatDateValue(filters.end, 'MM-DD HH:mm')}
      </LiquidButton>}
      {groups.failed && <div role="alert" className="flex items-center gap-2 text-sm text-destructive">
        {t('gatewayTraffic.groupsFailed')}
        <LiquidButton variant="ghost" size="sm" onClick={() => setRetry(v => v + 1)}>{t('common.tryAgain')}</LiquidButton>
      </div>}
      {advanced && <div className={runtime ? 'grid w-full max-w-[25rem] grid-cols-2 gap-2' : 'grid grid-cols-2 gap-2 xl:ml-auto xl:w-[25rem]'}>
        <Select modelValue={filters.platform} ariaLabel={t('gatewayTraffic.platform')}
          options={[{ value: '', label: t('gatewayTraffic.allPlatforms') }, { value: 'openai', label: 'OpenAI' }]}
          onUpdateModelValue={(v: unknown) => onChange({ ...filters, platform: v === 'openai' ? 'openai' : '' })} />
        <Select modelValue={filters.mode} ariaLabel={t('gatewayTraffic.mode')}
          options={queryModes.map(value => ({ value, label: t('admin.ops.queryMode.' + value) }))}
          onUpdateModelValue={(v: unknown) => onChange({ ...filters, mode: queryModes.find(m => m === v) ?? 'auto' })} />
      </div>}
      {period && <BaseDialog show title={rangeLabel} width="narrow" onClose={() => setPeriod(null)} slots={{
        footer: () => <>
          <LiquidButton variant="outline" onClick={() => setPeriod(null)}>{t('common.cancel')}</LiquidButton>
          <LiquidButton disabled={!validPeriod(period.start, period.end)} onClick={apply}>{t('common.confirm')}</LiquidButton>
        </>,
      }}>
        <div className="grid gap-4">
          {(['start', 'end'] as const).map(key => <div key={key} className="grid gap-1.5">
            <span className="text-sm font-medium">{t('admin.ops.customTimeRange.' + key + 'Time')}</span>
            <DateTimePicker type="datetime-local" modelValue={period[key]}
              aria-label={t('admin.ops.customTimeRange.' + key + 'Time')}
              onUpdateModelValue={(value: string) => setPeriod(prev => prev && ({ ...prev, [key]: value }))} />
          </div>)}
          {!validPeriod(period.start, period.end) &&
            <p role="alert" className="text-sm text-destructive">{t('gatewayTraffic.invalidPeriod')}</p>}
        </div>
      </BaseDialog>}
    </section>
  )
})

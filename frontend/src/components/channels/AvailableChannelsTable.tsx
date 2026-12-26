import LoadingState from '@/components/common/LoadingState'
import { observer } from 'mobx-react-lite'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@asukacc/liquid-sc/table'
import { LiquidBadge } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import PlatformIcon from '@/components/common/PlatformIcon'
import GroupBadge from '@/components/common/GroupBadge'
import type { UserAvailableChannel, UserChannelPlatformSection } from '@/api/channels'
import type { GroupPlatform, SubscriptionType } from '@/types'
import { useAppStore } from '@/stores/app'
import { hasPeakRate, formatPeakRateWindow, serverTimezoneLabel } from '@/utils/peak-rate'
import SupportedModelChip from './SupportedModelChip'
import ChannelTags from './ChannelTags'

interface Props {
  isVisible?: (key: string) => boolean
  columns: { name: string; description: string; platform: string; groups: string; supportedModels: string }
  rows: UserAvailableChannel[]
  loading: boolean
  pricingKeyPrefix: string
  noPricingLabel: string
  noModelsLabel: string
  emptyLabel: string
  userGroupRates: Record<string, number>
}

function Platform({ name }: { name: string }) {
  return (
    <LiquidBadge variant="outline" size="sm"
      className="h-6 max-w-full rounded-md border-(--color-success-border) bg-(--color-success-subtle) px-2 text-(--color-text-success) uppercase">
      <PlatformIcon platform={name as GroupPlatform} size="xs" />{name}
    </LiquidBadge>
  )
}

function ChannelState({ loading, emptyLabel }: Pick<Props, 'loading' | 'emptyLabel'>) {
  if (loading) return <LoadingState variant="section" />
  return (
    <div role="status" className="flex flex-col items-center justify-center gap-2 py-10 text-sm text-muted-foreground">
      <Icon name="inbox" size="lg" />{emptyLabel}
    </div>
  )
}

export default observer(function AvailableChannelsTable({
  columns, isVisible = () => true, rows, loading, pricingKeyPrefix, noModelsLabel, noPricingLabel, emptyLabel, userGroupRates,
}: Props) {
  const { t } = useI18n()
  const zone = serverTimezoneLabel(useAppStore().cachedPublicSettings?.server_utc_offset)

  function groups(channel: string, section: UserChannelPlatformSection) {
    const items = [true, false].flatMap(exclusive =>
      section.groups.filter(group => Boolean(group.is_exclusive) === exclusive).flatMap((group, index) => {
        const peak = hasPeakRate(group) ? formatPeakRateWindow(group, zone) : ''
        const access = exclusive ? 'exclusive' : 'public'
        const badge = (
          <div key={group.id} title={group.name} className="flex max-w-full min-w-0 items-center gap-1.5 whitespace-nowrap">
            {index === 0 && (
              <span title={t(`availableChannels.${access}Tooltip`)}
                className={`inline-flex shrink-0 items-center gap-1 text-xs ${exclusive ? 'text-violet-600 dark:text-violet-300' : 'text-muted-foreground'}`}>
                <Icon name={exclusive ? 'shield' : 'globe'} size="xs" />{t(`availableChannels.${access}`)}
              </span>
            )}
            <span className="min-w-0 [&>span]:max-w-full [&>span>span:first-of-type]:truncate">
              <GroupBadge name={group.name} platform={group.platform as GroupPlatform}
                subscriptionType={(group.subscription_type || 'standard') as SubscriptionType}
                rateMultiplier={group.rate_multiplier} userRateMultiplier={userGroupRates[group.id] ?? null}
                alwaysShowRate />
            </span>
          </div>
        )
        if (!peak) return [badge]
        return [badge, (
          <span key={`peak-${group.id}`} title={t('common.peakRateTooltip', { window: peak }) + t('common.peakRateImageNote')}
            className="inline-flex max-w-full items-center gap-1 text-xs text-muted-foreground tabular-nums">
            <Icon name="clock" size="xs" /><span className="truncate">{peak}</span>
          </span>
        )]
      }),
    )
    return <ChannelTags channel={channel} kind="groups" label={columns.groups} items={items} empty="—" />
  }

  function models(channel: string, section: UserChannelPlatformSection) {
    const items = section.supported_models.map(model => (
      <SupportedModelChip key={model.name} model={model} platformHint={section.platform}
        pricingKeyPrefix={pricingKeyPrefix} noPricingLabel={noPricingLabel} showPlatform={false} />
    ))
    return <ChannelTags channel={channel} kind="models" label={columns.supportedModels} items={items} empty={noModelsLabel} />
  }

  const empty = rows.length === 0
  return (
    <>
      <Table data-testid="desktop-channels" glass={false} containerClassName="table-wrapper hidden lg:block"
        className="table-fixed bg-card text-sm [&_th]:text-muted-foreground [&_tr]:border-border">
        <TableHeader>
          <TableRow className="text-xs">
            <TableHead className="w-[17%]">{columns.name}</TableHead>
            {isVisible('description') && <TableHead className="w-[16%]">{columns.description}</TableHead>}
            {isVisible('platform') && <TableHead className="w-[12%]">{columns.platform}</TableHead>}
            {isVisible('groups') && <TableHead className="w-1/4">{columns.groups}</TableHead>}
            {isVisible('supportedModels') && <TableHead>{columns.supportedModels}</TableHead>}
          </TableRow>
        </TableHeader>
        <TableBody>
          {empty ? (
            <TableRow><TableCell colSpan={Object.keys(columns).filter(isVisible).length}><ChannelState loading={loading} emptyLabel={emptyLabel} /></TableCell></TableRow>
          ) : rows.flatMap(channel => channel.platforms.map((section, index) => (
            <TableRow key={`${channel.name}-${section.platform}`} className="h-18">
              {index === 0 && <>
                <TableCell rowSpan={channel.platforms.length} className="font-semibold whitespace-normal">
                  <div className="line-clamp-2 wrap-anywhere" title={channel.name}>{channel.name}</div>
                </TableCell>
                {isVisible('description') && <TableCell rowSpan={channel.platforms.length} className="text-xs whitespace-normal text-muted-foreground">
                  <div className="line-clamp-2 wrap-anywhere" title={channel.description}>{channel.description || '—'}</div>
                </TableCell>}
              </>}
              {isVisible('platform') && <TableCell><Platform name={section.platform} /></TableCell>}
              {isVisible('groups') && <TableCell>{groups(channel.name, section)}</TableCell>}
              {isVisible('supportedModels') && <TableCell>{models(channel.name, section)}</TableCell>}
            </TableRow>
          )))}
        </TableBody>
      </Table>
      <div data-testid="mobile-channels" className="overflow-x-hidden bg-card lg:hidden">
        {empty ? (
          <div data-testid={loading ? 'mobile-loading' : 'mobile-empty'}>
            <ChannelState loading={loading} emptyLabel={emptyLabel} />
          </div>
        ) : rows.map(channel => (
          <section key={channel.name} className="space-y-3 border-b border-border px-2 py-4 last:border-transparent">
            <div className="flex items-start justify-between gap-2">
              <div className="min-w-0">
                <h3 className="truncate text-sm font-semibold" title={channel.name}>{channel.name}</h3>
                {isVisible('description') && <p className="mt-1 truncate text-xs text-muted-foreground" title={channel.description}>{channel.description || '—'}</p>}
              </div>
              {isVisible('platform') && channel.platforms.length === 1 && <Platform name={channel.platforms[0].platform} />}
            </div>
            {channel.platforms.map(section => (
              <dl key={section.platform} className="space-y-3">
                {isVisible('platform') && channel.platforms.length > 1 && (
                  <div><dt className="sr-only">{columns.platform}</dt><dd><Platform name={section.platform} /></dd></div>
                )}
                {isVisible('groups') && <div>
                  <dt className="mb-1.5 text-xs text-muted-foreground">{columns.groups}</dt>
                  <dd>{groups(channel.name, section)}</dd>
                </div>}
                {isVisible('supportedModels') && <div>
                  <dt className="mb-1.5 text-xs text-muted-foreground">{columns.supportedModels}</dt>
                  <dd>{models(channel.name, section)}</dd>
                </div>}
              </dl>
            ))}
          </section>
        ))}
      </div>
    </>
  )
})

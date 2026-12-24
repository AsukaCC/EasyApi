import { useState } from 'react'
import { Popover, PopoverContent, PopoverTitle, PopoverTrigger } from '@asukacc/liquid-sc/popover'
import { LiquidBadge, LiquidButton } from '@/components/liquid'
import PlatformIcon from '@/components/common/PlatformIcon'
import { useI18n } from '@/i18n'
import { formatScaled } from '@/utils/pricing'
import { BILLING_MODE_IMAGE, BILLING_MODE_PER_REQUEST, BILLING_MODE_TOKEN } from '@/constants/channel'
import type { UserSupportedModel, UserSupportedModelPricing } from '@/api/channels'
import type { GroupPlatform } from '@/types'
import PricingRow from './PricingRow'

interface Props {
  model: UserSupportedModel
  pricingKeyPrefix?: string
  noPricingLabel?: string
  platformHint?: string
  showPlatform?: boolean
}

const perMillion = 1_000_000

function ModelPricing({ pricing, prefix }: { pricing: UserSupportedModelPricing; prefix: string }) {
  const { t } = useI18n()
  const label = (key: string) => t(`${prefix}.${key}`)
  const mode = pricing.billing_mode
  const token = mode === BILLING_MODE_TOKEN
  const image = mode === BILLING_MODE_IMAGE
  const request = mode === BILLING_MODE_PER_REQUEST
  const price = (key: string, value: number | null) => (
    <PricingRow label={label(key)} value={value} unit={label(token ? 'unitPerMillion' : 'unitPerRequest')}
      scale={token ? perMillion : 1} />
  )

  return (
    <dl className="space-y-2">
      <div className="flex items-baseline justify-between gap-3">
        <dt className="text-muted-foreground">{label('billingMode')}</dt>
        <dd>{token ? label('billingModeToken') : request ? label('billingModePerRequest') : image ? label('billingModeImage') : '—'}</dd>
      </div>
      {token && <>
        {price('inputPrice', pricing.input_price)}
        {price('outputPrice', pricing.output_price)}
        {price('cacheWrite5mPrice', pricing.cache_write_price)}
        {pricing.cache_write_1h_price != null && price('cacheWrite1hPrice', pricing.cache_write_1h_price)}
        {pricing.cache_write_12h_price != null && price('cacheWrite12hPrice', pricing.cache_write_12h_price)}
        {price('cacheReadPrice', pricing.cache_read_price)}
        {(pricing.image_input_price ?? 0) > 0 && price('imageInputPrice', pricing.image_input_price)}
        {(pricing.image_cache_read_price ?? 0) > 0 && price('imageCacheReadPrice', pricing.image_cache_read_price ?? null)}
        {(pricing.image_output_price ?? 0) > 0 && price('imageOutputPrice', pricing.image_output_price)}
      </>}
      {request && pricing.per_request_price != null && price('perRequestPrice', pricing.per_request_price)}
      {image && pricing.image_output_price != null && price('imageOutputPrice', pricing.image_output_price)}
      {!!pricing.intervals?.length && (
        <div className="space-y-1.5 border-t border-border pt-2">
          <dt className="font-medium">{label('intervals')}</dt>
          {pricing.intervals.map((tier, index) => (
            <dd className="flex justify-between gap-3 tabular-nums wrap-anywhere" key={index}>
              <span className="text-muted-foreground">{tier.tier_label || `(${tier.min_tokens}, ${tier.max_tokens ?? '∞'}]`}</span>
              <span className="text-right font-mono">
                {request || image ? formatScaled(tier.per_request_price, 1)
                  : `${formatScaled(tier.input_price, perMillion)} / ${formatScaled(tier.output_price, perMillion)}`}
              </span>
            </dd>
          ))}
        </div>
      )}
    </dl>
  )
}

export default function SupportedModelChip({
  model, platformHint, pricingKeyPrefix = 'availableChannels.pricing', noPricingLabel, showPlatform = true,
}: Props) {
  const platform = model.platform || platformHint || ''
  const [open, setOpen] = useState(false)
  const { t } = useI18n()
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger openOnHover delay={100} closeDelay={100}
        onFocus={event => { if (event.currentTarget.matches(':focus-visible')) setOpen(true) }}
        render={<LiquidButton type="button" variant="ghost" size="xs" glass={false}
          className="h-6 max-w-full min-w-0 gap-1 rounded-md border-(--color-success-border) bg-(--color-success-subtle)
            px-2 text-xs text-(--color-text-success) shadow-none hover:bg-success/20 hover:text-(--color-text-success)
            aria-expanded:bg-success/20 aria-expanded:text-(--color-text-success) pointer-coarse:h-6 dark:hover:bg-success/20" />}>
        {platform && <PlatformIcon platform={platform as GroupPlatform} size="xs" />}
        {showPlatform && model.platform && <span className="uppercase">{model.platform}</span>}
        <span className="truncate">{model.name}</span>
      </PopoverTrigger>
      <PopoverContent glass={false} sideOffset={8} initialFocus={false} finalFocus={false}
        className="w-80 gap-0 rounded-xl border border-border bg-card p-0 text-xs text-card-foreground shadow-lg">
        <div className="flex items-start justify-between gap-3 border-b border-border bg-muted/50 px-3 py-2.5">
          <PopoverTitle className="min-w-0 text-sm font-semibold wrap-anywhere">{model.name}</PopoverTitle>
          {platform && <LiquidBadge size="sm" variant="success" className="shrink-0 uppercase">{platform}</LiquidBadge>}
        </div>
        <div className="p-3">
          {model.pricing
            ? <ModelPricing pricing={model.pricing} prefix={pricingKeyPrefix} />
            : <span className="text-muted-foreground">{noPricingLabel || t('availableChannels.noPricing')}</span>}
        </div>
      </PopoverContent>
    </Popover>
  )
}

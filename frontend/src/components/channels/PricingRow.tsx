import { formatScaled } from '@/utils/pricing'

interface Props {
  label: string
  value: number | null
  unit: string
  scale: number
}

export default function PricingRow({ label, value, unit, scale }: Props) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <dt className="text-muted-foreground">{label}</dt>
      <dd className="min-w-0 text-right font-mono tabular-nums wrap-anywhere">
        {value == null ? '—' : `${formatScaled(value, scale)} ${unit}`}
      </dd>
    </div>
  )
}

import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'

export default ui.view(
  'GroupCapacityBadge',
  ['concurrencyUsed', 'concurrencyMax', 'sessionsUsed', 'sessionsMax', 'rpmUsed', 'rpmMax'],
  [],
  [],
  (ctx) => {
    interface Props {
      concurrencyUsed: number
      concurrencyMax: number
      sessionsUsed: number
      sessionsMax: number
      rpmUsed: number
      rpmMax: number
    }

    ctx.defaults<Props>({
      concurrencyUsed: 0,
      concurrencyMax: 0,
      sessionsUsed: 0,
      sessionsMax: 0,
      rpmUsed: 0,
      rpmMax: 0,
    })

    const { t } = useI18n()

    function toneClass(used: number, max: number): string {
      if (max > 0 && used >= max) {
        return 'text-destructive'
      }
      if (used > 0) {
        return 'text-warning'
      }
      return 'text-muted-foreground'
    }

    function renderMetric(
      icon: 'grid' | 'users' | 'clock',
      label: string,
      used: number,
      max: number,
    ) {
      const tone = toneClass(used, max)
      return (
        <Tooltip>
          <TooltipTrigger
            render={
              <span
                className={`inline-flex items-center gap-1.5 text-xs font-medium tabular-nums ${tone}`}
              />
            }
          >
            <Icon name={icon} size="xs" className="size-3.5 shrink-0 opacity-80" />
            <span className={used > 0 ? 'text-current' : 'text-foreground'}>
              {ui.text(used)}
            </span>
            <span className="text-muted-foreground dark:text-muted-foreground/70">/</span>
            <span className="text-foreground/90">{ui.text(max)}</span>
          </TooltipTrigger>
          <TooltipContent>
            {`${label}: ${used} / ${max}`}
          </TooltipContent>
        </Tooltip>
      )
    }

    return () => (
      <div className="inline-flex flex-wrap items-center gap-x-3 gap-y-1">
        {renderMetric(
          'grid',
          t('admin.groups.capacityConcurrency'),
          ctx.props.concurrencyUsed,
          ctx.props.concurrencyMax,
        )}
        {ctx.props.sessionsMax > 0
          ? renderMetric(
              'users',
              t('admin.groups.capacitySessions'),
              ctx.props.sessionsUsed,
              ctx.props.sessionsMax,
            )
          : null}
        {ctx.props.rpmMax > 0
          ? renderMetric(
              'clock',
              t('admin.groups.capacityRpm'),
              ctx.props.rpmUsed,
              ctx.props.rpmMax,
            )
          : null}
      </div>
    )
  },
)

import { observer } from 'mobx-react-lite'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'

type Props = { refreshing: boolean; onRefresh: () => void }

export default observer(function UserDashboardQuickActions({ refreshing, onRefresh }: Props) {
  const { t } = useI18n()
  return (
    <LiquidButton type="button" size="icon-sm" variant="outline" disabled={refreshing} onClick={onRefresh}
      aria-label={t('common.refresh')} title={t('common.refresh')} aria-busy={refreshing}>
      <Icon name="refresh" size="sm" className={refreshing ? 'animate-spin' : ''} />
    </LiquidButton>
  )
})

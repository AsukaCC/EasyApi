import { DropdownMenuItem, DropdownMenuSeparator } from '@asukacc/liquid-sc/dropdown-menu'
import { Tooltip, TooltipContent, TooltipTrigger } from '@asukacc/liquid-sc/tooltip'
import RowActionMenu from '@/components/common/RowActionMenu'
import Icon from '@/components/icons/Icon'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'
import type { AdminUser } from '@/types'

type UserAction = (user: AdminUser) => void

interface UserRowActionsProps {
  user: AdminUser
  onDeposit: UserAction
  onEdit: UserAction
  onToggleStatus: UserAction
  onViewApiKeys: UserAction
  onAllowedGroups: UserAction
  onInviter?: UserAction
  onWithdraw: UserAction
  onPlatformQuota: UserAction
  onBalanceHistory: UserAction
  onDelete: UserAction
}

export default function UserRowActions({ user, onDeposit, onEdit, onToggleStatus, onViewApiKeys, onAllowedGroups, onInviter,
  onWithdraw, onPlatformQuota, onBalanceHistory, onDelete }: UserRowActionsProps) {
  const { t } = useI18n()
  const active = user.status === 'active'
  const toggleLabel = t(active ? 'admin.users.disable' : 'admin.users.enable')
  const isAdmin = user.role === 'admin'
  return (
    <div className="flex items-center justify-start gap-1">
      <LiquidButton type="button" variant="outline" size="xs" className="shrink-0" onClick={event => {
        event.stopPropagation()
        onDeposit(user)
      }}>
        {t('admin.users.deposit')}
      </LiquidButton>
      <Tooltip>
        <TooltipTrigger render={
          <LiquidButton type="button" variant="ghost" size="icon-sm" aria-label={t('common.edit')} onClick={() => onEdit(user)} />
        }>
          <Icon name="edit" size="sm" />
        </TooltipTrigger>
        <TooltipContent>{t('common.edit')}</TooltipContent>
      </Tooltip>
      {!isAdmin && (
        <Tooltip>
          <TooltipTrigger render={
            <LiquidButton type="button" variant="ghost" size="icon-sm" aria-label={toggleLabel} onClick={() => onToggleStatus(user)} />
          }>
            <Icon name={active ? 'ban' : 'checkCircle'} size="sm" />
          </TooltipTrigger>
          <TooltipContent>{toggleLabel}</TooltipContent>
        </Tooltip>
      )}
      <RowActionMenu>
        <DropdownMenuItem onClick={() => onViewApiKeys(user)}>
          <Icon name="key" size="sm" />
          {t('admin.users.apiKeys')}
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => onAllowedGroups(user)}>
          <Icon name="users" size="sm" />
          {t('admin.users.groups')}
        </DropdownMenuItem>
        {onInviter && user.inviter !== undefined && (
          <DropdownMenuItem onClick={() => onInviter(user)}>
            <Icon name="user" size="sm" />
            {t('admin.affiliates.inviterEditor.title')}
          </DropdownMenuItem>
        )}
        <DropdownMenuSeparator />
        <DropdownMenuItem onClick={() => onWithdraw(user)}>
          <Icon name="minus" size="sm" />
          {t('admin.users.withdraw')}
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => onPlatformQuota(user)}>
          <Icon name="chartBar" size="sm" />
          {t('admin.users.platformQuota.menuItem')}
        </DropdownMenuItem>
        <DropdownMenuItem onClick={() => onBalanceHistory(user)}>
          <Icon name="sparkles" size="sm" />
          {t('admin.users.balanceHistory')}
        </DropdownMenuItem>
        {!isAdmin && (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem variant="destructive" onClick={() => onDelete(user)}>
              <Icon name="trash" size="sm" />
              {t('common.delete')}
            </DropdownMenuItem>
          </>
        )}
      </RowActionMenu>
    </div>
  )
}

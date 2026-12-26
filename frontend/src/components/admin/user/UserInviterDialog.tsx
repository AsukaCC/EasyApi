import { affiliatesAPI, type SimpleUser } from '@/api/admin/affiliates'
import BaseDialog from '@/components/common/BaseDialog'
import Select from '@/components/common/Select'
import { LiquidButton, LiquidLabel } from '@/components/liquid'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import type { AdminUser } from '@/types'
import { onUnmounted, ref } from '@/ui/state'
import * as ui from '@/ui/view'
import { extractApiErrorCode } from '@/utils/apiError'

export default ui.view('UserInviterDialog', ['user'], ['onClose', 'onRefresh'], [], (ctx) => {
  // Keep the relationship as it was when the dialog opened for the conditional write.
  const { user } = ctx.inputs<{ user: AdminUser }>()
  const original = user.inviter
  const emit = ctx.events<{ (event: 'close' | 'refresh'): void }>()
  const { t } = useI18n()
  const label = (key: string) => t('admin.affiliates.inviterEditor.' + key)
  const app = useAppStore()
  const selected = ref<SimpleUser | null>(null)
  const matches = ref<SimpleUser[]>([])
  const searching = ref(false)
  const saving = ref(false)
  const removing = ref(false)
  const error = ref('')
  let searchId = 0
  onUnmounted(() => { ++searchId })

  function resetSearch() {
    ++searchId
    matches.value = []
    selected.value = null
    searching.value = false
    error.value = ''
  }

  async function lookup(raw: string) {
    resetSearch()
    const q = raw.trim()
    if (!q) return
    const id = searchId
    searching.value = true
    try {
      const found = await affiliatesAPI.lookupInviters(q)
      if (id !== searchId) return
      matches.value = found.filter(person => person.id !== user.id && person.id !== original?.id)
    } catch {
      if (id === searchId) error.value = label('lookupFailed')
    } finally {
      if (id === searchId) searching.value = false
    }
  }

  function close() {
    if (!saving.value) emit('close')
  }

  async function save() {
    if (saving.value || original === undefined) return
    const next = removing.value ? null : selected.value?.id
    if (next === undefined || next === (original?.id ?? null)) return
    saving.value = true
    error.value = ''
    try {
      await affiliatesAPI.updateInviter(user.id, original?.id ?? null, next)
      app.showSuccess(label(next ? 'saved' : 'removed'))
      emit('refresh')
    } catch (reason) {
      const code = extractApiErrorCode(reason)
      if (code === 'AFFILIATE_INVITER_CHANGED' || code === 'USER_NOT_FOUND') {
        app.showError(label(code === 'USER_NOT_FOUND' ? 'missing' : 'conflict'))
        emit('refresh')
        return
      }
      const errors: Record<string, string> = {
        AFFILIATE_CODE_INVALID: 'invalid',
        AFFILIATE_INVITER_UNAVAILABLE: 'unavailable',
        AFFILIATE_INVITE_CYCLE: 'cycle',
      }
      const key = code && errors[code]
      if (key) resetSearch()
      error.value = label(key || 'failed')
    } finally {
      saving.value = false
    }
  }

  return () => (
    <BaseDialog show width="narrow" title={label('title')} onClose={close} slots={{
      default: () => (
        <div className="grid min-w-0 gap-4 text-sm">
          <dl className="grid min-w-0 gap-3 rounded-lg bg-muted/60 p-3">
            <div className="grid min-w-0 gap-1">
              <dt className="text-xs text-muted-foreground">{t('admin.affiliates.records.user')}</dt>
              <dd className="break-all font-semibold">{user.email}</dd>
            </div>
            <div className="flex min-w-0 items-center justify-between gap-2">
              <div className="grid min-w-0 gap-1">
                <dt className="text-xs text-muted-foreground">{label('current')}</dt>
                <dd className="break-all">
                  {original ? [original.email, original.username, original.archived && label('archived')].filter(Boolean).join(' · ')
                    : t('affiliate.binding.unbound')}
                </dd>
              </div>
              {original && !removing.value && (
                <LiquidButton type="button" variant="ghost" size="sm" className="shrink-0 text-destructive"
                  disabled={saving.value} onClick={() => { resetSearch(); removing.value = true }}>
                  {label('remove')}
                </LiquidButton>
              )}
            </div>
          </dl>

          {removing.value ? (
            <p className="text-destructive">{label('removeHint')}</p>
          ) : (
            <div className="grid min-w-0 gap-2">
              <LiquidLabel htmlFor="user-inviter">{label('next')}</LiquidLabel>
              {selected.value ? (
                <div className="flex min-w-0 items-center justify-between gap-2 rounded-lg border px-3 py-2">
                  <span className="min-w-0 break-all">{[selected.value.email, selected.value.username].filter(Boolean).join(' · ')}</span>
                  <LiquidButton type="button" size="sm" variant="ghost" disabled={saving.value} onClick={resetSearch}>
                    {label('change')}
                  </LiquidButton>
                </div>
              ) : (
                <Select id="user-inviter" remote ariaLabel={label('next')} modelValue={null}
                  loading={searching.value} placeholder={label('search')} searchPlaceholder={label('search')}
                  emptyText={error.value || label('noMatch')} onSearch={lookup}
                  options={matches.value.map(person => ({
                    value: person.id, label: person.email, description: person.username,
                  }))}
                  onUpdateModelValue={(id: string) => {
                    selected.value = matches.value.find(person => person.id === id) ?? null
                    ++searchId
                  }} />
              )}
            </div>
          )}
          <p className="text-xs leading-5 text-muted-foreground">{label('impact')}</p>
          {error.value && <p role="alert" className="text-sm text-destructive">{error.value}</p>}
        </div>
      ),
      footer: () => (
        <>
          <LiquidButton type="button" variant="outline" disabled={saving.value} onClick={() => {
            if (removing.value) { removing.value = false; error.value = '' }
            else close()
          }}>{t('common.cancel')}</LiquidButton>
          <LiquidButton type="button" variant={removing.value ? 'destructive' : 'default'}
            disabled={saving.value || (!removing.value && !selected.value)} onClick={save}>
            {saving.value ? t('common.saving') : removing.value ? label('confirmRemove') : t('common.save')}
          </LiquidButton>
        </>
      ),
    }} />
  )
})

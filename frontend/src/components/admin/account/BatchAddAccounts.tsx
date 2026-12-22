import { ref } from '@/ui/state'
import * as ui from '@/ui/view'
import { useI18n } from '@/i18n'
import { useAppStore } from '@/stores/app'
import { adminAPI } from '@/api/admin'
import { dayjs } from '@/utils/datetime'
import type { AdminGroup, CreateAccountRequest, Proxy } from '@/types'
import { LiquidButton, LiquidTextarea } from '@/components/liquid'
import { Dialog, DialogBody, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from '@asukacc/liquid-sc/dialog'
import Icon from '@/components/icons/Icon'
import CreateAccountModal from '@/components/account/CreateAccountModal'
import ReAuthAccountModal from '@/components/admin/account/ReAuthAccountModal'

export default ui.view('BatchAddAccounts', ['groups', 'proxies'], ['onCreated'], [], (ctx) => {
  const props = ctx.inputs<{ groups: AdminGroup[]; proxies: Proxy[] }>()
  const { t } = useI18n()
  const app = useAppStore()
  const label = (key: string, values?: Record<string, string | number>) => t('admin.accounts.monitor.' + key, values)
  const busy = ref(false)
  const configuring = ref(false)
  const settings = ref<CreateAccountRequest | null>(null)
  const input = ref('')
  const queue = ref<CreateAccountRequest[]>([])
  const authorizing = ref(false)

  function advance() {
    queue.value = queue.value.slice(1)
    authorizing.value = queue.value.length > 0
  }

  function authorized() {
    advance()
    ctx.emit('created')
  }

  function closeAddDialog() {
    if (busy.value) return
    settings.value = null
    input.value = ''
  }

  async function addAccounts() {
    const config = settings.value
    if (!config || busy.value || queue.value.length) return
    const lines = input.value.split(/\r?\n/).map(line => line.trim()).filter(Boolean)
    if (!lines.length || lines.length > 500) return app.showError(label('invalid'))
    const prefix = config.name.trim() ? config.name : dayjs().format('YYYY-MM-DD-HH:mm-')
    const seen = new Set<string>()
    const batch: CreateAccountRequest[] = []
    for (const line of lines) {
      const [name, key, other] = line.split('\t').map(part => part.trim())
      if (!name || seen.has(name.toLowerCase()) || other !== undefined ||
          (config.type === 'apikey' ? !key : key !== undefined)) {
        app.showError(label('invalid'))
        return
      }
      seen.add(name.toLowerCase())
      batch.push({
        ...config, name: prefix + name,
        credentials: key ? { ...config.credentials, api_key: key } : { ...config.credentials },
      })
    }
    if (config.type === 'oauth') {
      closeAddDialog()
      queue.value = batch
      authorizing.value = true
      return
    }
    // Reuse the batch timestamp when retrying failed rows.
    config.name = prefix
    busy.value = true
    try {
      const result = await adminAPI.accounts.batchCreate(batch)
      const message = label('result', { ok: result.success, failed: result.failed })
      if (result.failed) app.showWarning(message)
      else app.showSuccess(message)
      input.value = lines.filter((_, i) => !result.results[i]?.success).join('\n')
      if (!result.failed) settings.value = null
      if (result.success) ctx.emit('created')
    } catch {
      app.showError(label('failed'))
    } finally {
      busy.value = false
    }
  }

  return () => (
    <>
      {queue.value.length ? (
        <>
          <span className="max-w-56 truncate text-sm">{label('queue', { count: queue.value.length })} · {queue.value[0].name}</span>
          <LiquidButton onClick={() => { authorizing.value = true }}>{label('resume')}</LiquidButton>
          <LiquidButton variant="outline" onClick={advance}>{label('skip')}</LiquidButton>
          <LiquidButton variant="ghost" onClick={() => { queue.value = [] }}>{label('cancelQueue')}</LiquidButton>
        </>
      ) : (
        <LiquidButton variant="outline" onClick={() => { configuring.value = true }}>
          <Icon name="plus" size="sm" />{label('add')}
        </LiquidButton>
      )}
      <CreateAccountModal show={configuring.value} groups={props.groups} proxies={props.proxies}
        onConfigured={(config: CreateAccountRequest) => { settings.value = config }}
        onClose={() => { configuring.value = false }} />
      {settings.value && (
        <Dialog open onOpenChange={open => { if (!open) closeAddDialog() }}>
          <DialogContent size="lg" showCloseButton={!busy.value}>
            <DialogHeader>
              <DialogTitle>{label('add')}</DialogTitle>
              <DialogDescription>{label(settings.value.type === 'oauth' ? 'names' : 'keys')}</DialogDescription>
            </DialogHeader>
            <DialogBody>
              <LiquidTextarea rows={9} aria-label={label('add')} autoComplete="off" spellCheck={false} value={input.value}
                disabled={busy.value} onChange={event => { input.value = event.currentTarget.value }} />
            </DialogBody>
            <DialogFooter>
              <LiquidButton variant="outline" disabled={busy.value} onClick={closeAddDialog}>{t('common.cancel')}</LiquidButton>
              <LiquidButton disabled={busy.value || !input.value.trim()} onClick={addAccounts}>{label('startAdd')}</LiquidButton>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      )}
      {authorizing.value && queue.value.length > 0 && (
        <ReAuthAccountModal queued={true} key={queue.value.length} show={true} account={queue.value[0]} onReauthorized={authorized}
          onClose={() => { authorizing.value = false }} />
      )}
    </>
  )
})

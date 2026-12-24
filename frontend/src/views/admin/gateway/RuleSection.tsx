import { useEffect, useState, type ReactNode } from 'react'
import LoadingState from '@/components/common/LoadingState'
import Select from '@/components/common/Select'
import { LiquidButton } from '@/components/liquid'
import { isStepUpCancelled } from '@/composables/useStepUp'
import { Confirm, field, useDocument, type Copy } from './form'

export interface SectionState {
  copy: Copy
  onState: (id: string, dirty: boolean, saving: boolean) => void
}

interface Props<T> extends SectionState {
  id: string
  read: (signal: AbortSignal) => Promise<T>
  write: (value: T, before: T) => Promise<T>
  validate?: (value: T, before: T) => string
  children: (value: T, change: (patch: Partial<T>) => void) => ReactNode
}

export function RuleSection<T extends object>({ id, copy: c, onState, read, write, validate, children }: Props<T>) {
  const doc = useDocument(read)
  const [draft, setDraft] = useState<T>()
  const [error, setError] = useState('')
  const [conflict, setConflict] = useState(false)
  const [saving, setSaving] = useState(false)
  const [saved, setSaved] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const data = draft ?? doc.value
  const dirty = !!draft && JSON.stringify(draft) !== JSON.stringify(doc.value)
  useEffect(() => { onState(id, dirty, saving) }, [id, onState, dirty, saving])
  useEffect(() => () => onState(id, false, false), [id, onState])

  function reset() {
    setDraft(undefined)
    setError('')
    setSaved(false)
  }
  function reload() {
    reset()
    setConflict(false)
    setConfirm(false)
    doc.reload()
  }
  function change(patch: Partial<T>) {
    if (!doc.value || saving) return
    setDraft(prev => ({ ...doc.value!, ...prev, ...patch }))
    setError('')
    setSaved(false)
  }
  async function save() {
    if (!draft || !doc.value || !dirty || saving || conflict) return
    const issue = validate?.(draft, doc.value)
    if (issue) { setError(issue); return }
    setSaving(true)
    setError('')
    try {
      doc.setValue(await write(draft, doc.value))
      setDraft(undefined)
      setSaved(true)
    } catch (err) {
      if (isStepUpCancelled(err)) return
      const status = (err as { status?: number }).status
      if (status === 409) setConflict(true)
      else setError(status === 400
        ? c('请检查数值范围、版本和规则格式。', 'Check limits, versions and rule formats.')
        : c('保存失败，修改已保留。', 'Could not save. Your edits are still here.'))
    } finally {
      setSaving(false)
    }
  }
  const reloadText = c('重新加载', 'Reload')
  if (doc.loading) return <LoadingState />
  if (doc.failed || !data) return <div role="alert" className="flex items-center gap-2 text-sm text-destructive">
    {c('读取配置失败。', 'Could not load settings.')}
    <LiquidButton type="button" variant="outline" size="sm" onClick={reload}>{reloadText}</LiquidButton>
  </div>
  return (
    <div className="grid min-w-0 gap-4">
      <fieldset disabled={saving} className="grid min-w-0 gap-4">{children(data, change)}</fieldset>
      {(error || conflict) && <p role="alert" className="text-sm text-destructive">
        {conflict ? c('配置已被修改，请重新加载。', 'Settings have changed. Reload before saving.') : error}
      </p>}
      <div className="flex flex-wrap items-center gap-2">
        <LiquidButton type="button" disabled={!dirty || saving || conflict} onClick={() => void save()}>
          {saving ? c('保存中…', 'Saving…') : c('保存配置', 'Save settings')}
        </LiquidButton>
        <LiquidButton type="button" variant="outline" disabled={!dirty || saving} onClick={reset}>
          {c('撤销更改', 'Discard changes')}
        </LiquidButton>
        {conflict && <LiquidButton type="button" variant="outline" onClick={() => dirty ? setConfirm(true) : reload()}>
          {reloadText}
        </LiquidButton>}
        {saved && <span role="status" className="text-sm text-muted-foreground">{c('已保存', 'Saved')}</span>}
      </div>
      {confirm && <Confirm copy={c} title={reloadText} action={reloadText}
        text={c('重新加载将丢弃未保存的修改。', 'Reloading discards unsaved changes.')}
        onClose={() => setConfirm(false)} onConfirm={reload} />}
    </div>
  )
}

export function Choice<T extends string>({ title, value, options, set }: {
  title: string
  value: T
  options: { value: T; label: string }[]
  set: (value: T) => void
}) {
  return <div className={field}>
    {title}
    <Select searchable={false} ariaLabel={title} modelValue={value} options={options} onUpdateModelValue={set} />
  </div>
}

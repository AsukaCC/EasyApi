import { useEffect, useState, type ReactNode } from 'react'
import { useBlocker } from 'react-router-dom'
import BaseDialog from '@/components/common/BaseDialog'
import { LiquidButton, LiquidCard, LiquidInput, LiquidSwitch } from '@/components/liquid'

export type Copy = (zh: string, en: string) => string
export const fields = 'grid min-w-0 grid-cols-1 items-start gap-4 sm:grid-cols-2'
export const field = 'grid min-w-0 gap-1.5 text-sm font-medium'

export function Panel({ title, action, children }: {
  title: string
  action?: ReactNode
  children: ReactNode
}) {
  return (
    <LiquidCard glass={false} className="min-w-0 gap-4 p-4 sm:p-5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-base font-semibold">{title}</h2>
        {action}
      </div>
      {children}
    </LiquidCard>
  )
}

export function OptionSwitch({ title, checked, onChange, disabled, hint }: {
  title: string
  checked: boolean
  onChange: (value: boolean) => void
  disabled?: boolean
  hint?: string
}) {
  return (
    <label className="flex items-center justify-between gap-4 text-sm">
      <span>{title}{hint && <span className="mt-1 block text-xs text-muted-foreground">{hint}</span>}</span>
      <LiquidSwitch className="shrink-0" aria-label={title} checked={checked} disabled={disabled}
        onCheckedChange={onChange} />
    </label>
  )
}

export function NumericField({ label, value, min = 0, max, step = 1, onChange, disabled, hint }: {
  label: string; value: number; min?: number; max: number; step?: number
  onChange: (value: number) => void; disabled?: boolean; hint?: string
}) {
  return (
    <label className={field}>
      {label}
      <LiquidInput type="number" className="tabular-nums" aria-label={label} required
        min={min} max={max} step={step} disabled={disabled} value={Number.isFinite(value) ? value : ''}
        onChange={e => onChange(e.currentTarget.valueAsNumber)} />
      {hint && <span className="text-xs font-normal text-muted-foreground">{hint}</span>}
    </label>
  )
}

export function Confirm({ title, text, onClose, onConfirm, action, copy }: {
  title: string; text: string; onClose: () => void; onConfirm: () => void; action: string; copy: Copy
}) {
  return (
    <BaseDialog show title={title} width="narrow" onClose={onClose} slots={{
      footer: () => (
        <div className="flex flex-wrap justify-end gap-2">
          <LiquidButton type="button" variant="outline" onClick={onClose}>{copy('取消', 'Cancel')}</LiquidButton>
          <LiquidButton type="button" onClick={onConfirm}>{action}</LiquidButton>
        </div>
      ),
    }}>
      <p className="text-sm">{text}</p>
    </BaseDialog>
  )
}

export function LeaveGuard({ dirty, copy }: { dirty: boolean; copy: Copy }) {
  const blocker = useBlocker(dirty)
  useEffect(() => {
    if (!dirty) return
    const stop = (event: BeforeUnloadEvent) => { event.preventDefault(); event.returnValue = true }
    window.addEventListener('beforeunload', stop)
    return () => window.removeEventListener('beforeunload', stop)
  }, [dirty])
  if (blocker.state !== 'blocked') return null
  return <Confirm copy={copy} title={copy('放弃未保存的修改？', 'Discard unsaved changes?')}
    text={copy('离开后将丢失当前修改。', 'Your edits will be lost when you leave.')}
    onClose={blocker.reset} onConfirm={blocker.proceed} action={copy('放弃修改', 'Discard changes')} />
}

export function useDocument<T>(read: (signal: AbortSignal) => Promise<T>) {
  const [generation, setGeneration] = useState(0)
  const [value, setValue] = useState<T>()
  const [failed, setFailed] = useState(false)
  const [loading, setLoading] = useState(true)
  useEffect(() => {
    const controller = new AbortController()
    setLoading(true)
    setFailed(false)
    read(controller.signal)
      .then(data => { if (!controller.signal.aborted) setValue(data) })
      .catch(() => { if (!controller.signal.aborted) setFailed(true) })
      .finally(() => { if (!controller.signal.aborted) setLoading(false) })
    return () => controller.abort()
  }, [read, generation])
  return { value, setValue, loading, failed, reload: () => setGeneration(g => g + 1) }
}

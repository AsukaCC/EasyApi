import { useEffect, useRef, useState, type ChangeEvent, type ReactNode } from 'react'
import { observer } from 'mobx-react-lite'
import { LiquidButton, LiquidInput } from '@/components/liquid'
import { useI18n } from '@/i18n'
import Icon from '@/components/icons/Icon'
import { sanitizeSvg } from '@/utils/sanitize'
import { sanitizeUrl } from '@/utils/url'

interface ImageUploadProps {
  modelValue: string
  onUpdateModelValue: (value: string) => void
  mode?: 'image' | 'svg'
  size?: 'sm' | 'md'
  uploadLabel?: string
  removeLabel?: string
  hint?: string
  maxSize?: number
  preview?: ReactNode
}

export default observer(function ImageUpload({
  modelValue, onUpdateModelValue, mode = 'image', size = 'md', uploadLabel, removeLabel, hint,
  maxSize = 300 * 1024, preview,
}: ImageUploadProps) {
  const { t } = useI18n()
  const [error, setError] = useState('')
  const input = useRef<HTMLInputElement>(null)
  const reader = useRef<FileReader | null>(null)
  useEffect(() => () => reader.current?.abort(), [])

  function removeImage() {
    reader.current?.abort()
    setError('')
    onUpdateModelValue('')
  }

  function handleUpload(event: ChangeEvent<HTMLInputElement>) {
    const file = event.currentTarget.files?.[0]
    if (!file) return
    event.currentTarget.value = ''
    reader.current?.abort()
    setError('')
    if (maxSize && file.size > maxSize) {
      setError(t('common.fileTooLargeKb', { size: (file.size / 1024).toFixed(1), max: (maxSize / 1024).toFixed(0) }))
      return
    }
    if (mode === 'image' && !file.type.startsWith('image/')) {
      setError(t('common.selectImageFile'))
      return
    }
    const next = new FileReader()
    reader.current = next
    next.onerror = () => setError(t('common.fileReadFailed'))
    next.onload = () => {
      if (typeof next.result !== 'string' || !next.result) return
      onUpdateModelValue(mode === 'svg' ? next.result.trim() : next.result)
    }
    if (mode === 'svg') next.readAsText(file)
    else next.readAsDataURL(file)
  }

  const src = !preview && mode === 'image'
    ? sanitizeUrl(modelValue || '', { allowRelative: true, allowDataUrl: true })
    : ''
  const label = uploadLabel || t('common.upload')
  return (
    <div className="flex min-w-0 items-center gap-3">
      {preview ?? (
        <div className={`grid shrink-0 place-items-center overflow-hidden rounded-xl border border-border bg-muted/40 ${size === 'sm' ? 'size-10' : 'size-16'}`}>
          {mode === 'svg' && modelValue ? (
            <span className="size-3/4 [&>svg]:size-full" dangerouslySetInnerHTML={{ __html: sanitizeSvg(modelValue) }} />
          ) : src ? (
            <img src={src} alt="" className="size-full object-contain" />
          ) : <Icon name="photo" size={size === 'sm' ? 'md' : 'lg'} className="text-muted-foreground" />}
        </div>
      )}
      <div className="grid min-w-0 gap-1.5">
        <div className="flex flex-wrap items-center gap-2">
          <LiquidInput ref={input} type="file" hidden className="hidden" aria-label={label}
            accept={mode === 'svg' ? '.svg' : 'image/*'} onChange={handleUpload} />
          <LiquidButton type="button" variant="outline" size="sm" onClick={() => input.current?.click()}>
            <Icon name="upload" size="sm" />{label}
          </LiquidButton>
          {modelValue && (
            <LiquidButton type="button" variant="ghost" size="sm" onClick={removeImage}>
              {removeLabel || t('common.remove')}
            </LiquidButton>
          )}
        </div>
        {error ? <p className="text-xs text-destructive" role="alert">{error}</p>
          : hint && <p className="text-xs text-muted-foreground">{hint}</p>}
      </div>
    </div>
  )
})

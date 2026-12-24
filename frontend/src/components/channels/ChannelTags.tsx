import { useLayoutEffect, useRef, useState, type ReactElement } from 'react'
import { Dialog, DialogBody, DialogContent, DialogHeader, DialogTitle, DialogTrigger } from '@asukacc/liquid-sc/dialog'
import { LiquidButton } from '@/components/liquid'
import { useI18n } from '@/i18n'

interface Props {
  channel: string
  kind: 'groups' | 'models'
  label: string
  items: ReactElement[]
  empty: string
}

// Hidden items stay in the flex layout so that resizing, font changes and
// translated labels can reveal them again without cloning interactive controls.
function visibleItems(list: HTMLElement, more: HTMLElement) {
  const bounds = list.getBoundingClientRect()
  const last = list.lastElementChild
  if (!last || !bounds.width || last.getBoundingClientRect().bottom <= bounds.bottom + 0.5) {
    return list.childElementCount
  }
  const reserve = more.getBoundingClientRect()
  for (let index = 0; index < list.childElementCount; index++) {
    const rect = list.children[index].getBoundingClientRect()
    if (rect.bottom > bounds.bottom + 0.5) return index
    if (rect.bottom > reserve.top && rect.right > reserve.left) {
      // A single long name on the last line can shrink beside the ellipsis.
      return rect.left <= bounds.left + 0.5 ? index + 1 : index
    }
  }
  return list.childElementCount
}

export default function ChannelTags({ channel, kind, label, items, empty }: Props) {
  const { t } = useI18n()
  const list = useRef<HTMLDivElement>(null)
  const more = useRef<HTMLDivElement>(null)
  const [limit, setLimit] = useState(items.length)

  useLayoutEffect(() => {
    const tags = list.current
    const slot = more.current
    if (!tags || !slot) return
    const measure = () => setLimit(visibleItems(tags, slot))
    measure()
    if (typeof ResizeObserver === 'undefined') return
    const resize = new ResizeObserver(measure)
    resize.observe(tags)
    for (const item of tags.children) resize.observe(item)
    return () => resize.disconnect()
  }, [items])

  const height = kind === 'groups' ? 'h-6 lg:h-13' : 'h-13'
  if (!items.length) return <div className={`flex items-center text-xs text-muted-foreground ${height}`}>{empty}</div>

  const overflow = limit < items.length
  const viewAll = t(kind === 'models' ? 'availableChannels.viewAllModels' : 'availableChannels.viewAllGroups', { count: items.length })
  return (
    <div className={`relative flex min-w-0 items-center ${height}`}>
      <div ref={list} className="flex max-h-full w-full min-w-0 flex-wrap content-start gap-1 overflow-clip">
        {items.map((item, i) => (
          <div key={item.key} inert={i >= limit}
            className={`flex h-6 shrink-0 items-center ${overflow && i === limit - 1 ? 'max-w-[calc(100%-2rem)]' : 'max-w-full'} ${i >= limit ? 'invisible' : ''}`}>
            {item}
          </div>
        ))}
      </div>
      <div ref={more} className="absolute right-0 bottom-0 flex h-6 w-8 justify-end empty:pointer-events-none">
        {overflow && (
          <Dialog>
            <DialogTrigger render={<LiquidButton type="button" variant="secondary" size="xs" aria-label={viewAll}
              title={viewAll} className="h-6 w-7 px-0 text-sm pointer-coarse:h-6" />}>…</DialogTrigger>
            <DialogContent glass={false} size="lg">
              <DialogHeader>
                <DialogTitle className="wrap-anywhere">{channel} · {label}</DialogTitle>
              </DialogHeader>
              <DialogBody className="flex flex-wrap items-center gap-2">{items}</DialogBody>
            </DialogContent>
          </Dialog>
        )}
      </div>
    </div>
  )
}

import type { SupportTicketMessage } from '@/types/supportTicket'

type Translate = (key: string, params?: Record<string, string>) => string

export function ticketLabel(t: Translate, group: string, value: unknown, fallback = '—') {
  if (typeof value !== 'string' || !/^[a-z][a-z_]*$/i.test(value)) return fallback
  const key = `tickets.${group}.${group === 'errors' ? value.toUpperCase() : value.toLowerCase()}`
  const text = t(key)
  return text && text !== key ? text : fallback
}

export function isSystemMessage(message: SupportTicketMessage) {
  return message.kind === 'SYSTEM' || message.author_role === 'SYSTEM'
}

export function ticketMessageText(message: SupportTicketMessage, t: Translate) {
  if (!isSystemMessage(message)) return message.body
  const event = (message.event_type || message.body || '').trim().toUpperCase()
  if (event === 'STATUS_CHANGED') {
    let status: unknown
    try {
      const data = message.event_data
      status = (typeof data === 'string' ? JSON.parse(data) : data)?.status
    } catch {
      // Imported events can lack a usable status snapshot.
    }
    const label = ticketLabel(t, 'statuses', status, '')
    return label ? t('tickets.statusChanged', { status: label }) : t('tickets.systemEvent')
  }
  return ticketLabel(t, 'events', event, t('tickets.systemEvent'))
}

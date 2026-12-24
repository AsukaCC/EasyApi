import { describe, expect, it } from 'vitest'
import { i18n } from '@/i18n'
import zh from '@/i18n/locales/zh/common'
import en from '@/i18n/locales/en/common'
import { ticketLabel, ticketMessageText } from './ticketMessages'
import type { SupportTicketMessage } from '@/types/supportTicket'

const system: SupportTicketMessage = {
  id: 'event', ticket_id: 'demo', created_at: '', kind: 'SYSTEM', author_role: 'SYSTEM', body: 'INTERNAL_FIELD',
}

describe.each(['zh', 'en'] as const)('ticket events in %s', lang => {
  const dictionary = lang === 'zh' ? zh : en
  const { locale, mergeLocaleMessage, t } = i18n.global
  const translate = (event_type: string, event_data?: string) => {
    locale.value = lang
    mergeLocaleMessage(lang, dictionary)
    return ticketMessageText({ ...system, event_type, event_data }, t)
  }

  it('localizes events even when a raw body exists', () => {
    expect(translate('TICKET_CLOSED')).toBe(dictionary.tickets.events.ticket_closed)
    for (const event of ['TICKET_CANCELLED', 'TICKET_REOPENED', 'REFUND_PROCESSING', 'REFUND_FAILED',
      'REFUND_APPROVED', 'REFUND_REJECTED', 'REFUND_COMPLETED', 'REFUND_AUTO_FAILED', 'REFUND_PENDING']) {
      expect(translate(event)).not.toBe(dictionary.tickets.systemEvent)
      expect(translate(event)).not.toContain(event)
    }
  })

  it('uses the historical status and ignores unrecognized payloads', () => {
    expect(translate('STATUS_CHANGED', '{"status":"RESOLVED"}')).toContain(dictionary.tickets.statuses.resolved)
    for (const data of ['invalid', '{}', '{"status":"PRIVATE_ENUM"}']) {
      expect(translate('STATUS_CHANGED', data)).toBe(dictionary.tickets.systemEvent)
    }
    expect(translate('NEW_EVENT')).toBe(dictionary.tickets.systemEvent)
    expect(ticketLabel(t, 'errors', 'UNKNOWN_ERROR', 'fallback')).toBe('fallback')
  })

  it('preserves human comments verbatim', () => {
    expect(ticketMessageText({ ...system, author_role: 'USER', kind: 'COMMENT' }, t)).toBe(system.body)
  })
})

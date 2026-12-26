import { describe, expect, it } from 'vitest'
import { selectedAccountIds } from '../accountSelection'

describe('selectedAccountIds', () => {
  const rows = [{ id: 'first' }, { id: 'second' }]

  it('does not default to all rows when nothing is checked', () => {
    expect(selectedAccountIds([], rows)).toEqual([])
    expect(selectedAccountIds(['other'], rows)).toEqual([])
    expect(selectedAccountIds(['first'], [])).toEqual([])
  })

  it('drops stale ids and keeps each checked row once in selection order', () => {
    expect(selectedAccountIds(['second', 'old', 'first', 'second'], rows)).toEqual(['second', 'first'])
  })

  it('does not mutate the confirmed selection after a refresh', () => {
    const ids = ['second']
    const snapshot = selectedAccountIds(ids, rows)
    ids.push('first')
    expect(snapshot).toEqual(['second'])
  })
})

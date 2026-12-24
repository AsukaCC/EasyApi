import { cleanup, fireEvent, render } from '@testing-library/react'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'
import { ensureRouteMessages, i18n } from '@/i18n'
import Pagination from '../Pagination'

beforeAll(async () => {
  i18n.global.locale.value = 'en'
  await ensureRouteMessages('/usage', 'en')
})
afterEach(cleanup)

describe('list pagination', () => {
  it.each([0, 1, 20])('keeps a single page and disables both arrows for %i records', total => {
    const { getByRole, container } = render(<Pagination total={total} page={1} pageSize={20} />)
    expect(container.querySelector('.list-pagination__total')?.textContent).toBe(total === 1 ? '1 result' : total + ' results')
    expect(container.querySelector('.list-pagination__controls')?.textContent).toContain('20 / page')
    expect(getByRole('button', { name: 'Previous' }).hasAttribute('disabled')).toBe(true)
    expect(getByRole('button', { name: 'Next' }).hasAttribute('disabled')).toBe(true)
    expect(getByRole('button', { name: 'Go to page 1' }).getAttribute('aria-current')).toBe('page')
  })

  it('keeps the current page, previous/next and distant numbered pages wired to the parent', () => {
    const change = vi.fn()
    const { getByRole, container } = render(
      <Pagination total={800} page={12} pageSize={20} onUpdatePage={change} showPageSizeSelector={false} />,
    )
    expect(container.querySelectorAll('.list-pagination__gap')).toHaveLength(2)
    expect(container.querySelector('.list-pagination__position')?.textContent).toBe('12 / 40')
    for (const name of ['Go to page 12', 'Previous', 'Next', 'Go to page 40']) {
      fireEvent.click(getByRole('button', { name }))
    }
    expect(change.mock.calls).toEqual([[11], [13], [40]])
  })

  it('displays the actual page size when a list has its own allowed range', () => {
    const { getByRole } = render(<Pagination total={12} page={1} pageSize={5} pageSizeOptions={[5, 10]} />)
    expect(getByRole('combobox', { name: 'Per page' }).textContent).toContain('5 / page')
  })

  it('retains optional jump controls and clamps out-of-range page numbers', () => {
    const change = vi.fn()
    const { getByRole } = render(
      <Pagination total={42} page={2} pageSize={10} onUpdatePage={change} showJump showPageSizeSelector={false} />,
    )
    const input = getByRole('spinbutton', { name: 'Jump to' })
    fireEvent.change(input, { target: { value: '80' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    fireEvent.change(input, { target: { value: '0' } })
    fireEvent.click(getByRole('button', { name: 'Go' }))
    expect(change.mock.calls).toEqual([[5], [1]])
  })
})

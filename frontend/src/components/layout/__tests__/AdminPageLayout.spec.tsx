import { cleanup, fireEvent, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import AdminPageLayout from '../AdminPageLayout'
import TablePageLayout from '../TablePageLayout'
import { LiquidButton } from '@/components/liquid'

afterEach(cleanup)

describe('AdminPageLayout', () => {
  it('keeps filters, actions, metrics, the table and pagination in order', () => {
    const submit = vi.fn(event => event.preventDefault())
    const { container, getByRole } = render(
      <AdminPageLayout aria-busy slots={{
        actions: () => <LiquidButton type="submit" form="search">Search</LiquidButton>,
        filters: () => <form id="search" onSubmit={submit}>Filters</form>,
        summary: () => <dl>Metrics</dl>,
        pagination: () => <nav>Pages</nav>,
        default: () => <div>Rows</div>,
      }} />,
    )
    const root = container.firstElementChild!
    expect(root.getAttribute('aria-busy')).toBe('true')
    expect(Array.from(root.children, el => el.textContent)).toEqual(['FiltersSearch', 'Metrics', 'Rows', 'Pages'])
    expect(root.querySelector('.list-toolbar__filters')?.textContent).toBe('Filters')
    expect(root.querySelector('.list-toolbar__actions')?.textContent).toBe('Search')
    expect(root.lastElementChild?.classList.contains('list-page__footer')).toBe(true)
    expect(root.querySelector('.table-scroll-container')?.textContent).toBe('Rows')
    fireEvent.click(getByRole('button', { name: 'Search' }))
    expect(submit).toHaveBeenCalledOnce()
  })

  it.each([AdminPageLayout, TablePageLayout])('uses one toolbar for both list types', Layout => {
    const { container } = render(<Layout slots={{
      actions: () => <span>actions</span>,
      filters: () => <span>search</span>,
      expanded: () => <span>advanced</span>,
      default: () => <span>content</span>,
      table: () => <span>content</span>,
      pagination: () => <span>pagination</span>,
    }} />)
    const list = container.querySelector('.list-page')!
    expect(list.children).toHaveLength(3)
    expect(list.querySelectorAll('.list-toolbar')).toHaveLength(1)
    expect(Array.from(list.firstElementChild!.children, el => el.textContent)).toEqual(['search', 'actions', 'advanced'])
    expect(list.querySelector('.list-page__body')?.textContent).toBe('content')
    expect(list.lastElementChild?.textContent).toBe('pagination')
  })

  it('does not render empty controls or a spacer for lists without pagination', () => {
    const { container } = render(<TablePageLayout slots={{
      filters: () => null, actions: () => false, pagination: () => null, table: () => <span>Rows</span>,
    }} />)
    expect(container.querySelector('.list-toolbar')).toBeNull()
    expect(container.querySelector('.list-page__footer')).toBeNull()
    expect(container.querySelector('.list-page__body')?.textContent).toBe('Rows')
  })

  it('omits empty rows and leaves body content outside a scroll card', () => {
    const { container } = render(
      <AdminPageLayout table={false} slots={{ filters: () => null, actions: () => false, pagination: () => null }}>
        <section>Settings</section>
      </AdminPageLayout>,
    )
    expect(container.querySelector('.admin-page-layout > section')?.textContent).toBe('Settings')
    expect(container.firstElementChild?.childElementCount).toBe(1)
  })
})

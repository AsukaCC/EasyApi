import { cleanup, fireEvent, render } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'
import AdminPageLayout from '../AdminPageLayout'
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
    expect(Array.from(root.children, el => el.textContent)).toEqual(['Filters', 'Search', 'Metrics', 'Rows', 'Pages'])
    expect(root.querySelector('.table-scroll-container')?.textContent).toBe('Rows')
    fireEvent.click(getByRole('button', { name: 'Search' }))
    expect(submit).toHaveBeenCalledOnce()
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

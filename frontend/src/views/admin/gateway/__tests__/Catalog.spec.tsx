import { useState } from 'react'
import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, beforeAll, expect, it } from 'vitest'
import { TooltipProvider } from '@asukacc/liquid-sc/tooltip'
import { ensureRouteMessages, i18n } from '@/i18n'
import type { ModelsListState } from '../../groupsModelsList'
import { Catalog } from '../ModelRules'

beforeAll(async () => {
  i18n.global.locale.value = 'en'
  await ensureRouteMessages('/admin/gateway/models', 'en')
})
afterEach(cleanup)

function DisplayList() {
  const [value, setValue] = useState<ModelsListState>({
    enabled: true, savedModels: [],
    items: Array.from({ length: 47 }, (_, index) => ({
      id: 'model-' + String(index + 1).padStart(2, '0'), selected: false,
    })),
  })
  return (
    <TooltipProvider>
      <Catalog value={value} onChange={setValue} copy={(_, en) => en} />
    </TooltipProvider>
  )
}

const click = (name: string) => fireEvent.click(screen.getByRole('button', { name }))

it('keeps filtered selection across pages and moves the active page with the model', () => {
  render(<DisplayList />)
  expect(screen.queryByText('model-21')).toBeNull()
  click('Select results')
  expect(screen.getByText('Selected 47 / 47')).toBeTruthy()
  click('Next')
  click('Move up model-21')
  expect(screen.getByText('model-21')).toBeTruthy()
  expect(screen.queryByText('model-20')).toBeNull()
  click('Next')
  click('Next')
  const search = screen.getByLabelText('Search models')
  fireEvent.change(search, { target: { value: 'model-04' } })
  expect(screen.getByText('model-04')).toBeTruthy()
  expect(screen.queryByText('model-41')).toBeNull()
  click('Invert')
  fireEvent.change(search, { target: { value: '' } })
  expect(screen.getByText('Selected 46 / 47')).toBeTruthy()
  expect(screen.getByText('model-01')).toBeTruthy()
})

it('navigates to an added model even when it lands beyond the first page', () => {
  render(<DisplayList />)
  fireEvent.change(screen.getByLabelText('Custom model ID'), { target: { value: 'new-model' } })
  click('Add model')
  expect(screen.getByText('new-model')).toBeTruthy()
  expect(screen.getByRole('button', { name: 'Next' }).hasAttribute('disabled')).toBe(true)
})

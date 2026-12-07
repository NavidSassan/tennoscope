import { cleanup, fireEvent, render, screen } from '@testing-library/react'
import { afterEach, expect, it, vi } from 'vitest'

const backend = vi.hoisted(() => ({ getPlannerItemSettings: vi.fn(), editPlannerItem: vi.fn() }))
vi.mock('./backend', () => backend)

const { PlannerItemSettings } = await import('./PlannerItemSettings')
afterEach(() => { cleanup(); vi.resetAllMocks() })

it('hides an item by path and saves a zero-copy correction rather than clearing it', async () => {
  const path = '/Lotus/Weapons/Test/Blade'
  const items = [{ name: 'Blade', path }]
  backend.getPlannerItemSettings.mockResolvedValue({ items, hidden: [], corrections: [] })
  backend.editPlannerItem.mockResolvedValueOnce({ items, hidden: [path], corrections: [] })
    .mockResolvedValueOnce({ items, hidden: [path], corrections: [{ path, field: 'owned', count: 0 }] })
    .mockResolvedValueOnce({ items, hidden: [path], corrections: [] })

  render(<PlannerItemSettings/>)
  fireEvent.change(await screen.findByLabelText('Item name or game path'), { target: { value: 'Blade' } })
  screen.getByRole('button', { name: 'Hide from planner' }).click()
  expect(await screen.findByRole('button', { name: 'Unhide Blade' })).toBeInTheDocument()
  expect(backend.editPlannerItem).toHaveBeenLastCalledWith({ kind: 'visibility', path, hidden: true })

  fireEvent.change(screen.getByLabelText('Corrected count'), { target: { value: '0' } })
  screen.getByRole('button', { name: 'Save correction' }).click()
  const clear = await screen.findByRole('button', { name: 'Clear Blade owned correction' })
  expect(backend.editPlannerItem).toHaveBeenLastCalledWith({ kind: 'count', path, field: 'owned', count: 0 })
  clear.click()
  expect(backend.editPlannerItem).toHaveBeenLastCalledWith({ kind: 'count', path, field: 'owned', count: null })
})

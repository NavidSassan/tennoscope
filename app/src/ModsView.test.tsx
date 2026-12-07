import { cleanup, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it } from 'vitest'
import { ModsView } from './ModsView'
import type { ModsView as ModsViewModel } from './mods'
import fixture from './mods.fixture.json'

const view = fixture as ModsViewModel

afterEach(cleanup)

const rowNames = (table: HTMLElement) => within(table).getAllByRole('rowheader').map(cell => cell.firstChild?.textContent)

describe('ModsView', () => {
  it('says the view is not computed rather than showing an empty plan', () => {
    render(<ModsView view={{ ...view, available: false, missing: [] }} rows={8}/>)
    expect(screen.getByRole('heading', { name: 'Mods not computed yet' })).toBeInTheDocument()
    expect(screen.queryByRole('table')).toBeNull()
  })

  it('identifies a card with no known source instead of leaving Where blank', () => {
    render(<ModsView view={{ ...view, missing: [{ ...view.missing[0], summary: null }] }} rows={8}/>)
    expect(within(screen.getByRole('table', { name: 'Missing mods' })).getByText('No known source')).toBeInTheDocument()
  })

  it('opens on the augments for your Warframes, cut to the tab\'s rows', async () => {
    render(<ModsView view={view} rows={8}/>)
    const table = screen.getByRole('table', { name: 'Missing mods' })
    expect(rowNames(table)).toEqual(['Antimatter Mine', 'Tear Gas', 'Sapping Reach', 'Defiled Reckoning', 'Discharge Strike', 'Push & Pull', 'Shield Overload', 'Signal Flare'])
    expect(within(table).getByText('Augment · Nova, Nova Prime')).toBeInTheDocument()
    expect(within(table).getByText('Conclave, Tempest: 100% · 400p')).toBeInTheDocument()
    await userEvent.click(screen.getByRole('button', { name: 'Show all 10' }))
    expect(rowNames(screen.getByRole('table', { name: 'Missing mods' }))).toHaveLength(10)
    await userEvent.selectOptions(screen.getByRole('combobox', { name: 'Card type' }), 'all')
    expect(screen.getByRole('button', { name: 'Show all 16' })).toBeInTheDocument()
  })

  it('shows what ranking the equipped mods up costs against the wallet', async () => {
    render(<ModsView view={view} rows={8}/>)
    await userEvent.click(screen.getByRole('button', { name: /^To rank up/ }))
    expect(screen.getByText(/To finish all, against what the sync of 6 Dec 2026 read: 1,180 of 12,000 Endo held · 56,994 of 3,500,000 credits held · not counted: 3 equipped mods with an unknown max rank/)).toBeInTheDocument()
    const first = within(screen.getByRole('table', { name: 'Equipped mods below max rank' })).getAllByRole('row')[1]
    expect(first).toHaveTextContent('Suppress1/3160 Endo · 2,898 credits')
  })

  it('never says every equipped mod is maxed while some could not be judged', async () => {
    render(<ModsView view={{ ...view, upgrades: [], upgrades_unknown: 0, equipped_unknown: 4 }} rows={8}/>)
    await userEvent.click(screen.getByRole('button', { name: /^To rank up/ }))
    expect(screen.queryByText('Every equipped mod is at max rank.')).toBeNull()
    expect(screen.getByText('No equipped mod is known to be below max rank. Not counted: 4 mods whose equipped count is unknown.')).toBeInTheDocument()
    cleanup()
    render(<ModsView view={{ ...view, upgrades: [], upgrades_unknown: 0, equipped_unknown: 0 }} rows={8}/>)
    await userEvent.click(screen.getByRole('button', { name: /^To rank up/ }))
    expect(screen.getByText('Every equipped mod is at max rank.')).toBeInTheDocument()
  })

  it('lists arcanes short of max rank first', async () => {
    render(<ModsView view={view} rows={20}/>)
    await userEvent.click(screen.getByRole('button', { name: /^Arcanes/ }))
    const table = screen.getByRole('table', { name: 'Arcanes' })
    expect(rowNames(table)[0]).toBe('Primary Merciless')
    expect(within(table).getAllByRole('row')[1]).toHaveTextContent('11/21 copies · rank 3 of 5 reachable now')
    expect(within(table).getByText('Spare')).toBeInTheDocument()
    expect(within(table).getByText('Ready to fuse')).toBeInTheDocument()
  })
})

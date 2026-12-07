import { cleanup, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

const api = vi.hoisted(() => ({ getDuoView: vi.fn(), exportDuoNeeds: vi.fn(), importDuoNeeds: vi.fn(), clearDuoPartner: vi.fn() }))
vi.mock('./planner', async importOriginal => ({ ...await importOriginal<typeof import('./planner')>(), ...api }))
const clipboard = vi.hoisted(() => ({ writeText: vi.fn(() => Promise.resolve()) }))
vi.mock('@tauri-apps/plugin-clipboard-manager', () => clipboard)

import { DuoPanel } from './DuoPanel'
import type { DuoView } from './planner'

const NEEDS = '{"format":"tennoscope-duo-needs","version":1,"parts":["/Lotus/Weapons/Tenno/Pistol/BroncoPrimeBarrel"]}'

const alone: DuoView = { partner: null, relics: [] }
const together: DuoView = {
  partner: { parts: 12, imported_at: 1796583274 },
  relics: [
    {
      path: '/Lotus/Types/Game/Projections/T1VoidProjectionStyanaxPrimeABronze', name: 'Lith Q3', held: [1, 0, 2, 0], refinement: 2,
      score: 0.37, mine: 0.2, partner: 0.17,
      rewards: [
        { path: '/Lotus/A', name: 'Bronco Prime Blueprint', mine: true, partner: true, pick_mine: false, pick_partner: true },
        { path: '/Lotus/B', name: 'Gyre Prime Blueprint', mine: true, partner: false, pick_mine: true, pick_partner: false },
        { path: '/Lotus/C', name: 'Paris Prime String', mine: false, partner: true, pick_mine: false, pick_partner: false },
      ],
    },
    {
      path: '/Lotus/Types/Game/Projections/T4VoidProjectionMagNovaVaultBBronze', name: 'Axi A5', held: [1, 0, 0, 0], refinement: 0,
      score: 0.11, mine: 0.11, partner: 0,
      rewards: [{ path: '/Lotus/D', name: 'Akvasto Prime Link', mine: true, partner: false, pick_mine: true, pick_partner: false }],
    },
  ],
}

beforeEach(() => {
  for (const fn of Object.values(api)) fn.mockReset()
  clipboard.writeText.mockClear()
})
afterEach(cleanup)

describe('the duo panel', () => {
  it('copies my needs as the file my partner imports', async () => {
    api.getDuoView.mockResolvedValue(alone)
    api.exportDuoNeeds.mockResolvedValue(NEEDS)
    render(<DuoPanel/>)
    await userEvent.click(await screen.findByRole('button', { name: 'Copy my needs' }))
    expect(clipboard.writeText).toHaveBeenCalledWith(NEEDS)
    expect(await screen.findByRole('status')).toHaveTextContent('Copied')
    expect(screen.queryByRole('table')).toBeNull()
  })

  it('imports a pasted file and ranks my relics for both of us', async () => {
    api.getDuoView.mockResolvedValue(alone)
    api.importDuoNeeds.mockResolvedValue(together)
    render(<DuoPanel/>)
    const field = await screen.findByRole('textbox', { name: "Partner's needs" })
    await userEvent.click(field)
    await userEvent.paste(NEEDS)
    await userEvent.click(screen.getByRole('button', { name: 'Import' }))
    expect(api.importDuoNeeds).toHaveBeenCalledWith(NEEDS)

    const table = await screen.findByRole('table', { name: 'Relics for both of you' })
    const rows = within(table).getAllByRole('row').slice(1)
    expect(rows.map(row => within(row).getByRole('rowheader').textContent)).toEqual(['Lith Q3', 'Axi A5'])
    expect(rows[0]).toHaveTextContent('Flawless')
    expect(rows[0]).toHaveTextContent('20%')
    expect(rows[0]).toHaveTextContent('17%')
    // Which card each of us takes, then what else either of us could use.
    const label = (name: string) => within(rows[0]).getByText(name).closest('li')?.querySelector('em')?.textContent
    expect(label('Bronco Prime Blueprint')).toBe('Partner takes, also for you')
    expect(label('Gyre Prime Blueprint')).toBe('You take')
    expect(label('Paris Prime String')).toBe('also for partner')
    expect(within(rows[1]).getByText('Akvasto Prime Link').closest('li')).toHaveTextContent('You take')
    expect(screen.getByText(/Your partner needs 12 parts/)).toBeInTheDocument()
    expect(field).toHaveValue('')
  })

  it("shows the backend's reason when a file is refused, and keeps the text to fix", async () => {
    api.getDuoView.mockResolvedValue(alone)
    api.importDuoNeeds.mockRejectedValue('entry 0 is not an item in the catalog')
    render(<DuoPanel/>)
    const field = await screen.findByRole('textbox', { name: "Partner's needs" })
    await userEvent.click(field)
    await userEvent.paste('{"parts":["/Lotus/TestTenno"]}')
    await userEvent.click(screen.getByRole('button', { name: 'Import' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('entry 0 is not an item in the catalog')
    expect(field).toHaveValue('{"parts":["/Lotus/TestTenno"]}')
  })

  it('ranks again when the plan changes, keeping the pasted text', async () => {
    api.getDuoView.mockResolvedValue(together)
    const { rerender } = render(<DuoPanel planRevision="goals:a"/>)
    const field = await screen.findByRole('textbox', { name: "Partner's needs" })
    await userEvent.type(field, 'half a file')
    expect(api.getDuoView).toHaveBeenCalledTimes(1)
    api.getDuoView.mockResolvedValue({ ...together, relics: [together.relics[1]] })
    rerender(<DuoPanel planRevision="goals:b"/>)
    await waitFor(() => expect(api.getDuoView).toHaveBeenCalledTimes(2))
    await waitFor(() => expect(screen.queryByText('Lith Q3')).toBeNull())
    expect(field).toHaveValue('half a file')
  })

  it('forgets the partner', async () => {
    api.getDuoView.mockResolvedValue(together)
    api.clearDuoPartner.mockResolvedValue(alone)
    render(<DuoPanel/>)
    await userEvent.click(await screen.findByRole('button', { name: 'Forget partner' }))
    expect(api.clearDuoPartner).toHaveBeenCalled()
    expect(await screen.findByText(/No partner imported/)).toBeInTheDocument()
    expect(screen.queryByRole('table')).toBeNull()
  })

  it('says why nothing can be exported before the first sync', async () => {
    api.getDuoView.mockResolvedValue(alone)
    api.exportDuoNeeds.mockRejectedValue('sync your inventory once first')
    render(<DuoPanel/>)
    await userEvent.click(await screen.findByRole('button', { name: 'Copy my needs' }))
    expect(await screen.findByRole('alert')).toHaveTextContent('sync your inventory once first')
    expect(clipboard.writeText).not.toHaveBeenCalled()
  })
})

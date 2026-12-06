import { cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { FoundryPanel } from './FoundryPanel'
import { emptyFoundryView, type FoundryView } from './foundry'

const NOW = 1_765_000_000_000
const HOUR = 3_600_000

afterEach(cleanup)

const sample: FoundryView = {
  available: true,
  builds_known: true,
  builds: [
    { recipe: '/Lotus/Types/Recipes/GaussPrimeBlueprint', result: '/Lotus/Powersuits/Gauss/GaussPrime', name: 'Gauss Prime', completes_at_ms: NOW + HOUR, ready: false },
    { recipe: '/Lotus/Types/Recipes/FormaBlueprint', result: '/Lotus/Types/Items/Forma', name: 'Forma', completes_at_ms: NOW - HOUR, ready: true },
  ],
  ready: [{
    path: '/Lotus/Powersuits/Garuda/Garuda', name: 'Garuda', credits_needed: 70_000, credits_short: 0, short: [],
    start: [{ path: '/Lotus/Types/Recipes/Garuda/GarudaSystemsBlueprint', name: 'Garuda Systems Blueprint' }],
  }],
  blocked: [{
    path: '/Lotus/Weapons/Mios', name: 'Mios', credits_needed: 35_000, credits_short: 5_000, start: [],
    short: [{ path: '/Lotus/Types/Items/MiscItems/MutagenMass', name: 'Mutagen Mass', needed: 4, held: 3, short: 1 }],
  }],
  shortfall: [{
    path: '/Lotus/Types/Items/MiscItems/MutagenMass', name: 'Mutagen Mass', needed: 4, held: 3, short: 1,
    for_items: [{ path: '/Lotus/Weapons/Mios', name: 'Mios' }], farm: '~2 runs of Deimos/Cambion Drift',
  }],
  credits: { needed: 105_000, held: 100_000, short: 5_000, for_items: [] },
  missions: {
    runs: [{ place: 'Deimos/Cambion Drift', label: 'Cambion Drift (Deimos)', count: 2, resources: [] }],
    covers: [{ path: '/Lotus/Types/Items/MiscItems/MutagenMass', name: 'Mutagen Mass' }],
    unblocks: [],
  },
}

describe('FoundryPanel', () => {
  it('opens with the one-line answer', () => {
    render(<FoundryPanel view={sample} now={NOW} />)
    const answer = screen.getByRole('heading', { level: 2 })
    expect(answer).toHaveTextContent('Forma is ready to claim; start Garuda next; Mios is short on resources')
  })

  it('marks finished builds ready on its own clock and counts the rest down', () => {
    const { rerender } = render(<FoundryPanel view={sample} now={NOW} />)
    const list = screen.getByRole('list', { name: 'In the Foundry' })
    expect(within(list).getByText('Forma').closest('li')).toHaveTextContent('Ready to claim')
    expect(within(list).getByText('Gauss Prime').closest('li')).toHaveTextContent('1h 0m')
    rerender(<FoundryPanel view={sample} now={NOW + HOUR} />)
    expect(within(list).getByText('Gauss Prime').closest('li')).toHaveTextContent('Ready to claim')
  })

  it('lists what to start, what is short, the shortfall with where to farm, and the next missions', () => {
    render(<FoundryPanel view={sample} now={NOW} />)
    expect(within(screen.getByRole('list', { name: 'Build now' })).getByText(/Garuda Systems Blueprint/)).toBeInTheDocument()
    const blocked = screen.getByRole('list', { name: 'Short on resources' })
    expect(within(blocked).getByText('Mios').closest('li')).toHaveTextContent('Mutagen Mass 3/4')
    expect(within(blocked).getByText('Mios').closest('li')).toHaveTextContent('5,000 credits')
    const farm = screen.getByRole('table', { name: 'Resources to farm' })
    expect(within(farm).getByText('~2 runs of Deimos/Cambion Drift')).toBeInTheDocument()
    expect(screen.getByText(/Credits: 5,000 short/)).toBeInTheDocument()
    expect(screen.getByText(/2× Cambion Drift \(Deimos\)/)).toBeInTheDocument()
    expect(screen.getByText(/covers Mutagen Mass/)).toBeInTheDocument()
  })

  it('says unknown Foundry contents are unknown instead of showing it empty', () => {
    render(<FoundryPanel view={{ ...sample, builds_known: false, builds: [] }} now={NOW} />)
    expect(screen.getByText('The last sync did not include the Foundry.')).toBeInTheDocument()
    expect(screen.queryByRole('list', { name: 'In the Foundry' })).not.toBeInTheDocument()
  })

  it('shows only the not-computed line before the planner runs', () => {
    render(<FoundryPanel view={emptyFoundryView()} now={NOW} />)
    expect(screen.getByRole('heading', { level: 2 })).toHaveTextContent('Foundry plan not computed yet')
    expect(screen.queryByRole('list')).not.toBeInTheDocument()
  })
})

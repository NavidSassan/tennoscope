// The README test reads a file outside Vite's root, so it needs Node; the app's tsconfig has no
// Node types and `tsc -b` (the release build) checks this file too.
/// <reference types="node" />
import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { cleanup, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it } from 'vitest'
import { AccessSelector } from './AccessSelector'
import { NETWORK_HOSTS } from './access'

afterEach(cleanup)

describe('Network hosts', () => {
  it('lists every host with its purpose and feature on the access screen', () => {
    render(<AccessSelector value="companion" onChange={() => {}}/>)
    const table = within(screen.getByRole('region', { name: 'Network hosts' })).getByRole('table')
    const rows = within(table).getAllByRole('row').slice(1).map(row =>
      within(row).getAllByRole('cell').map(cell => cell.textContent))
    expect(rows).toEqual(NETWORK_HOSTS.map(row => [row.host, row.purpose, row.feature]))
    expect(rows).toContainEqual(expect.arrayContaining(['content.warframe.com', 'Item graph']))
    expect(rows).toContainEqual(expect.arrayContaining(['drops.warframestat.us', 'Item graph']))
    expect(rows).toContainEqual(expect.arrayContaining(['wiki.warframe.com', 'Planner routes, Mods']))
    expect(rows).toContainEqual(expect.arrayContaining(['cdn.jsdelivr.net', 'Resets']))
    expect(rows).toContainEqual(expect.arrayContaining(['wiki.warframe.com', 'Resets']))
  })

  it('is mirrored in the README', () => {
    const readme = readFileSync(resolve(process.cwd(), '../README.md'), 'utf8')
    for (const { host } of NETWORK_HOSTS) expect(readme).toContain(`\`${host}\``)
  })
})

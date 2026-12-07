import { useEffect, useState } from 'react'
import { type AccessMode, getMasteryReport } from './backend'
import { stampReading } from './freshness'
import {
  DASH, ELEMENT_LABELS, type MasteryReport, type Progression, evolutionReading, gearXpLeft, laneReading,
  nodeOpen, rankReading, sourceLabel, stateLabel, xp, xpLeft,
} from './progression'

type Load = { kind: 'loading' } | { kind: 'failed'; message: string } | { kind: 'loaded'; report: MasteryReport }

/** F11's report on the Mastery tab. It is hidden below Full access, and always names the sync it
 * reads: the tab never syncs, so what it shows is only as fresh as the last inventory refresh.
 * A refresh (`syncedAt`) or a mode change reloads it, and a load still in flight from before the
 * change is dropped: a report read under Full never lands after a drop to Companion. */
export function MasteryReportPanel({ accessMode, syncedAt }: { accessMode: AccessMode | null; syncedAt: number | null | undefined }) {
  const [load, setLoad] = useState<Load>({ kind: 'loading' })
  const [attempt, setAttempt] = useState(0)
  useEffect(() => {
    let live = true
    setLoad({ kind: 'loading' })
    getMasteryReport()
      .then(report => { if (live) setLoad({ kind: 'loaded', report }) })
      .catch((error: unknown) => { if (live) setLoad({ kind: 'failed', message: String(error) }) })
    return () => { live = false }
  }, [accessMode, syncedAt, attempt])

  if (load.kind === 'loading') return null
  if (load.kind === 'failed') return <section className="progress-report" aria-label="Mastery progress">
    <p className="progress-note" role="status">Mastery progress is unavailable: {load.message}</p>
  </section>
  const { report } = load
  if (report.state === 'needs_full') return null
  if (report.state === 'no_sync') return <section className="progress-report" aria-label="Mastery progress">
    <p className="progress-note" role="status">Mastery progress appears after the next inventory refresh under Full access.</p>
  </section>
  if (report.state === 'no_planner_file') return <section className="progress-report" aria-label="Mastery progress">
    <p className="progress-note" role="status">Mastery progress needs the planner file, which didn't open. Diagnostics says why.</p>
  </section>
  if (report.state === 'planner_unreadable') return <section className="progress-report" aria-label="Mastery progress">
    <p className="progress-note" role="status">Mastery progress needs the planner file, which couldn't be read. Restart TennoScope; Diagnostics says why.</p>
  </section>
  if (report.state === 'no_graph') return <section className="progress-report" aria-label="Mastery progress">
    <p className="progress-note" role="status">Mastery progress waits for the item data, which is still loading.</p>
    <div><button type="button" className="stamp" onClick={() => setAttempt(value => value + 1)}>Try again</button></div>
  </section>
  return <ProgressReport observedAt={report.observed_at} report={report.report}/>
}

function ProgressReport({ observedAt, report }: { observedAt: number; report: Progression }) {
  const reading = rankReading(report.rank)
  const age = stampReading(String(observedAt))
  const levelThese = report.gear.filter(line => line.state === 'leveling')
  const unknownGear = report.gear.filter(line => line.state === 'unknown').length
  const chartKnown = report.star_chart.some(node => node.done !== null)
  const openNodes = report.star_chart.filter(nodeOpen)
  const openQuests = report.quests.filter(quest => quest.done !== true)

  return <section className="progress-report" aria-label="Mastery progress">
    <p className="progress-note" data-testid="progress-age">
      From the inventory read {age ? <time dateTime={new Date(observedAt * 1000).toISOString()} title={age.exact}>{age.relative}</time> : DASH}. This tab doesn't sync: refresh the inventory to update it.
    </p>

    <div className="assay-band progress-band">
      <div className="band-cell rank"><span className="band-figure">{reading.rank}</span><span className="band-label">Mastery Rank</span></div>
      <div className="band-cell next"><span className="band-figure progress-figure">{reading.next}</span><span className="band-label">Next rank</span></div>
      <div className="band-cell earned"><span className="band-figure progress-figure">{reading.earned}</span><span className="band-label">Mastery XP earned</span>
        {report.rank.missing.length > 0 && <p className="band-note">Unknown until the inventory reports: {report.rank.missing.join(', ')}</p>}
      </div>
    </div>

    <details open>
      <summary>Sources</summary>
      <table className="progress-table">
        <thead><tr><th scope="col">Source</th><th scope="col">Done</th><th scope="col">XP left</th></tr></thead>
        <tbody>{report.sources.map(source => <tr key={source.source}>
          <th scope="row">{sourceLabel(source.source)}</th>
          <td>{source.done} / {source.total}{source.unknown > 0 && <small> ({source.unknown} unknown)</small>}</td>
          <td>{xpLeft(source)}</td>
        </tr>)}</tbody>
      </table>
    </details>

    <details open>
      <summary>Level these ({levelThese.length})</summary>
      {levelThese.length === 0
        ? <p className="progress-note">Nothing held is waiting to be ranked.</p>
        : <table className="progress-table">
          <thead><tr><th scope="col">Item</th><th scope="col">Source</th><th scope="col">Rank</th><th scope="col">XP left</th></tr></thead>
          <tbody>{levelThese.map(line => <tr key={line.path}>
            <th scope="row">{line.name}</th>
            <td>{sourceLabel(line.source)}</td>
            <td>{line.rank ?? DASH} / {line.max_rank}</td>
            <td>{gearXpLeft(line)}</td>
          </tr>)}</tbody>
        </table>}
      {unknownGear > 0 && <p className="progress-note">{unknownGear} more item{unknownGear === 1 ? '' : 's'} can't be read as mastered or not until the inventory reports their XP.</p>}
    </details>

    <details>
      <summary>Star chart ({chartKnown ? `${openNodes.length} open` : 'unknown'})</summary>
      {!chartKnown
        ? <p className="progress-note">The inventory hasn't reported star chart progress.</p>
        : <table className="progress-table">
          <thead><tr><th scope="col">Node</th><th scope="col">Normal</th><th scope="col">Steel Path</th><th scope="col">XP each</th></tr></thead>
          <tbody>{openNodes.map(node => <tr key={node.tag}>
            <th scope="row">{node.name}, {node.system}{node.junction ? ' (junction)' : ''}</th>
            <td>{laneReading(node.done)}</td>
            <td>{laneReading(node.steel_path)}</td>
            <td>{xp(node.xp)}</td>
          </tr>)}</tbody>
        </table>}
    </details>

    <details>
      <summary>Kuva, Tenet and Coda weapons</summary>
      <table className="progress-table">
        <thead><tr><th scope="col">Weapon</th><th scope="col">State</th><th scope="col">Element</th><th scope="col">Bonus</th></tr></thead>
        <tbody>{report.nemesis_weapons.map(line => <tr key={line.path}>
          <th scope="row">{line.name}</th>
          <td>{stateLabel(line.state)}</td>
          <td>{line.element ? ELEMENT_LABELS[line.element] : DASH}</td>
          <td>{line.bonus_pct === null ? DASH : `${line.bonus_pct.toFixed(1)}%`}</td>
        </tr>)}</tbody>
      </table>
      <ul className="progress-list" aria-label="Progenitors">{report.progenitors.map(line => <li key={line.element}>
        <b>{ELEMENT_LABELS[line.element]}</b>: {line.frames.map(frame => `${frame.name}${frame.held ? '' : ' (not held)'}`).join(', ')}
      </li>)}</ul>
    </details>

    <details>
      <summary>Archon shards</summary>
      <table className="progress-table">
        <thead><tr><th scope="col">Shard</th><th scope="col">Held</th><th scope="col">Installed</th></tr></thead>
        <tbody>{report.archon_shards.map(line => <tr key={line.path}>
          <th scope="row">{line.name}</th>
          <td>{line.held}</td>
          <td>{line.installed ?? DASH}</td>
        </tr>)}</tbody>
      </table>
      {(report.archon_shards_unknown_colour ?? 0) > 0 && <p className="progress-note">{report.archon_shards_unknown_colour} installed shard{report.archon_shards_unknown_colour === 1 ? '' : 's'} of unknown colour: installed counts are at least these.</p>}
    </details>

    <details>
      <summary>Incarnon</summary>
      <table className="progress-table">
        <thead><tr><th scope="col">Genesis</th><th scope="col">Held</th><th scope="col">Installed</th><th scope="col">Evolution</th></tr></thead>
        <tbody>{report.incarnon.map(line => <tr key={line.path}>
          <th scope="row">{line.name}</th>
          <td>{line.genesis_held}</td>
          <td>{line.installed === null ? DASH : line.installed ? 'Yes' : 'No'}</td>
          <td>{evolutionReading(line.evolution)}</td>
        </tr>)}</tbody>
      </table>
    </details>

    <details>
      <summary>Helminth</summary>
      {report.helminth === null
        ? <p className="progress-note">The inventory hasn't reported what the Helminth has subsumed.</p>
        : <ul className="progress-list">
          <li><b>Subsumed</b>: {report.helminth.subsumed.length} of {report.helminth.subsumable}{report.helminth.subsumed.length > 0 && ` · ${report.helminth.subsumed.map(frame => frame.name).join(', ')}`}</li>
          <li><b>Feed next</b>: {report.helminth.feed_next.map(frame => frame.name).join(', ') || DASH}</li>
          <li><b>Keep, don't sell</b>: {report.helminth.keep.map(frame => frame.name).join(', ') || DASH}</li>
        </ul>}
      <h3 className="column-head">Stored resources</h3>
      {report.helminth_resources === null
        ? <p className="progress-note">The inventory hasn't reported stored Helminth resources.</p>
        : report.helminth_resources.length === 0
          ? <p className="progress-note">No stored resources reported.</p>
          : <ul className="progress-list">{report.helminth_resources.map(resource => <li key={resource.path}>
            <b>{resource.name}</b>: {xp(resource.amount)}
          </li>)}</ul>}
    </details>

    <details>
      <summary>Intrinsics and quests</summary>
      <ul className="progress-list">{report.intrinsics.map(line => <li key={line.key}>
        <b>{line.school === 'railjack' ? 'Railjack' : 'Drifter'} {line.name}</b>: {line.rank ?? DASH} / {line.max_rank}
      </li>)}</ul>
      <ul className="progress-list" aria-label="Quests not done">{openQuests.map(quest => <li key={quest.path}>
        {quest.name}{quest.done === null ? ` (${DASH})` : ''}
      </li>)}</ul>
    </details>
  </section>
}

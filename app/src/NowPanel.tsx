import { useEffect, useState } from 'react'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { EmptyState } from './EmptyState'
import { elapsed, getNowFeed, liveEntries, NOW_FEED_UPDATED, timeLeft, type NowFeed, type PlanUnavailable } from './nowFeed'

/** Lines shown before "Show all": the best few, so the plan below stays on the first screen. */
const NOW_ROWS = 4

/** How often the countdowns move. The feed itself is re-read only when the worldstate is. */
const TICK_MS = 30_000

const unavailableTitle: Record<PlanUnavailable, string> = {
  no_planner_file: 'The planner file is not open',
  no_sync: 'No inventory synced into the planner yet',
  no_graph: 'Item data is still loading',
  planner_unreadable: 'The planner file could not be read',
}

/** What the live worldstate offers for the goal right now (F8). Expiries are absolute, so the
 * list counts down and drops what has ended between fetches, offline included. It is read again
 * when the worldstate is, when a sync lands, when a source the plan reads (item data) changes, and
 * when the plan itself does (`planRevision`: the goals and settings the feed is matched against). */
export function NowPanel({ snapshotAt, sourcesRevision = '', planRevision = '' }: { snapshotAt: number | null; sourcesRevision?: string; planRevision?: string }) {
  const [feed, setFeed] = useState<NowFeed | null>(null)
  const [now, setNow] = useState(() => new Date())
  const [all, setAll] = useState(false)

  useEffect(() => {
    let active = true
    let unlisten: UnlistenFn | undefined
    const refresh = () => {
      getNowFeed()
        .then(next => { if (active) { setFeed(next); setNow(new Date()) } })
        .catch(() => { if (active) setFeed(null) })
    }
    refresh()
    void listen(NOW_FEED_UPDATED, refresh).then(stop => {
      if (active) unlisten = stop
      else stop()
    })
    return () => { active = false; unlisten?.() }
  }, [snapshotAt, sourcesRevision, planRevision])

  useEffect(() => {
    const timer = setInterval(() => setNow(new Date()), TICK_MS)
    return () => clearInterval(timer)
  }, [])

  if (!feed) return null
  const entries = liveEntries(feed, now)
  return <section className="plan-now" aria-labelledby="plan-now-title">
    <h2 id="plan-now-title" className="register-line">Now</h2>
    {feed.state === 'offline' && feed.freshness.fetchedAt !== null &&
      <p className="prose">Offline: counting down from the worldstate saved {elapsed(feed.freshness.fetchedAt, now)} ago. Invasions are hidden until it is live again.</p>}
    {feed.state === 'lagging' && feed.freshness.dataAt !== null &&
      <p className="prose">warframestat.us has not updated for {elapsed(feed.freshness.dataAt, now)}: timed offers still count down. Invasions are hidden until it does.</p>}
    {feed.state === 'unavailable'
      ? <EmptyState title="No worldstate yet" detail="The live worldstate has not been fetched once. It is fetched at most every 5 minutes from api.warframestat.us."/>
      : feed.unavailable
        ? <EmptyState title={unavailableTitle[feed.unavailable]} detail="The feed only shows what serves your goal, so it waits for the plan."/>
        : entries.length === 0
          ? <EmptyState title="Nothing running serves your goal" detail="Fissures, traders, invasions and weekly rotations are checked against what you still need each time the worldstate is fetched."/>
          : <>
            <ul className="plan-now-list">
              {(all ? entries : entries.slice(0, NOW_ROWS)).map((entry, index) => <li key={`${entry.kind}-${index}`} className={`plan-now-entry ${entry.kind}`}>
                <span className="plan-now-text">{entry.text}</span>
                {entry.expiresAt !== null && <span className="plan-now-left"> {timeLeft(entry.expiresAt, now)}</span>}
              </li>)}
            </ul>
            {entries.length > NOW_ROWS && <button type="button" className="stamp plan-more" onClick={() => setAll(value => !value)}><span>{all ? 'Show fewer' : `Show all ${entries.length}`}</span></button>}
          </>}
  </section>
}

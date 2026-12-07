import { useEffect, useMemo, useState } from 'react'
import { editPlannerItem, getPlannerItemSettings, type CountField, type PlannerItemEdit, type PlannerItemSettingsData } from './backend'

export function PlannerItemSettings() {
  const [data, setData] = useState<PlannerItemSettingsData | null>(null)
  const [query, setQuery] = useState('')
  const [field, setField] = useState<CountField>('owned')
  const [countText, setCountText] = useState('')
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let live = true
    getPlannerItemSettings().then(result => { if (live) setData(result) }, error => { if (live) setError(String(error)) })
    return () => { live = false }
  }, [])

  const choices = useMemo(() => {
    const items = data?.items ?? []
    const labels = new Map<string, number>()
    for (const item of items) {
      const name = item.name.toLowerCase()
      labels.set(name, (labels.get(name) ?? 0) + 1)
    }
    return items.map(item => ({ ...item, label: labels.get(item.name.toLowerCase()) === 1 ? item.name : `${item.name} — ${item.path}` }))
  }, [data])
  const names = useMemo(() => new Map(choices.map(item => [item.path, item.label])), [choices])
  const needle = query.trim()
  const path = /^\/Lotus\/[^\s#]+$/.test(needle) ? needle : choices.find(item => item.label.toLowerCase() === needle.toLowerCase())?.path
  const options = needle ? choices.filter(item => item.label.toLowerCase().includes(needle.toLowerCase())).slice(0, 40) : []
  const count = Number(countText)
  const validCount = countText !== '' && Number.isInteger(count) && count >= 0 && count <= 0xffff_ffff

  async function save(edit: PlannerItemEdit) {
    setBusy(true)
    setError(null)
    try {
      setData(await editPlannerItem(edit))
    } catch (error) {
      setError(String(error))
    } finally {
      setBusy(false)
    }
  }

  return <section aria-labelledby="planner-item-settings-title">
    <div className="procedure-head">
      <h2 id="planner-item-settings-title" className="column-head">Planner items</h2>
    </div>
    {error && <p className="error-banner" role="alert">{error}</p>}
    {data ? <div className="setting planner-item-settings">
      <p className="prose">Hide items from recommendations or replace counts used by the planner. Hidden items can still appear in recipes. Corrections stay until cleared and don’t change your collection or Warframe.</p>
      <form className="planner-item-form" onSubmit={event => {
        event.preventDefault()
        if (!busy && path && validCount) void save({ kind: 'count', path, field, count })
      }}>
        <label>Item name or game path
          <input type="search" list="planner-item-choices" value={query} onChange={event => setQuery(event.target.value)} placeholder="Search items…"/>
        </label>
        <datalist id="planner-item-choices">{options.map(item => <option key={item.path} value={item.label}/>)}</datalist>
        <button type="button" className="stamp" disabled={busy || !path || data.hidden.includes(path)} onClick={() => {
          if (path) void save({ kind: 'visibility', path, hidden: true })
        }}>Hide from planner</button>
        <label>Count to replace
          <select value={field} onChange={event => setField(event.target.value === 'building' ? 'building' : 'owned')}>
            <option value="owned">Owned</option><option value="building">Building</option>
          </select>
        </label>
        <label>Corrected count
          <input type="number" min={0} max={0xffff_ffff} step={1} value={countText} onChange={event => setCountText(event.target.value)}/>
        </label>
        <button type="submit" className="stamp" disabled={busy || !path || !validCount}>Save correction</button>
      </form>
      {field === 'building' && <p className="band-note">For a build in the Foundry, select its blueprint or part.</p>}
      <h3>Hidden items</h3>
      {data.hidden.length ? <ul className="progress-list">{data.hidden.map(path => <li key={path}>
        {names.get(path) ?? path} <button type="button" className="stamp" disabled={busy} aria-label={`Unhide ${names.get(path) ?? path}`} onClick={() => void save({ kind: 'visibility', path, hidden: false })}>Unhide</button>
      </li>)}</ul> : <p className="prose">No hidden items.</p>}
      <h3>Count corrections</h3>
      {data.corrections.length ? <ul className="progress-list">{data.corrections.map(row => <li key={`${row.path}:${row.field}`}>
        {names.get(row.path) ?? row.path} · {row.field}: {row.count.toLocaleString('en-US')}{' '}
        <button type="button" className="stamp" disabled={busy} aria-label={`Clear ${names.get(row.path) ?? row.path} ${row.field} correction`} onClick={() => void save({ kind: 'count', path: row.path, field: row.field, count: null })}>Clear</button>
      </li>)}</ul> : <p className="prose">No count corrections.</p>}
    </div> : !error && <p className="prose" role="status">Loading planner items…</p>}
  </section>
}

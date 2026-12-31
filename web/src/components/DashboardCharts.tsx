import { useEffect, useId, useRef, useState } from 'react'
import { Empty } from 'antd'
import { useTranslation } from 'react-i18next'
import { CHART_COLORS } from '../theme'
import './DashboardCharts.css'

export type Trend = { timestamp: string; requests: number }
export type ModelCount = { model_name: string; total_requests: number }

function ChartTable({ title, headers, rows }: { title: string; headers: string[]; rows: string[][] }) {
  return <table className="tokreef-chart-table">
    <caption>{title}</caption>
    <thead><tr>{headers.map(h => <th key={h} scope="col">{h}</th>)}</tr></thead>
    <tbody>{rows.map(([name, ...cells]) => <tr key={name}>
      <th scope="row">{name}</th>{cells.map((cell, i) => <td key={i}>{cell}</td>)}
    </tr>)}</tbody>
  </table>
}

function Placeholder({ text }: { text: string }) {
  return <div className="tokreef-chart-empty"><Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={text} /></div>
}

export function RequestTrend({ data }: { data: Trend[] }) {
  const { t, i18n } = useTranslation()
  const id = useId()
  const ref = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(400)
  const [active, setActive] = useState<number | null>(null)
  const points = [...data].sort((a, b) => a.timestamp.localeCompare(b.timestamp))

  useEffect(() => {
    const node = ref.current
    if (!node) return
    const observer = new ResizeObserver(([entry]) => setWidth(Math.max(180, Math.round(entry.contentRect.width))))
    observer.observe(node)
    return () => observer.disconnect()
  }, [data.length])

  if (!points.length) return <Placeholder text={t('dashboard.noTrend')} />
  const number = new Intl.NumberFormat(i18n.language)
  const compact = new Intl.NumberFormat(i18n.language, { notation: 'compact', maximumFractionDigits: 1 })
  const maximum = points.reduce((m, v) => Math.max(m, v.requests), 0)
  const unit = 10 ** Math.max(0, Math.floor(Math.log10(Math.max(1, maximum / 4))))
  const step = Math.max(1, Math.ceil(maximum / (4 * unit))) * unit
  const left = Math.max(30, compact.format(step * 4).length * 8 + 14)
  const right = width - 22
  const base = 265
  const days = points.map(p => Date.parse(p.timestamp.slice(0, 10) + 'T00:00:00Z') / 86400000)
  const range = days[days.length - 1] - days[0]
  const coords = points.map((point, i) => ({
    x: left + (right - left) * (range ? (days[i] - days[0]) / range : 0.5),
    y: base - point.requests * (base - 26) / (4 * step),
  }))

  // Draw each uninterrupted run separately. No synthetic zeroes on missing days.
  const segments: { line: string; start: number; end: number }[] = []
  coords.forEach(({ x, y }, i) => {
    if (i === 0 || days[i] - days[i - 1] > 1) {
      segments.push({ line: `M ${x} ${y}`, start: x, end: x })
    } else {
      const segment = segments[segments.length - 1]
      const mid = (x + segment.end) / 2
      segment.line += ` C ${mid} ${coords[i - 1].y} ${mid} ${y} ${x} ${y}`
      segment.end = x
    }
  })
  const last = points.length - 1
  const index = Math.min(last, active ?? last)
  const label = (i: number) => points[i].timestamp.slice(0, 10) + ' · ' + number.format(points[i].requests)
  const { x, y } = coords[index]
  let lastLabel = -Infinity

  return <div className="tokreef-trend" ref={ref}>
    <svg width="100%" height="300" viewBox={`0 0 ${width} 300`} role="slider" tabIndex={0}
      aria-label={t('dashboard.requestTrends')} aria-description={t('dashboard.exploreTrend')}
      aria-valuemin={0} aria-valuemax={last} aria-valuenow={index} aria-valuetext={label(index)}
      onFocus={() => setActive(i => i ?? last)} onBlur={() => setActive(null)}
      onPointerLeave={e => { if (e.pointerType === 'mouse' && document.activeElement !== e.currentTarget) setActive(null) }}
      onKeyDown={e => {
        const keys: Record<string, number> = { ArrowLeft: index - 1, ArrowDown: index - 1, ArrowRight: index + 1, ArrowUp: index + 1, Home: 0, End: last }
        if (e.key === 'Escape') setActive(null)
        if (Object.prototype.hasOwnProperty.call(keys, e.key)) {
          e.preventDefault()
          setActive(Math.min(last, Math.max(0, keys[e.key])))
        }
      }}>
      <defs><linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
        <stop stopColor="var(--tokreef-primary)" stopOpacity=".16" />
        <stop offset="1" stopColor="var(--tokreef-primary)" stopOpacity=".01" />
      </linearGradient></defs>
      {[0, 1, 2, 3, 4].map(k => {
        const row = base - k * (base - 26) / 4
        return <g key={k}>
          <line x1={left} x2={right} y1={row} y2={row} stroke="var(--tokreef-card-border)" strokeDasharray={k ? '3 4' : undefined} />
          <text x={left - 9} y={row + 4} textAnchor="end">{compact.format(k * step)}</text>
        </g>
      })}
      {segments.map(({ line, start, end }, i) => <g key={i}>
        <path d={line + ` L ${end} ${base} L ${start} ${base} Z`} fill={`url(#${id})`} />
        <path d={line} stroke="var(--tokreef-primary)" strokeWidth="2.3" fill="none" />
      </g>)}
      {coords.map((p, i) => {
        const show = i === last || (p.x - lastLabel >= 60 && right - p.x >= 60)
        if (show) lastLabel = p.x
        return <g key={points[i].timestamp}>
          {show && <text textAnchor="middle" x={p.x} y={base + 23}>{points[i].timestamp.slice(5, 10)}</text>}
          <circle cx={p.x} cy={p.y} r={points.length > 40 ? 1.6 : 3} fill="var(--tokreef-primary)" />
        </g>
      })}
      {active !== null && <g>
        <line x1={x} x2={x} y1={y} y2={base} stroke="var(--tokreef-primary)" strokeDasharray="3 3" />
        <circle cx={x} cy={y} r="5" stroke="white" strokeWidth="2" fill="var(--tokreef-primary)" />
      </g>}
      {coords.map((p, i) => {
        const start = i ? (p.x + coords[i - 1].x) / 2 : 0
        const end = i < last ? (p.x + coords[i + 1].x) / 2 : width
        return <rect key={i} x={start} width={end - start} height={300} fill="transparent"
          onPointerEnter={() => setActive(i)} onClick={() => setActive(i)} />
      })}
    </svg>
    {active !== null && <output className="tokreef-trend-value" style={{
      top: y < 55 ? y + 12 : y - 47, left: x, transform: `translateX(-${100 * x / width}%)`,
    }}>{label(index)}</output>}
    <ChartTable title={t('dashboard.requestTrends')} headers={[t('dashboard.date'), t('dashboard.requests')]}
      rows={points.map(p => [p.timestamp.slice(0, 10), number.format(p.requests)])} />
  </div>
}

export function ModelDistribution({ data }: { data: ModelCount[] }) {
  const { t, i18n } = useTranslation()
  const [hover, setHover] = useState<number | null>(null)
  const [selected, setSelected] = useState<number | null>(null)
  const total = data.reduce((n, m) => n + m.total_requests, 0)
  const number = new Intl.NumberFormat(i18n.language)
  const percent = new Intl.NumberFormat(i18n.language, { style: 'percent', maximumFractionDigits: 1 })
  const active = hover ?? selected
  const toggle = (i: number) => setSelected(current => current === i ? null : i)
  if (!data.length) return <Placeholder text={t('dashboard.noModels')} />
  let sum = 0
  const rows = data.map(({ model_name: name, total_requests: value }, i) => {
    const start = total ? sum / total * 100 : 0
    sum += value
    const fraction = total ? value / total : 0
    const share = fraction > 0 && fraction < .001 ? '<0.1%' : percent.format(fraction)
    return { name, value, share, start, size: fraction * 100, color: i === 0 ? 'var(--tokreef-primary)' : CHART_COLORS[i % CHART_COLORS.length] }
  })
  const current = active === null ? undefined : rows[active]
  const title = current ? current.name : t('dashboard.totalRequests')
  const count = number.format(current?.value ?? total)
  return <div className="tokreef-distribution" onKeyDown={e => {
    if (e.key === 'Escape') { setSelected(null); setHover(null) }
  }}>
    <div className="tokreef-ring">
      <svg viewBox="0 0 200 200" role="img" aria-label={t('dashboard.modelDistribution')}>
        <circle cx="100" cy="100" r="76" fill="none" stroke="var(--tokreef-canvas)" strokeWidth="38" />
        {rows.map(({ name, start, size, color }, i) => size > 0 && <circle key={name}
          cx="100" cy="100" r="76" pathLength="100" fill="none" stroke={color} strokeWidth="38"
          opacity={current && active !== i ? .26 : 1} strokeDasharray={`${size} ${100-size}`}
          strokeDashoffset={-start} transform="rotate(-90 100 100)" pointerEvents="visibleStroke"
          onPointerEnter={() => setHover(i)} onPointerLeave={() => setHover(null)} onClick={() => toggle(i)}>
          <title>{name} · {number.format(rows[i].value)} · {rows[i].share}</title>
        </circle>)}
      </svg>
      <div className="tokreef-ring-center" title={title}>
        <span>{title}</span>
        <strong style={{ fontSize: count.length > 9 ? 12 : count.length > 5 ? 16 : 22 }}>{count}</strong>
        {current && <span>{current.share}</span>}
      </div>
    </div>
    <div className="tokreef-legend" role="group" aria-label={t('dashboard.modelDistribution')}>
      {rows.map(({ name, color, value, share }, i) =>
        <button key={name} type="button" title={name} aria-pressed={selected === i} data-highlight={active === i}
          onFocus={() => setHover(i)} onBlur={() => setHover(null)}
          onPointerEnter={() => setHover(i)} onPointerLeave={() => setHover(null)} onClick={() => toggle(i)}>
          <i style={{ background: color }} /><span>{name}</span><b>{number.format(value)}</b><small>{share}</small>
        </button>)}
    </div>
    <ChartTable title={t('dashboard.modelDistribution')} headers={[t('dashboard.model'), t('dashboard.requests'), t('dashboard.share')]}
      rows={rows.map(r => [r.name, number.format(r.value), r.share])} />
  </div>
}

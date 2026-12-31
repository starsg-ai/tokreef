import React from 'react'

interface Props {
  /** Uppercase mono micro-label, e.g. "TOTAL REQUESTS" */
  label: string
  icon?: React.ReactNode
  value: React.ReactNode
  /** Optional quiet caption under the numeral */
  caption?: React.ReactNode
}

/** Pulse-style stat tile: eyebrow label + big tabular numeral. */
const StatCard: React.FC<Props> = ({ label, icon, value, caption }) => (
  <div
    style={{
      background: '#ffffff',
      border: '1px solid var(--tokreef-card-border)',
      borderRadius: 10,
      padding: '18px 20px',
      height: '100%',
    }}
  >
    <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
      {icon && <span style={{ fontSize: 14, color: 'var(--tokreef-ink-2)', display: 'inline-flex' }}>{icon}</span>}
      <span className="tokreef-eyebrow">{label}</span>
    </div>
    <div className="tokreef-num" style={{ fontSize: 30, fontWeight: 600, color: 'var(--tokreef-ink)', marginTop: 14, lineHeight: 1.1 }}>
      {value}
    </div>
    {caption != null && <div style={{ fontSize: 12.5, color: 'var(--tokreef-ink-3)', marginTop: 8 }}>{caption}</div>}
  </div>
)

export default StatCard

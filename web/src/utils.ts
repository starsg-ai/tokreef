// ── Money units ──
// Two distinct units flow through the UI:
//  1. PRICES (input_price_per_million_tokens_cents, …) are in CENTS. Use
//     formatMoney / centsToDollars / dollarsToCents (÷100 / ×100).
//  2. COSTS & QUOTAS (total_cost_cents, used_microcents,
//     amount_microcents, default_monthly_microcents, cost_cents, …) are in
//     MICRO-CENTS (1e-6 cent) — the backend stores them at micro-cent precision
//     so per-request rounding never accumulates. 1 USD = 1e8 micro-cents.
//     Use formatUsd / microcentsToDollars / dollarsToMicrocents (÷1e8 / ×1e8).
// The DB column / JSON field names still end in `_cents` for both; only the unit
// differs by context. Don't cross the wires.

const MICROCENTS_PER_UNIT = 1e8 // 1 USD/CNY = 100 cents = 1e8 micro-cents

// PRICE formatter (cents → currency amount).
export const formatMoney = (cents: number, currency = 'USD') => {
  const symbol = currencySymbol(currency)
  const safe = Number.isFinite(cents) ? cents : 0
  return `${symbol}${(safe / 100).toFixed(2)}`
}

// COST/QUOTA formatter (micro-cents → USD amount). Hard-codes '$'.
export const formatUsd = (microcents: number) => {
  const safe = Number.isFinite(microcents) ? microcents : 0
  return `$${(safe / MICROCENTS_PER_UNIT).toFixed(2)}`
}

// COST/QUOTA formatter, currency-aware (micro-cents → amount with ¥/$ symbol).
// Use for per-record costs whose native currency varies (e.g. usage tables).
// Show six decimal places because sub-cent calls would round to 0.00.
export const formatMoneyMicro = (microcents: number, currency = 'USD') => {
  const symbol = currency === 'CNY' ? '¥' : '$'
  const safe = Number.isFinite(microcents) ? microcents : 0
  return `${symbol}${(safe / MICROCENTS_PER_UNIT).toFixed(6)}`
}

export const formatNum = (n: number) => n?.toLocaleString() ?? '-'

// Display ancestor-first memberships and fall back to users.department for older records.
export type OrgNodeBrief = { id: string; code: string; name: string }
export const orgNodeText = (nodes?: OrgNodeBrief[], fallback?: string | null) =>
  nodes?.length ? nodes.map((n) => n.name).join('、') : fallback || '-'

// PRICE helpers (cents).
export const centsToDollars = (cents: number) => Number((cents / 100).toFixed(2))
export const dollarsToCents = (dollars: number) => Math.round(dollars * 100)

// COST/QUOTA helpers (micro-cents).
export const microcentsToDollars = (microcents: number) =>
  Number((microcents / MICROCENTS_PER_UNIT).toFixed(2))
export const dollarsToMicrocents = (dollars: number) => Math.round(dollars * MICROCENTS_PER_UNIT)

// Display-currency helpers.
export const currencySymbol = (currency = 'USD') => {
  if (!currency || currency === 'USD') return '$'
  return currency === 'CNY' ? '¥' : currency + ' '
}
// Quota input conversions (display-currency amount ↔ USD amount) using the rate.
const safeRate = (rate: number) => (Number.isFinite(rate) && rate > 0 ? rate : 7)
export const displayToUsdDollars = (amount: number, currency: string, rate: number) =>
  currency === 'CNY' ? amount / safeRate(rate) : amount
export const usdToDisplayDollars = (amount: number, currency: string, rate: number) =>
  currency === 'CNY' ? amount * safeRate(rate) : amount

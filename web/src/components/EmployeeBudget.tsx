import { useEffect, useState } from 'react'
import { Alert, Button, DatePicker, Divider, InputNumber, List, Popconfirm, Select, Space, Tag, message } from 'antd'
import { useTranslation } from 'react-i18next'
import { orgQuotaApi as api, publicApi } from '../api'
import { adminRole } from '../permissions'
import { dollarsToMicrocents, formatUsd, microcentsToDollars, type OrgNodeBrief } from '../utils'
import ModelConfigModal, { type ModelConfigApi } from './org/ModelConfigModal'

const modelApi: ModelConfigApi = {
  getUserModels: id => api.getUserModels(id).then(r => r.data.models),
  addUserModel: (id, name) => api.addUserModel(id, name).then(() => undefined),
  removeUserModel: (id, name) => api.removeUserModel(id, name).then(() => undefined),
  listPresets: () => api.listPresets().then(r => r.data.presets),
  applyPreset: (id, preset) => api.applyPreset(id, preset).then(() => undefined),
}

type Grant = {
  id: string; category: string; status: string; source_org_node_id: string | null
  amount_microcents: number; used_microcents: number; valid_from?: string; valid_to?: string
  effective: boolean; scheduled: boolean
}

export default function EmployeeBudget({ user, refresh }: { user: any; refresh: () => Promise<void> }) {
  const { t } = useTranslation()
  const [grants, setGrants] = useState<Grant[]>()
  const [failed, setFailed] = useState(false)
  const [busy, setBusy] = useState(false)
  const [models, setModels] = useState([])
  const [open, setOpen] = useState(false)
  const [source, setSource] = useState('')
  const [amount, setAmount] = useState<number | null>(null)
  const [topup, setTopup] = useState(false)
  const [expiry, setExpiry] = useState<string>()
  const [next, setNext] = useState(true)
  const nodes: OrgNodeBrief[] = user.org_nodes || []
  const label = (id: string | null) => id ? nodes.find(n => n.id === id)?.name || id : t('budget.direct')
  useEffect(() => {
    Promise.all([api.listGrants('user', user.id), publicApi.listModels()]).then(([list, catalog]) => {
      setGrants(list.data.grants.filter((g: Grant) => g.status !== 'frozen'))
      setModels(catalog.data.models)
    }).catch(() => setFailed(true))
  }, [user.id])
  if (failed) return <Alert type="error" message={t('budget.failed')} />
  if (!grants) return null
  const current = grants.filter(g => g.category === 'base' && g.effective)
  const old = topup ? undefined : current.find(g => g.source_org_node_id === (source || null))
  const pending = grants.find(g => g.category === 'base' && g.scheduled)
  const combine = !topup && !old && current.some(g => !!g.source_org_node_id !== !!source)
  const takeover = combine && source && next
  const value = dollarsToMicrocents(amount ?? 0)
  const oldAmount = old?.amount_microcents ?? 0
  const used = old?.used_microcents ?? 0
  const total = user.quota.amount_microcents - oldAmount + value
  const remaining = user.quota.remaining_microcents - Math.max(0, oldAmount - used) + Math.max(0, value - used)
  const save = async (operation: () => Promise<unknown>) => {
    setBusy(true)
    try { await operation(); await refresh() }
    catch { message.error(t('budget.error')) }
    finally { setBusy(false) }
  }
  const allocate = (transition: string, node = source) => save(() => api.allocate({
    owner_type: 'user', owner_id: user.id, source_org_node_id: node || null,
    amount_microcents: transition === 'cancel' ? 0 : value, transition,
    ...(topup && transition !== 'cancel' ? { category: 'topup', valid_to: expiry } : {}),
  }))
  const superAdmin = adminRole() === 'super_admin'
  return <>
    <Divider />
    <List dataSource={grants} renderItem={g => <List.Item><Space wrap>
      <Tag>{label(g.source_org_node_id)}</Tag>
      {g.category === 'topup' && <Tag>{t('orgQuota.topupAction')}</Tag>}
      {formatUsd(g.amount_microcents)} · {t('users.currentUsed')} {formatUsd(g.used_microcents)}
      {g.scheduled && <Tag color="blue">{t('budget.pending')} {g.valid_from}</Tag>}
      {g.valid_to && <span>→ {g.valid_to}</span>}
      {!g.effective && !g.scheduled && <Tag color="orange">{t('budget.expired')}</Tag>}
      {superAdmin && g.category === 'topup' && <Popconfirm title={t('budget.void')} onConfirm={() => save(() => api.voidGrant(g.id))}>
        <Button danger size="small">{t('budget.void')}</Button>
      </Popconfirm>}
    </Space></List.Item>} />
    {superAdmin && (pending ?
      <Popconfirm title={t('budget.cancel')} onConfirm={() => allocate('cancel', pending.source_org_node_id!)}>
        <Button loading={busy}>{t('budget.cancel')}</Button>
      </Popconfirm> :
      <Space wrap>
        <Select aria-label={t('budget.source')} style={{ minWidth: 150 }} value={source}
          options={['', ...nodes.map(n => n.id)].map(value => ({ value, label: label(value) }))}
          onChange={id => { setSource(id); setNext(true); setAmount(null) }} />
        <Select value={topup ? 'topup' : 'base'} onChange={type => { setExpiry(undefined); setTopup(type === 'topup'); setAmount(null) }}
          options={[{ value: 'base', label: t('budget.adjust') }, { value: 'topup', label: t('orgQuota.topupAction') }]} />
        {topup && <DatePicker showTime placeholder={t('orgQuota.validTo')}
          onChange={date => setExpiry(date?.format('YYYY-MM-DDTHH:mm:ss'))} />}
        <InputNumber prefix="$"  min={0} precision={2} max={90071992} value={amount}
          placeholder={String(microcentsToDollars(oldAmount))} onChange={setAmount} />
        {combine && source && <Select value={next ? 'next' : 'stack'} onChange={v => setNext(v === 'next')}
          options={['next', 'stack'].map(value => ({ value, label: t('budget.' + value) }))} />}
        <Popconfirm title={takeover ? t('budget.future', { amount: formatUsd(value) })
          : t('budget.preview', { total: formatUsd(total), remaining: formatUsd(remaining) })}
          okText={t('budget.save')} onConfirm={() => allocate(takeover ? 'next_period' : combine ? 'stack' : 'standard')}>
          <Button disabled={amount === null || (!old && !value) || (topup && !expiry)} loading={busy} type="primary">
            {t(topup ? 'orgQuota.topupAction' : takeover ? 'budget.next' : combine ? 'budget.stack' : 'budget.adjust')}
          </Button>
        </Popconfirm>
      </Space>)}
    <Button type="link" onClick={() => setOpen(true)}>{t('budget.models')}</Button>
    <ModelConfigModal open={open} target={user} api={modelApi} enabledModels={models} onClose={() => setOpen(false)} />
  </>
}

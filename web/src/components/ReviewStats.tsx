import { useState } from 'react'
import { Button, Card, DatePicker, Space, Table, Tag, message } from 'antd'
import { useTranslation } from 'react-i18next'
import api from '../api/client'

const rate = (counts: Record<string, number>) => counts.observed_requests
  ? (100 * counts.would_block / counts.observed_requests).toFixed(2) + '%'
  : '—'

type Row = { day: string; model: string; reviewer: string; totals: Record<string, number> }
export default function ReviewStats() {
  const { t } = useTranslation()
  const [rows, setRows] = useState<Row[]>()
  const [range, setRange] = useState<string[]>([])
  const [loading, setLoading] = useState(false)
  const label = (k: string) => t('review.' + k)
  const load = async () => {
    setLoading(true)
    try {
      const res = await api.get('/review-stats', { params: { start: range[0] || undefined, end: range[1] || undefined } })
      setRows(res.data.rows)
    } catch { message.error(t('common.failed')) } finally { setLoading(false) }
  }
  const data = rows?.filter(r => r.model !== '[preview]') || []
  const total = (k: string) => data.reduce((n,r) => n + r.totals[k],0)
  const observed = total('observed_requests')
  const flagged = total('would_block')
  return <Card title={label('stats')} style={{ marginTop: 16 }}>
    <Space wrap>
      <DatePicker.RangePicker onChange={(_,dates) => {setRange(dates);setRows(undefined)}} />
      <Button onClick={load} loading={loading}>{label('load')}</Button>
      {rows && <>
        <Tag>{label('requests')} {total('requests')}</Tag>
        <Tag>{label('blocked')} {total('blocked')} ({total('requests') ? (100*total('blocked')/total('requests')).toFixed(1) : 0}%)</Tag>
        <Tag>{label('observed_requests')} {observed}</Tag>
        <Tag color={flagged ? 'orange' : 'default'}>{label('would_block')} {flagged}</Tag>
        <Tag>{label('wouldRate')} {rate({ observed_requests: observed, would_block: flagged })}</Tag>
        <Tag>{label('skipped_requests')} {total('skipped_requests')}</Tag>
        <Tag>{label('calls')} {total('calls')}</Tag>
        <Tag>{label('cost')} ${(total('cost_usd_microcents') / 1e8).toFixed(8)}</Tag>
      </>}
    </Space>
    {rows && <>
      <p>{label('statsHint')}</p>
      <Table size="small" scroll={{ x: 2230 }} dataSource={rows} rowKey={r => JSON.stringify([r.day,r.model,r.reviewer])} columns={[
        ...['day','model','reviewer'].map(k => ({title:label(k),dataIndex:k,key:k})),
        ...['requests','allowed','blocked','observed_requests','would_block'].map(k =>
          ({title:label(k), dataIndex:['totals',k], key:k})),
        {title:label('wouldRate'), key:'wouldRate', render:(_,r) => rate(r.totals)},
        ...['skipped_requests','unclear','failures','rechecks','calls','input_tokens','output_tokens','unknown_cost_calls'].map(k =>
          ({title:label(k), dataIndex:['totals',k], key:k})),
        {title:label('cost'), render:(_,r) => (r.totals.cost_usd_microcents/1e8).toFixed(8)},
        {title:label('mean'), render:(_,r) => r.totals.requests ? (r.totals.duration_ms/r.totals.requests).toFixed(1) : '—'}
      ]} />
    </>}
  </Card>
}

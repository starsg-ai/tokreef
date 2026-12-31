import DispatchReview from '../components/DispatchReview'
import React, { useEffect, useState } from 'react'
import { Card, Table, Button, Input, DatePicker, Space, Typography, message, Select, Tag } from 'antd'
import { DownloadOutlined, SearchOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { usageApi, modelApi } from '../api'
import { formatMoneyMicro, formatNum } from '../utils'

const { Title } = Typography
const { RangePicker } = DatePicker

const UsagePage: React.FC = () => {
  const { t } = useTranslation()
  const [records, setRecords] = useState<any[]>([])
  const [total, setTotal] = useState(0)
  const [loading, setLoading] = useState(false)
  const [page, setPage] = useState(1)
  const [pageSize, setPageSize] = useState(20)
  const [search, setSearch] = useState('')
  const [settlement, setSettlement] = useState<string>()
  const [modelFilter, setModelFilter] = useState<string | undefined>(undefined)
  const [models, setModels] = useState<any[]>([])
  const [dateRange, setDateRange] = useState<[string, string] | null>(null)

  useEffect(() => {
    modelApi.list().then(res => setModels(res.data.models || [])).catch(() => {})
  }, [])

  useEffect(() => { loadUsage() }, [page, pageSize])

  const loadUsage = async () => {
    setLoading(true)
    try {
      const params: any = { page, page_size: pageSize }
      if (search) params.search = search
      if (settlement) params.settlement_status = settlement
      if (modelFilter) params.model_name = modelFilter
      if (dateRange) { params.start = dateRange[0]; params.end = dateRange[1] }
      const res = await usageApi.list(params)
      setRecords(res.data.records)
      setTotal(res.data.total)
    } catch {} finally {
      setLoading(false)
    }
  }

  const EXPORT_LIMIT = 100000

  const handleExport = async () => {
    try {
      const params: any = {}
      if (search) params.search = search
      if (settlement) params.settlement_status = settlement
      if (modelFilter) params.model_name = modelFilter
      if (dateRange) { params.start = dateRange[0]; params.end = dateRange[1] }
      const countRes = await usageApi.list({ ...params, page: 1, page_size: 1 })
      const count = countRes.data.total || 0
      if (count > EXPORT_LIMIT) {
        message.warning(t('usage.exportTooLarge', { count: count.toLocaleString() }))
        return
      }
      const res = await usageApi.exportCsv(params)
      const url = URL.createObjectURL(new Blob([res.data]))
      const a = document.createElement('a')
      a.href = url; a.download = 'usage_export.csv'; a.click()
      URL.revokeObjectURL(url)
    } catch {
      message.error(t('usage.exportFailed'))
    }
  }

  return (
    <Card>
      <div style={{ display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12, marginBottom: 16 }}>
        <Title level={4} style={{ margin: 0 }}>{t('usage.title')}</Title>
        <Space wrap>
          <DispatchReview />
          <Input
            prefix={<SearchOutlined style={{ color: 'rgba(0,0,0,0.25)' }} />}
            placeholder={t('usage.searchPlaceholder')}
            value={search}
            onChange={e => setSearch(e.target.value)}
            onPressEnter={() => { if (page === 1) loadUsage(); else setPage(1) }}
            style={{ width: 200 }}
            allowClear
          />
          <Select
            allowClear
            placeholder={t('usage.filterModel')}
            value={modelFilter}
            onChange={v => setModelFilter(v)}
            style={{ width: 200 }}
            options={models.map(m => ({ label: m.model_name, value: m.model_name }))}
          />
          <Select
            allowClear
            aria-label={t('usage.settlement')}
            placeholder={t('usage.settlement')}
            value={settlement}
            style={{ width: 186 }}
            options={['review', 'settled', 'no_charge', 'historical'].map(value => ({ value, label: t('usage.' + value) }))}
            onChange={setSettlement}
          />
          <RangePicker onChange={(_, ds) => setDateRange(ds[0] ? [ds[0], ds[1]] : null)} />
          <Button onClick={() => { if (page === 1) loadUsage(); else setPage(1) }}>{t('usage.query')}</Button>
          <Button icon={<DownloadOutlined />} onClick={handleExport}>{t('usage.exportCsv')}</Button>
        </Space>
      </div>
      <Table
        dataSource={records}
        rowKey="id"
        loading={loading}
        scroll={{ x: 2120 }}
        pagination={{ current: page, pageSize, total, onChange: (p, ps) => { setPage(p); setPageSize(ps) } }}
        columns={[
          { title: t('usage.timestamp'), dataIndex: 'request_timestamp', key: 'time', width: 180 },
          { title: t('common.name'), dataIndex: 'user_name', key: 'name', width: 100, render: (v: string) => v || '-' },
          { title: t('common.employeeId'), dataIndex: 'employee_id', key: 'eid', width: 100, render: (v: string) => v || '-' },
          { title: t('usage.model'), dataIndex: 'model_name', key: 'model', width: 150 },
          {
            title: t('usage.settlement'), dataIndex: 'settlement_status', width: 200,
            render: (value: string, row: any) => <Space direction="vertical" size={2}>
              <Tag color={value === 'review' ? 'orange' : value === 'settled' ? 'green' : 'default'}>{t('usage.' + (value || 'historical'))}</Tag>
              {row.settlement_reason && <Typography.Text type="secondary">{t('usage.' + row.settlement_reason)}</Typography.Text>}
            </Space>,
          },
          ...['due', 'debited', 'overage'].map(key => ({
            title: t('usage.' + key), dataIndex: key + '_usd_microcents', width: 148,
            render: (v: number | null) => v == null ? '—' : (v / 100_000_000).toFixed(8),
          })),
          { title: t('usage.inputTokens'), dataIndex: 'input_tokens', key: 'in', width: 100, render: (v: number) => formatNum(v) },
          { title: t('usage.outputTokens'), dataIndex: 'output_tokens', key: 'out', width: 100, render: (v: number) => formatNum(v) },
          { title: t('usage.cacheHitTokens'), dataIndex: 'cache_hit_tokens', key: 'ch', width: 100, render: (v: number) => v ? formatNum(v) : '-' },
          { title: t('usage.cacheCreationTokens'), dataIndex: 'cache_creation_tokens', key: 'cc', width: 100, render: (v: number) => v ? formatNum(v) : '-' },
          { title: t('usage.cost'), dataIndex: 'total_cost_cents', key: 'cost', width: 100, render: (v: number, r: any) => ['missing_price', 'missing_usage'].includes(r.settlement_reason) ? '—' : formatMoneyMicro(v ?? 0, r.currency) },
          { title: t('usage.latency'), dataIndex: 'response_latency_ms', key: 'lat', width: 100 },
          { title: t('usage.statusCode'), dataIndex: 'status_code', key: 'status', width: 80 },
          { title: t('usage.error'), dataIndex: 'error_message', key: 'err', ellipsis: true },
        ]}
      />
    </Card>
  )
}

export default UsagePage

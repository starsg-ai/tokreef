import React, { useEffect, useState } from 'react'
import { Card, Table, Typography, DatePicker, Space, Button, Input, Tag, Tooltip, message } from 'antd'
import { SearchOutlined, CopyOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { requestLogApi } from '../api'
import { formatMoneyMicro, formatNum } from '../utils'

const { Title } = Typography
const { RangePicker } = DatePicker

const JsonPreview: React.FC<{ label: string; data?: string | null }> = ({ label, data }) => {
  const { t } = useTranslation()
  if (!data) return null
  let formatted = data
  try {
    formatted = JSON.stringify(JSON.parse(data), null, 2)
  } catch {}

  const fallbackCopy = (text: string) => {
    const ta = document.createElement('textarea')
    ta.value = text
    ta.style.position = 'fixed'
    ta.style.opacity = '0'
    document.body.appendChild(ta)
    ta.select()
    try {
      document.execCommand('copy')
      message.success(t('common.copied'))
    } catch {
      message.error(t('common.copyFailed'))
    }
    document.body.removeChild(ta)
  }

  const handleCopy = () => {
    if (navigator.clipboard?.writeText) {
      navigator.clipboard.writeText(formatted).then(
        () => message.success(t('common.copied')),
        () => fallbackCopy(formatted),
      )
    } else {
      fallbackCopy(formatted)
    }
  }
  return (
    <div style={{ marginBottom: 12 }}>
      <div style={{ display: 'flex', alignItems: 'center', gap: 8, marginBottom: 4 }}>
        <span style={{ fontWeight: 600 }}>{label}</span>
        <Button type="text" size="small" icon={<CopyOutlined />} onClick={handleCopy} />
      </div>
      <pre style={{
        background: '#f5f5f5',
        padding: 12,
        borderRadius: 6,
        maxHeight: 400,
        overflow: 'auto',
        fontSize: 12,
        whiteSpace: 'pre-wrap',
        wordBreak: 'break-all',
      }}>{formatted}</pre>
    </div>
  )
}

const RequestLogsPage: React.FC = () => {
  const { t } = useTranslation()
  const [logs, setLogs] = useState<any[]>([])
  const [total, setTotal] = useState(0)
  const [loading, setLoading] = useState(false)
  const [page, setPage] = useState(1)
  const [pageSize, setPageSize] = useState(20)
  const [search, setSearch] = useState('')
  const [dateRange, setDateRange] = useState<[string, string] | null>(null)

  useEffect(() => { loadLogs() }, [page, pageSize])

  const loadLogs = async () => {
    setLoading(true)
    try {
      const params: any = { page, page_size: pageSize }
      if (search) params.search = search
      if (dateRange) { params.start = dateRange[0]; params.end = dateRange[1] }
      const res = await requestLogApi.list(params)
      setLogs(res.data.logs || [])
      setTotal(res.data.total || 0)
    } catch {} finally {
      setLoading(false)
    }
  }

  return (
    <Card>
      <div style={{ display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12, marginBottom: 16 }}>
        <Title level={4} style={{ margin: 0 }}>{t('requestLogs.title')}</Title>
        <Space>
          <Input
            prefix={<SearchOutlined style={{ color: 'rgba(0,0,0,0.25)' }} />}
            placeholder={t('requestLogs.searchPlaceholder')}
            value={search}
            onChange={e => setSearch(e.target.value)}
            onPressEnter={() => { setPage(1); loadLogs() }}
            style={{ width: 200 }}
            allowClear
          />
          <RangePicker onChange={(_, ds) => setDateRange(ds[0] ? [ds[0], ds[1]] : null)} />
          <Button onClick={() => { setPage(1); loadLogs() }}>{t('requestLogs.query')}</Button>
        </Space>
      </div>
      <Table
        dataSource={logs}
        rowKey="id"
        loading={loading}
        scroll={{ x: 2000 }}
        pagination={{ current: page, pageSize, total, showSizeChanger: true, onChange: (p, ps) => { setPage(p); setPageSize(ps) } }}
        expandable={{
          expandedRowRender: (record: any) => {
            if (!record.request_body && !record.response_body) {
              return <div style={{ color: 'rgba(0,0,0,0.35)', padding: 8 }}>{t('requestLogs.noDebugData')}</div>
            }
            return (
              <div style={{ padding: '8px 0' }}>
                <JsonPreview label={t('requestLogs.requestBody')} data={record.request_body} />
                <JsonPreview label={t('requestLogs.responseBody')} data={record.response_body} />
              </div>
            )
          },
          rowExpandable: (record: any) => !!(record.request_body || record.response_body),
        }}
        columns={[
          { title: t('requestLogs.time'), dataIndex: 'created_at', key: 'time', width: 180 },
          { title: t('common.name'), dataIndex: 'user_name', key: 'name', width: 80, render: (v: string) => v || '-' },
          { title: t('common.employeeId'), dataIndex: 'employee_id', key: 'eid', width: 80, render: (v: string) => v || '-' },
          { title: t('requestLogs.model'), dataIndex: 'request_model', key: 'model', width: 150 },
          { title: t('requestLogs.inputTokens'), dataIndex: 'input_tokens', key: 'in', width: 100, render: (v: number) => formatNum(v) },
          { title: t('requestLogs.outputTokens'), dataIndex: 'output_tokens', key: 'out', width: 100, render: (v: number) => formatNum(v) },
          { title: t('requestLogs.cacheHitTokens'), dataIndex: 'cache_hit_tokens', key: 'ch', width: 100, render: (v: number) => v ? formatNum(v) : '-' },
          { title: t('requestLogs.cacheCreationTokens'), dataIndex: 'cache_creation_tokens', key: 'cc', width: 100, render: (v: number) => v ? formatNum(v) : '-' },
          { title: t('requestLogs.cost'), dataIndex: 'total_cost_cents', key: 'cost', width: 80, render: (v: number, r: any) => v != null ? formatMoneyMicro(v, r.currency) : '-' },
          {
            title: t('requestLogs.stream'), dataIndex: 'request_stream', key: 'stream', width: 60,
            render: (v: boolean) => v ? <Tag color="blue">SSE</Tag> : <Tag>N</Tag>,
          },
          { title: t('requestLogs.messages'), dataIndex: 'request_message_count', key: 'msgs', width: 60 },
          {
            title: t('requestLogs.firstMessage'), dataIndex: 'first_user_message', key: 'msg', width: 200, ellipsis: true,
            render: (v: string) => v ? <Tooltip title={v}>{v}</Tooltip> : '-',
          },
          { title: t('requestLogs.latency'), dataIndex: 'total_latency_ms', key: 'lat', width: 100, render: (v: number) => v != null ? `${v} ms` : '-' },
          { title: t('requestLogs.firstTokenMs'), dataIndex: 'first_token_ms', key: 'ttft', width: 110, render: (v: number) => v != null ? `${v} ms` : '-' },
          {
            title: t('requestLogs.error'), dataIndex: 'error_detail', key: 'err', width: 200, ellipsis: true,
            render: (v: string, r: any) => {
              if (!v && !r.error_type) return '-'
              return <Tooltip title={v}><Tag color="red">{r.error_type || 'error'}</Tag> {v}</Tooltip>
            },
          },
          { title: t('requestLogs.clientIp'), dataIndex: 'client_ip', key: 'ip', width: 120, render: (v: string) => v || '-' },
        ]}
      />
    </Card>
  )
}

export default RequestLogsPage

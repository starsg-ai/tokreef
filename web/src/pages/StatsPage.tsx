import { isAuditor } from '../permissions'
import React, { useEffect, useState } from 'react'
import { Table, Tabs, DatePicker, Typography, Select, Space } from 'antd'
import { useTranslation } from 'react-i18next'
import dayjs from 'dayjs'
import { statsApi, orgQuotaApi } from '../api'
import { formatMoneyMicro, formatNum, orgNodeText } from '../utils'

const { Title, Text } = Typography
const { RangePicker } = DatePicker

const StatsPage: React.FC = () => {
  const readOnly = isAuditor()
  const { t } = useTranslation()
  const [modelRanking, setModelRanking] = useState<any[]>([])
  const [userRanking, setUserRanking] = useState<any[]>([])
  const [deptStats, setDeptStats] = useState<any[]>([])
  const [loading, setLoading] = useState(false)
  const [activeTab, setActiveTab] = useState('models')
  const [userBuFilter, setUserBuFilter] = useState<string | undefined>(undefined)
  // Use tree nodes for department filters instead of the retired flat field.
  const [userOrgFilter, setUserOrgFilter] = useState<string | undefined>(undefined)
  const [orgNodes, setOrgNodes] = useState<any[]>([])
  const [userPage, setUserPage] = useState(1)
  const [userTotal, setUserTotal] = useState(0)
  const [userCurrency, setUserCurrency] = useState('USD')
  const [deptCurrency, setDeptCurrency] = useState('USD')
  const USER_PAGE_SIZE = 20
  const [dateRange, setDateRange] = useState<[string, string]>([
    dayjs().startOf('month').format('YYYY-MM-DD'),
    dayjs().format('YYYY-MM-DD'),
  ])

  const params = { start: dateRange[0], end: dateRange[1] }

  useEffect(() => {
    if (activeTab === 'models') loadModels()
    else if (activeTab === 'users') loadUsers()
    else if (activeTab === 'depts') loadDepts()
  }, [dateRange, activeTab, userBuFilter, userOrgFilter, userPage])

  useEffect(() => {
    if (readOnly) return
    orgQuotaApi.nodesFlat().then((r) => setOrgNodes(r.data.nodes || [])).catch(() => {})
  }, [readOnly])

  const loadModels = async () => {
    setLoading(true)
    try {
      const res = await statsApi.models(params)
      setModelRanking(res.data.models || [])
    } catch {} finally { setLoading(false) }
  }

  const loadUsers = async () => {
    setLoading(true)
    try {
      const [ur, ds] = await Promise.all([
        statsApi.users({ ...params, page: userPage, page_size: USER_PAGE_SIZE, business_unit: userBuFilter, org_node_id: userOrgFilter }),
        deptStats.length === 0 ? statsApi.departments({ ...params, group_by: 'org_node' }) : Promise.resolve(null),
      ])
      setUserRanking(ur.data.users || [])
      setUserTotal(ur.data.total ?? 0)
      setUserCurrency(ur.data.display_currency ?? 'USD')
      if (ds) { setDeptStats(ds.data.groups || []); setDeptCurrency(ds.data.display_currency ?? 'USD') }
    } catch {} finally { setLoading(false) }
  }

  const loadDepts = async () => {
    setLoading(true)
    try {
      const res = await statsApi.departments({ ...params, group_by: 'org_node' })
      setDeptStats(res.data.groups || [])
      setDeptCurrency(res.data.display_currency ?? 'USD')
    } catch {} finally { setLoading(false) }
  }

  return (
    <div>
      <div style={{ display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12, marginBottom: 16 }}>
        <Title level={4}>{t('stats.title')}</Title>
        <RangePicker
          value={[dayjs(dateRange[0]), dayjs(dateRange[1])]}
          onChange={(_, ds) => { if (ds[0]) { setDateRange([ds[0], ds[1]]); setUserPage(1) } }}
        />
      </div>
      <Tabs activeKey={activeTab} onChange={setActiveTab} items={[
        {
          key: 'models', label: t('stats.modelRanking'),
          children: (
            <Table dataSource={modelRanking} rowKey="model_name" loading={loading} size="small" columns={[
              { title: t('stats.model'), dataIndex: 'model_name', key: 'name' },
              { title: t('stats.requests'), dataIndex: 'total_requests', key: 'reqs', sorter: (a: any, b: any) => a.total_requests - b.total_requests },
              { title: t('stats.inputTokens'), dataIndex: 'total_input_tokens', key: 'in_tok', sorter: (a: any, b: any) => a.total_input_tokens - b.total_input_tokens, render: (v: number) => v?.toLocaleString() },
              { title: t('stats.outputTokens'), dataIndex: 'total_output_tokens', key: 'out_tok', sorter: (a: any, b: any) => a.total_output_tokens - b.total_output_tokens, render: (v: number) => v?.toLocaleString() },
              { title: t('stats.cacheHitTokens'), dataIndex: 'total_cache_hit_tokens', key: 'ch_tok', sorter: (a: any, b: any) => (a.total_cache_hit_tokens || 0) - (b.total_cache_hit_tokens || 0), render: (v: number) => v ? formatNum(v) : '-' },
              { title: t('stats.cacheCreationTokens'), dataIndex: 'total_cache_creation_tokens', key: 'cc_tok', sorter: (a: any, b: any) => (a.total_cache_creation_tokens || 0) - (b.total_cache_creation_tokens || 0), render: (v: number) => v ? formatNum(v) : '-' },
              { title: t('stats.totalTokens'), key: 'total_tok', sorter: (a: any, b: any) => (a.total_input_tokens + a.total_output_tokens) - (b.total_input_tokens + b.total_output_tokens), render: (_: any, r: any) => ((r.total_input_tokens || 0) + (r.total_output_tokens || 0)).toLocaleString() },
              { title: t('stats.cost'), dataIndex: 'total_cost_cents', key: 'cost', sorter: (a: any, b: any) => a.total_cost_cents - b.total_cost_cents, render: (v: number, r: any) => formatMoneyMicro(v ?? 0, r.currency) },
              { title: t('stats.costPct'), dataIndex: 'cost_percentage', key: 'pct', render: (v: number) => `${v.toFixed(1)}%` },
              { title: t('stats.avgLatency'), dataIndex: 'avg_latency_ms', key: 'lat' },
            ]} />
          ),
        },
        {
          key: 'users', label: t('stats.userRanking'),
          children: (
            <>
              <Space style={{ marginBottom: 16 }}>
                <Select
                  allowClear
                  showSearch
                  placeholder={t('stats.filterBusinessUnit')}
                  value={userBuFilter}
                  onChange={v => { setUserBuFilter(v); setUserPage(1) }}
                  style={{ width: 200 }}
                  options={[...new Set(deptStats.map((d: any) => d.business_unit).filter(Boolean))].map(bu => ({ label: bu, value: bu }))}
                />
                {!readOnly && <Select
                  allowClear
                  showSearch
                  optionFilterProp="label"
                  placeholder={t('stats.filterDepartment')}
                  value={userOrgFilter}
                  onChange={v => { setUserOrgFilter(v); setUserPage(1) }}
                  style={{ width: 200 }}
                  options={orgNodes.map((n: any) => ({ label: '　'.repeat(n.depth) + n.name, value: n.id }))}
                />}
              </Space>
              <Table dataSource={userRanking} rowKey="user_id" loading={loading} size="small"
                pagination={{
                  current: userPage,
                  pageSize: USER_PAGE_SIZE,
                  total: userTotal,
                  showSizeChanger: false,
                  showTotal: (tot) => `${tot}`,
                  onChange: (p) => setUserPage(p),
                }}
                columns={[
              { title: t('stats.name'), dataIndex: 'name', key: 'name' },
              { title: t('stats.employeeId'), dataIndex: 'employee_id', key: 'eid' },
              { title: t('stats.department'), key: 'dept', render: (_: any, r: any) => orgNodeText(r.org_nodes, r.department) },
              { title: t('stats.requests'), dataIndex: 'total_requests', key: 'reqs' },
              { title: t('stats.inputTokens'), dataIndex: 'total_input_tokens', key: 'in_tok', render: (v: number) => v?.toLocaleString() },
              { title: t('stats.outputTokens'), dataIndex: 'total_output_tokens', key: 'out_tok', render: (v: number) => v?.toLocaleString() },
              { title: t('stats.cacheHitTokens'), dataIndex: 'total_cache_hit_tokens', key: 'ch_tok', render: (v: number) => v ? formatNum(v) : '-' },
              { title: t('stats.cacheCreationTokens'), dataIndex: 'total_cache_creation_tokens', key: 'cc_tok', render: (v: number) => v ? formatNum(v) : '-' },
              { title: t('stats.totalTokens'), dataIndex: 'total_tokens', key: 'total_tok', render: (v: number) => v?.toLocaleString() },
              { title: t('stats.cost'), dataIndex: 'total_cost_cents', key: 'cost', sorter: (a: any, b: any) => a.total_cost_cents - b.total_cost_cents, render: (v: number) => formatMoneyMicro(v ?? 0, userCurrency) },
              { title: t('stats.quotaUsage'), dataIndex: 'quota_usage_percentage', key: 'pct', render: (v: number | null) => v != null ? `${v.toFixed(1)}%` : '-' },
              { title: t('stats.topModel'), dataIndex: 'top_model', key: 'model' },
            ]} />
            </>
          ),
        },
        {
          key: 'depts', label: t('stats.deptStats'),
          children: (
            <Table dataSource={deptStats} rowKey={(r) => r.org_node_id ?? `${r.business_unit}-${r.department}`} loading={loading} size="small" columns={[
              // Count each direct membership once when grouping by org_node.
              { title: t('stats.department'), key: 'dept', render: (_: any, r: any) => (
                <span>{r.org_node_name ?? r.department ?? '-'} <Text type="secondary" style={{ fontSize: 12 }}>{r.org_node_code}</Text></span>
              ) },
              { title: t('stats.activeUsers'), dataIndex: 'active_users', key: 'users' },
              { title: t('stats.requests'), dataIndex: 'total_requests', key: 'reqs' },
              { title: t('stats.inputTokens'), dataIndex: 'total_input_tokens', key: 'in_tok', render: (v: number) => v?.toLocaleString() },
              { title: t('stats.outputTokens'), dataIndex: 'total_output_tokens', key: 'out_tok', render: (v: number) => v?.toLocaleString() },
              { title: t('stats.cacheHitTokens'), dataIndex: 'total_cache_hit_tokens', key: 'ch_tok', render: (v: number) => v ? formatNum(v) : '-' },
              { title: t('stats.cacheCreationTokens'), dataIndex: 'total_cache_creation_tokens', key: 'cc_tok', render: (v: number) => v ? formatNum(v) : '-' },
              { title: t('stats.totalTokens'), dataIndex: 'total_tokens', key: 'total_tok', render: (v: number) => v?.toLocaleString() },
              { title: t('stats.cost'), dataIndex: 'total_cost_cents', key: 'cost', render: (v: number) => formatMoneyMicro(v ?? 0, deptCurrency) },
              { title: t('stats.costPct'), dataIndex: 'cost_percentage', key: 'pct', render: (v: number) => `${v.toFixed(1)}%` },
              { title: t('stats.topModel'), dataIndex: 'top_model', key: 'model' },
            ]} />
          ),
        },
      ]} />
    </div>
  )
}

export default StatsPage

import { useKeyDelivery } from '../../components/useKeyDelivery'
import React, { useEffect, useState } from 'react'
import { Card, Table, Typography, DatePicker, Progress, Statistic, Row, Col, Button, Tooltip, message, Tabs } from 'antd'
import { BarChartOutlined, DollarOutlined, ThunderboltOutlined, ApiOutlined, EyeOutlined, EyeInvisibleOutlined, CopyOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { userPortalApi } from '../../api'
import { formatUsd, formatNum } from '../../utils'

const { Title, Text } = Typography
const { RangePicker } = DatePicker

interface UserInfo {
  name: string
  email: string
  employee_id: string
  department?: string
  org_nodes?: { id: string; code: string; name: string }[]
  business_unit?: string
  team?: string
  has_api_key: boolean
}

// List memberships in ancestor-first order with users.department as a historical fallback.
const deptText = (u: UserInfo) =>
  u.org_nodes?.length ? u.org_nodes.map((n) => n.name).join('、') : u.department || '-'

interface QuotaInfo {
  amount_microcents: number
  used_microcents: number
  period_start: string
    remaining_microcents: number
}

const UserDashboardPage: React.FC = () => {
  const { t } = useTranslation()
  const delivery = useKeyDelivery()
  const [loading, setLoading] = useState(true)
  const [userInfo, setUserInfo] = useState<UserInfo | null>(null)
  const [quota, setQuota] = useState<QuotaInfo | null>(null)

  const [summary, setSummary] = useState<any>(null)
  const [modelBreakdown, setModelBreakdown] = useState<any[]>([])
  const [dailyTrend, setDailyTrend] = useState<any[]>([])
  const [dateRange, setDateRange] = useState<[string, string] | null>(null)
  const [usageRecords, setUsageRecords] = useState<any[]>([])
  const [usageTotal, setUsageTotal] = useState(0)
  const [usagePage, setUsagePage] = useState(1)
  const [usagePageSize, setUsagePageSize] = useState(20)
  const [usageLoading, setUsageLoading] = useState(false)
  const [activeTab, setActiveTab] = useState('overview')

  useEffect(() => {
    loadProfile()
  }, [])

  useEffect(() => {
    loadUsageSummary()
  }, [dateRange])

  useEffect(() => {
    if (activeTab === 'detail') loadUsageRecords()
  }, [usagePage, usagePageSize, activeTab])

  const loadProfile = async () => {
    try {
      const res = await userPortalApi.me()
      setUserInfo(res.data.user)
      setQuota(res.data.quota)
    } catch {}
  }

  const loadUsageSummary = async () => {
    setLoading(true)
    try {
      const params: Record<string, any> = {}
      if (dateRange) {
        params.start = dateRange[0]
        params.end = dateRange[1].length === 10 ? dateRange[1] + 'T23:59:59' : dateRange[1]
      }
      const res = await userPortalApi.usageSummary(params)
      setSummary(res.data.summary)
      setModelBreakdown(res.data.model_breakdown || [])
      setDailyTrend(res.data.daily_trend || [])
    } catch {} finally {
      setLoading(false)
    }
  }

  const loadUsageRecords = async () => {
    setUsageLoading(true)
    try {
      const res = await userPortalApi.usage({ page: usagePage, page_size: usagePageSize })
      setUsageRecords(res.data.records || [])
      setUsageTotal(res.data.total || 0)
    } catch {} finally {
      setUsageLoading(false)
    }
  }

  const quotaPercent = quota && quota.amount_microcents > 0
    ? Math.min(100, Math.round((quota.used_microcents / quota.amount_microcents) * 100))
    : 0

  const reveal = () => delivery.request({
    title: t('keys.reveal'), employee: true,
    submit: async proof => (await userPortalApi.reveal(proof)).data.secret_key,
  })

  return (
    <div style={{ maxWidth: 1000, margin: '0 auto' }}>
      {/* Profile + Quota */}
      <Row gutter={[24, 24]} style={{ marginBottom: 24 }}>
        <Col xs={24} lg={14}>
          <Card>
            <Title level={4} style={{ marginTop: 0 }}>{t('portal.profile')}</Title>
            {userInfo && (
              <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '8px 24px' }}>
                <div><Text type="secondary">{t('common.name')}:</Text> <Text strong>{userInfo.name}</Text></div>
                <div><Text type="secondary">{t('common.employeeId')}:</Text> <Text strong>{userInfo.employee_id}</Text></div>
                <div><Text type="secondary">{t('common.email')}:</Text> <Text>{userInfo.email}</Text></div>
                <div><Text type="secondary">{t('common.department')}:</Text> <Text>{deptText(userInfo)}</Text></div>
                <div style={{ gridColumn: '1 / -1' }}>
                  <Text type="secondary">{t('portal.secretKey')}:</Text>{' '}
                  {delivery.dialog}
                  {userInfo.has_api_key ? (
                    <Button size="small" onClick={reveal}>{t('keys.reveal')}</Button>
                  ) : (
                    <Text type="secondary">{t('portal.noKey')}</Text>
                  )}
                </div>
              </div>
            )}
          </Card>
        </Col>
        <Col xs={24} lg={10}>
          <Card>
            <Title level={4} style={{ marginTop: 0 }}>{t('portal.quota')}</Title>
            {quota ? (
              <>
                <Progress
                  percent={quotaPercent}
                  strokeColor={quotaPercent > 80 ? '#ef4444' : 'var(--tokreef-primary)'}
                  format={() => `${quotaPercent}%`}
                />
                <div style={{ display: 'flex', justifyContent: 'space-between', marginTop: 8, fontSize: 13 }}>
                  <Text type="secondary">{t('portal.quotaUsed')}: {formatUsd(quota.used_microcents)}</Text>
                  <Text type="secondary">{t('portal.quotaLimit')}: {formatUsd(quota.amount_microcents)}</Text>
                  <Text>{t('budget.remaining')} {formatUsd(quota.remaining_microcents)}</Text>
                </div>
              </>
            ) : (
              <Text type="secondary">{t('portal.noData')}</Text>
            )}
          </Card>
        </Col>
      </Row>

      {/* Tabs: Overview + Detail */}
      <Tabs activeKey={activeTab} onChange={setActiveTab} items={[
        {
          key: 'overview',
          label: t('portal.usageSummary'),
          children: (
            <>
              {/* Date range picker */}
              <div style={{ marginBottom: 16, display: 'flex', justifyContent: 'flex-end' }}>
                <RangePicker
                  onChange={(_, ds) => setDateRange(ds[0] ? [ds[0], ds[1]] : null)}
                />
              </div>

              {/* KPI Cards */}
              <Row gutter={[24, 16]} style={{ marginBottom: 24 }}>
                <Col xs={12} lg={8}>
                  <Card>
                    <Statistic
                      title={t('portal.totalRequests')}
                      value={summary?.total_requests || 0}
                      prefix={<BarChartOutlined style={{ color: 'var(--tokreef-primary)' }} />}
                    />
                  </Card>
                </Col>
                <Col xs={12} lg={8}>
                  <Card>
                    <Statistic
                      title={t('portal.totalCost')}
                      value={formatUsd(summary?.total_cost_cents || 0)}
                      prefix={<DollarOutlined style={{ color: 'var(--tokreef-primary)' }} />}
                    />
                  </Card>
                </Col>
                <Col xs={12} lg={8}>
                  <Card>
                    <Statistic
                      title={t('portal.avgLatency')}
                      value={summary?.avg_latency_ms || 0}
                      prefix={<ThunderboltOutlined style={{ color: 'var(--tokreef-primary)' }} />}
                      suffix="ms"
                    />
                  </Card>
                </Col>
                <Col xs={12} lg={8}>
                  <Card>
                    <Statistic
                      title={t('portal.totalTokens')}
                      value={summary?.total_tokens || 0}
                      prefix={<ApiOutlined style={{ color: 'var(--tokreef-primary)' }} />}
                    />
                  </Card>
                </Col>
                <Col xs={12} lg={8}>
                  <Card>
                    <Statistic
                      title={t('portal.totalInputTokens')}
                      value={summary?.total_input_tokens || 0}
                      prefix={<ApiOutlined style={{ color: '#52c41a' }} />}
                    />
                  </Card>
                </Col>
                <Col xs={12} lg={8}>
                  <Card>
                    <Statistic
                      title={t('portal.totalOutputTokens')}
                      value={summary?.total_output_tokens || 0}
                      prefix={<ApiOutlined style={{ color: '#1890ff' }} />}
                    />
                  </Card>
                </Col>
              </Row>

              {/* Model Breakdown */}
              <Card style={{ marginBottom: 24 }}>
                <Title level={5} style={{ marginTop: 0 }}>
                  <ApiOutlined style={{ color: 'var(--tokreef-primary)', marginRight: 8 }} />
                  {t('portal.modelBreakdown')}
                </Title>
                <Table
                  dataSource={modelBreakdown}
                  rowKey="model_name"
                  loading={loading}
                  pagination={false}
                  size="small"
                  columns={[
                    { title: t('portal.model'), dataIndex: 'model_name', key: 'model' },
                    { title: t('portal.requests'), dataIndex: 'requests', key: 'requests', width: 120 },
                    { title: t('portal.cost'), dataIndex: 'cost_cents', key: 'cost', width: 120, render: (v: number) => formatUsd(v || 0) },
                    {
                      title: t('portal.percentage'),
                      dataIndex: 'percentage',
                      key: 'pct',
                      width: 200,
                      render: (v: number) => (
                        <div style={{ display: 'flex', alignItems: 'center', gap: 8 }}>
                          <div style={{ flex: 1, background: '#f0f0f0', borderRadius: 4, height: 8 }}>
                            <div style={{ width: `${Math.min(100, v)}%`, background: 'var(--tokreef-primary)', borderRadius: 4, height: 8 }} />
                          </div>
                          <span style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)', minWidth: 40 }}>{v.toFixed(1)}%</span>
                        </div>
                      ),
                    },
                  ]}
                />
              </Card>

              {/* Daily Trend */}
              <Card>
                <Title level={5} style={{ marginTop: 0 }}>{t('portal.dailyTrend')}</Title>
                {dailyTrend.length > 0 ? (
                  <div style={{ overflowX: 'auto' }}>
                    <div style={{ display: 'flex', gap: 2, alignItems: 'flex-end', height: 120, padding: '0 4px' }}>
                      {dailyTrend.map((d: any) => {
                        const maxReq = Math.max(...dailyTrend.map((x: any) => x.requests), 1)
                        const h = Math.max(4, (d.requests / maxReq) * 100)
                        return (
                          <div
                            key={d.date}
                            title={`${d.date}\n${t('portal.requests')}: ${d.requests}\n${t('portal.cost')}: ${formatUsd(d.cost_cents || 0)}`}
                            style={{
                              flex: 1,
                              minWidth: 8,
                              height: h,
                              background: 'var(--tokreef-primary)',
                              borderRadius: '2px 2px 0 0',
                              cursor: 'pointer',
                            }}
                          />
                        )
                      })}
                    </div>
                    <div style={{ display: 'flex', justifyContent: 'space-between', fontSize: 11, color: 'rgba(0,0,0,0.35)', marginTop: 4 }}>
                      <span>{dailyTrend[0]?.date}</span>
                      <span>{dailyTrend[dailyTrend.length - 1]?.date}</span>
                    </div>
                  </div>
                ) : (
                  <div style={{ textAlign: 'center', padding: 24, color: 'rgba(0,0,0,0.35)' }}>
                    {t('portal.noData')}
                  </div>
                )}
              </Card>
            </>
          ),
        },
        {
          key: 'detail',
          label: t('portal.usageDetail'),
          children: (
            <Table
              dataSource={usageRecords}
              rowKey="id"
              loading={usageLoading}
              size="small"
              scroll={{ x: 900 }}
              pagination={{
                current: usagePage,
                pageSize: usagePageSize,
                total: usageTotal,
                showSizeChanger: true,
                onChange: (p, ps) => { setUsagePage(p); setUsagePageSize(ps) },
              }}
              columns={[
                {
                  title: t('common.time'),
                  dataIndex: 'request_timestamp',
                  key: 'time',
                  width: 180,
                  render: (v: string) => v ? v.slice(0, 19).replace('T', ' ') : '-',
                },
                { title: t('portal.model'), dataIndex: 'model_name', key: 'model', width: 150 },
                { title: t('portal.totalInputTokens'), dataIndex: 'input_tokens', key: 'in', width: 100, render: (v: number) => formatNum(v) },
                { title: t('portal.totalOutputTokens'), dataIndex: 'output_tokens', key: 'out', width: 100, render: (v: number) => formatNum(v) },
                { title: t('portal.cacheHitTokens'), dataIndex: 'cache_hit_tokens', key: 'ch', width: 100, render: (v: number) => v ? formatNum(v) : '-' },
                {
                  title: t('portal.cost'),
                  dataIndex: 'total_cost_cents',
                  key: 'cost',
                  width: 100,
                  render: (v: number) => formatUsd(v ?? 0),
                },
                {
                  title: t('portal.avgLatency'),
                  dataIndex: 'response_latency_ms',
                  key: 'lat',
                  width: 100,
                  render: (v: number) => v != null ? `${v} ms` : '-',
                },
              ]}
            />
          ),
        },
      ]} />
    </div>
  )
}

export default UserDashboardPage

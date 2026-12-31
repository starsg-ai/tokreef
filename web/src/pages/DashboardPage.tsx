import ReviewStats from '../components/ReviewStats'
import { adminName as currentName } from '../permissions'
import React, { useEffect, useState } from 'react'
import { Card, Col, Row, Spin, Table } from 'antd'
import { UserOutlined, DollarOutlined, ClockCircleOutlined, ThunderboltOutlined } from '@ant-design/icons'
import { RequestTrend, ModelDistribution, type Trend, type ModelCount } from '../components/DashboardCharts'
import { useTranslation } from 'react-i18next'
import { statsApi, usageApi } from '../api'
import StatCard from '../components/StatCard'
import { formatMoneyMicro, formatNum, orgNodeText } from '../utils'

const cardStyle: React.CSSProperties = {
  background: '#ffffff',
  border: '1px solid var(--tokreef-card-border)',
  borderRadius: 10,
}

const DashboardPage: React.FC = () => {
  const { t } = useTranslation()
  const [loading, setLoading] = useState(true)
  const [overview, setOverview] = useState<any>(null)
  const [trends, setTrends] = useState<Trend[]>([])
  const [models, setModels] = useState<ModelCount[]>([])
  const [users, setUsers] = useState<any[]>([])
  const [recent, setRecent] = useState<any[]>([])

  useEffect(() => {
    loadData()
  }, [])

  const loadData = async () => {
    setLoading(true)
    try {
      const [overviewRes, trendsRes, modelsRes, usersRes, recentRes] = await Promise.all([
        statsApi.overview(),
        statsApi.trends({ granularity: 'day' }),
        statsApi.models(),
        statsApi.users({ page: 1, page_size: 5 }),
        usageApi.list({ page: 1, page_size: 5 }),
      ])
      setOverview(overviewRes.data)
      setTrends(trendsRes.data.data_points || [])
      setModels(modelsRes.data.models || modelsRes.data || [])
      setUsers(usersRes.data.users || [])
      setRecent(recentRes.data.records || [])
    } catch {
    } finally {
      setLoading(false)
    }
  }

  if (loading) return <Spin size="large" style={{ display: 'block', margin: '100px auto' }} />

  const stats = overview?.stats || overview || {}

  const userColumns = [
    {
      title: '#',
      key: 'index',
      width: 50,
      render: (_: any, __: any, index: number) => index + 1,
    },
    { title: t('common.name'), dataIndex: 'name', key: 'name' },
    { title: t('common.department'), key: 'department', render: (_: any, r: any) => orgNodeText(r.org_nodes, r.department) },
    { title: t('dashboard.requests'), dataIndex: 'total_requests', key: 'total_requests' },
    {
      title: t('dashboard.cost'),
      dataIndex: 'total_cost_cents',
      key: 'total_cost_cents',
      render: (v: number) => formatMoneyMicro(v ?? 0, overview?.display_currency),
    },
  ]

  // Match UsageRecord fields from usageApi.list (request_timestamp, model_name, total_cost_cents).
  const recentColumns = [
    {
      title: t('common.time'),
      dataIndex: 'request_timestamp',
      key: 'request_timestamp',
      width: 160,
      render: (v: string) => (v ? v.slice(0, 19).replace('T', ' ') : '-'),
    },
    { title: t('dashboard.model'), dataIndex: 'model_name', key: 'model_name' },
    {
      title: t('dashboard.tokens'),
      key: 'tokens',
      render: (_: any, row: any) => `${formatNum(row.input_tokens ?? 0)} / ${formatNum(row.output_tokens ?? 0)}`,
    },
    {
      title: t('dashboard.cost'),
      dataIndex: 'total_cost_cents',
      key: 'total_cost_cents',
      // Use the usage detail source and six decimal places for sub-cent costs.
      render: (v: number, r: any) => formatMoneyMicro(v ?? 0, r.currency),
    },
    { title: t('dashboard.statusCode'), dataIndex: 'status_code', key: 'status_code' },
  ]

  const hour = new Date().getHours()
  const greetKey = hour < 12 ? 'dashboard.greetMorning' : hour < 18 ? 'dashboard.greetAfternoon' : 'dashboard.greetEvening'
  const adminName = currentName()

  return (
    <div>
      {/* Greeting */}
      <div style={{ margin: '4px 0 20px' }}>
        <div className="tokreef-eyebrow">{t(greetKey)}</div>
        <div style={{ fontSize: 24, fontWeight: 650, letterSpacing: '-0.02em', color: 'var(--tokreef-ink)', marginTop: 6, lineHeight: 1.2 }}>
          {t('dashboard.greeting', { name: adminName })}
        </div>
        <div style={{ fontSize: 13, color: 'var(--tokreef-ink-2)', marginTop: 6 }}>{t('dashboard.greetingSub')}</div>
      </div>

      {/* Summary Cards */}
      <Row gutter={[16, 16]}>
        <Col xs={12} sm={12} lg={6}>
          <StatCard
            icon={<ThunderboltOutlined />}
            label={t('dashboard.totalRequests')}
            value={formatNum(stats.total_requests ?? 0)}
          />
        </Col>
        <Col xs={12} sm={12} lg={6}>
          <StatCard
            icon={<UserOutlined />}
            label={t('dashboard.activeUsers')}
            value={formatNum(stats.active_users ?? 0)}
          />
        </Col>
        <Col xs={12} sm={12} lg={6}>
          <StatCard
            icon={<DollarOutlined />}
            label={t('dashboard.totalCost')}
            value={formatMoneyMicro(stats.total_cost_cents ?? 0, overview?.display_currency)}
          />
        </Col>
        <Col xs={12} sm={12} lg={6}>
          <StatCard
            icon={<ClockCircleOutlined />}
            label={t('dashboard.avgLatency')}
            value={`${stats.avg_latency_ms ?? 0}ms`}
          />
        </Col>
      </Row>

      {/* Charts */}
      <Row gutter={[16, 16]} style={{ marginTop: 16 }}>
        <Col xs={24} lg={14}>
          <Card style={cardStyle} title={t('dashboard.requestTrends')}>
            <RequestTrend data={trends} />
          </Card>
        </Col>
        <Col xs={24} lg={10}>
          <Card style={cardStyle} title={t('dashboard.modelDistribution')}>
            <ModelDistribution data={models} />
          </Card>
        </Col>
      </Row>

      {/* Tables */}
      <Row gutter={[16, 16]} style={{ marginTop: 16 }}>
        <Col xs={24} lg={12}>
          <Card style={cardStyle} title={t('dashboard.activeUserRanking')}>
            <Table
              dataSource={users}
              columns={userColumns}
              rowKey={(r: any) => r.user_id || r.id || r.name}
              size="small"
              pagination={false}
            />
          </Card>
        </Col>
        <Col xs={24} lg={12}>
          <Card style={cardStyle} title={t('dashboard.recentRequests')}>
            <Table
              dataSource={recent}
              columns={recentColumns}
              rowKey={(r: any) => r.id || r.request_timestamp}
              size="small"
              pagination={false}
            />
          </Card>
        </Col>
      </Row>
      <ReviewStats />
    </div>
  )
}

export default DashboardPage

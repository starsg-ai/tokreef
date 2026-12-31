import React, { useEffect, useState } from 'react'
import { Card, Table, Typography, Select, Input, Space, Tag, Tooltip } from 'antd'
import { useTranslation } from 'react-i18next'
import { auditApi } from '../api'

const { Title } = Typography

const ACTION_TYPES = [
  'open_budget', 'budget_change', 'update_budget_template', 'transfer_employee', 'void_topup', 'allow_model', 'remove_model', 'apply_preset',
  'create_user', 'deactivate_user', 'activate_user', 'rotate_key', 'revoke_key',
  'update_model', 'create_model', 'update_pricing', 'update_quota', 'import_users',
]

const ACTION_COLORS: Record<string, string> = {
  create_user: 'green',
  deactivate_user: 'red',
  activate_user: 'green',
  rotate_key: 'orange',
  revoke_key: 'red',
  update_model: 'blue',
  create_model: 'blue',
  update_pricing: 'purple',
  update_quota: 'purple',
  import_users: 'cyan',
}

const AuditLogPage: React.FC = () => {
  const { t } = useTranslation()
  const [logs, setLogs] = useState<any[]>([])
  const [total, setTotal] = useState(0)
  const [loading, setLoading] = useState(false)
  const [page, setPage] = useState(1)
  const [pageSize, setPageSize] = useState(20)
  const [actionFilter, setActionFilter] = useState<string | undefined>(undefined)
  const [adminFilter, setAdminFilter] = useState('')

  useEffect(() => { loadLogs() }, [page, pageSize, actionFilter])

  const loadLogs = async () => {
    setLoading(true)
    try {
      const res = await auditApi.list({ page, page_size: pageSize, action: actionFilter, admin_user_id: adminFilter || undefined })
      setLogs(res.data.logs || [])
      setTotal(res.data.total || 0)
    } catch {} finally {
      setLoading(false)
    }
  }

  const actionLabel = (action: string) => {
    const key = `audit.actions.${action}` as any
    const translated = t(key)
    return translated !== key ? translated : action
  }

  return (
    <Card>
      <Title level={4}>{t('audit.title')}</Title>
      <Space style={{ marginBottom: 16 }}>
        <Select
          allowClear
          placeholder={t('audit.filterAction')}
          value={actionFilter}
          onChange={v => { setActionFilter(v); setPage(1) }}
          style={{ width: 200 }}
          options={ACTION_TYPES.map(a => ({ label: actionLabel(a), value: a }))}
        />
        <Input
          placeholder={t('audit.filterAdmin')}
          allowClear
          value={adminFilter}
          onChange={e => setAdminFilter(e.target.value)}
          onPressEnter={() => { setPage(1); loadLogs() }}
          style={{ width: 200 }}
        />
      </Space>
      <Table
        dataSource={logs}
        rowKey="id"
        loading={loading}
        scroll={{ x: 800 }}
        pagination={{ current: page, pageSize, total, showSizeChanger: true, onChange: (p, ps) => { setPage(p); setPageSize(ps) } }}
        columns={[
          { title: t('audit.time'), dataIndex: 'created_at', key: 'time', width: 180 },
          {
            title: t('audit.action'), dataIndex: 'action', key: 'action', width: 150,
            render: (v: string) => (
              <Tag color={ACTION_COLORS[v] || 'default'}>{actionLabel(v)}</Tag>
            ),
          },
          { title: t('audit.admin'), dataIndex: 'admin_name', key: 'admin', width: 120, ellipsis: true },
          { title: t('audit.targetType'), dataIndex: 'target_type', key: 'type', width: 100 },
          { title: t('audit.targetId'), dataIndex: 'target_id', key: 'tid', width: 120, ellipsis: true },
          {
            title: t('audit.details'), dataIndex: 'details', key: 'details', ellipsis: true,
            render: (v: string) => {
              if (!v) return '-'
              return <Tooltip title={<pre style={{ margin: 0, whiteSpace: 'pre-wrap', maxWidth: 400, fontSize: 12 }}>{v}</pre>}>{v}</Tooltip>
            },
          },
        ]}
      />
    </Card>
  )
}

export default AuditLogPage

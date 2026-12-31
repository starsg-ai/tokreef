import BudgetOpening, { type Opening } from '../components/BudgetOpening'
import { useKeyDelivery } from '../components/useKeyDelivery'
import { isAuditor, adminRole } from '../permissions'
import React, { useEffect, useState } from 'react'
import { Table, Button, Space, Input, Modal, Form, message, Typography, Card, Select, Popconfirm, Switch } from 'antd'
import { PlusOutlined, UploadOutlined, SearchOutlined } from '@ant-design/icons'
import { useNavigate } from 'react-router-dom'
import { useTranslation } from 'react-i18next'
import { userApi, orgQuotaApi } from '../api'
import { orgNodeText } from '../utils'

const { Title } = Typography

const UserListPage: React.FC = () => {
  const { t } = useTranslation()
  const delivery = useKeyDelivery()
  const readOnly = isAuditor()
  const [users, setUsers] = useState<any[]>([])
  const [total, setTotal] = useState(0)
  const [loading, setLoading] = useState(false)
  const [page, setPage] = useState(1)
  const [pageSize, setPageSize] = useState(20)
  const [search, setSearch] = useState('')
  const [buFilter, setBuFilter] = useState<string | undefined>(undefined)
  const [deptFilter, setDeptFilter] = useState<string | undefined>(undefined)
  const [statusFilter, setStatusFilter] = useState<boolean | undefined>(undefined)
  const [businessUnits, setBusinessUnits] = useState<string[]>([])
  // Populate department filters from the tree as the flat field is retired.
  const [orgNodes, setOrgNodes] = useState<any[]>([])
  const [createModalOpen, setCreateModalOpen] = useState(false)
  const [createForm] = Form.useForm()

  const navigate = useNavigate()

  useEffect(() => { loadUsers() }, [page, pageSize, search, buFilter, deptFilter, statusFilter])

  useEffect(() => {
    if (readOnly) return
    orgQuotaApi.nodesFlat().then((r) => setOrgNodes(r.data.nodes || [])).catch(() => {})
  }, [readOnly])

  const loadUsers = async () => {
    setLoading(true)
    try {
      const res = await userApi.list({
        page,
        page_size: pageSize,
        search: search || undefined,
        business_unit: buFilter,
        org_node_id: deptFilter,
        is_active: statusFilter,
      })
      const userList = res.data.users
      setUsers(userList)
      setTotal(res.data.total)

      // Populate filter options from first load
      if (businessUnits.length === 0 && userList.length > 0) {
        const buSet = new Set<string>()
        for (const u of userList) {
          if (u.business_unit) buSet.add(u.business_unit)
        }
        setBusinessUnits(Array.from(buSet).sort())
      }
    } catch {
    } finally {
      setLoading(false)
    }
  }

  const handleCreate = async ({ opening, ...values }: any) => {
    const submit = async (password: string) => {
      const res = await userApi.create({ ...values, opening, password })
      message.success(t('users.createSuccess'))
      createForm.resetFields()
      setCreateModalOpen(false)
      loadUsers()
      return res.data.secret_key
    }
    if (adminRole() === 'super_admin') {
      delivery.request({ title: t('users.createUser'), submit })
    } else {
      try { await submit('') } catch { message.error(t('users.createFailed')) }
    }
  }

  const toggle = (record: any) => delivery.request({
    title: t(record.is_active ? 'users.confirmDeactivate' : 'users.confirmActivate'),
    submit: async password => {
      await userApi.changeKey(record.id, record.is_active ? 'deactivate' : 'activate', record.auth_version, password)
      loadUsers()
    },
  })

  const columns = [
    { title: t('common.employeeId'), dataIndex: 'employee_id', key: 'employee_id', width: 120 },
    { title: t('common.name'), dataIndex: 'name', key: 'name', width: 120 },
    { title: t('common.email'), dataIndex: 'email', key: 'email', width: 200, ellipsis: true },
    { title: t('common.businessUnit'), dataIndex: 'business_unit', key: 'bu', width: 120 },
    { title: t('common.department'), key: 'dept', width: 160, render: (_: any, r: any) => orgNodeText(r.org_nodes, r.department) },
    { title: t('users.skPrefix'), dataIndex: 'sk_prefix', key: 'sk', width: 130 },
    {
      title: t('common.status'), dataIndex: 'is_active', key: 'status', width: 100,
      render: (v: boolean, record: any) => adminRole() !== 'super_admin' ? (v ? t('common.enabled') : t('common.disabled')) :
        <Switch checked={v} size="small" onClick={() => toggle(record)} />,
    },
    {
      title: t('common.actions'), key: 'action', width: 80,
      render: (_: any, record: any) => (
        <Button type="link" onClick={() => navigate(`/users/${record.id}`)}>{t('users.detail')}</Button>
      ),
    },
  ]

  return (
    <div>
      <Card>
        <div style={{ display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12, marginBottom: 16 }}>
          <Title level={4} style={{ margin: 0 }}>{t('users.title')}</Title>
          {!readOnly && <Space>
            <Button icon={<UploadOutlined />} onClick={() => navigate('/users/import')}>{t('users.batchImport')}</Button>
            <Button type="primary" icon={<PlusOutlined />} onClick={() => setCreateModalOpen(true)}>{t('users.createUser')}</Button>
          </Space>}
        </div>
        <Space style={{ marginBottom: 16 }} wrap>
          <Input
            prefix={<SearchOutlined style={{ color: 'rgba(0,0,0,0.25)' }} />}
            placeholder={t('users.searchPlaceholder')}
            allowClear
            style={{ width: 280 }}
            onPressEnter={(e) => { setSearch((e.target as HTMLInputElement).value); setPage(1) }}
            onChange={(e) => { if (!e.target.value) { setSearch(''); setPage(1) } }}
          />
          <Select
            placeholder={t('users.filterBusinessUnit')}
            allowClear
            style={{ width: 180 }}
            value={buFilter}
            onChange={(v) => { setBuFilter(v); setPage(1) }}
            options={businessUnits.map((bu) => ({ label: bu, value: bu }))}
          />
          {!readOnly && <Select
            placeholder={t('users.filterDepartment')}
            allowClear
            showSearch
            optionFilterProp="label"
            style={{ width: 200 }}
            value={deptFilter}
            onChange={(v) => { setDeptFilter(v); setPage(1) }}
            options={orgNodes.map((n) => ({ label: '　'.repeat(n.depth) + n.name, value: n.id }))}
          />}
          <Select
            placeholder={t('users.filterStatus')}
            allowClear
            style={{ width: 150 }}
            value={statusFilter}
            onChange={(v) => { setStatusFilter(v); setPage(1) }}
            options={[
              { label: t('common.enabled'), value: true },
              { label: t('common.disabled'), value: false },
            ]}
          />
        </Space>
        <Table
          dataSource={users}
          columns={columns.filter(c => !readOnly || c.key !== 'sk')}
          rowKey="id"
          loading={loading}
          scroll={{ x: 900 }}
          pagination={{ current: page, pageSize, total, onChange: (p, ps) => { setPage(p); setPageSize(ps) } }}
        />
      </Card>
      <Modal title={t('users.createUser')} open={createModalOpen} onCancel={() => setCreateModalOpen(false)} onOk={() => createForm.submit()} destroyOnHidden>
        <Form preserve={false} form={createForm} onFinish={handleCreate} layout="vertical">
          <Form.Item name="employee_id" label={t('common.employeeId')} rules={[{ required: true }]}><Input /></Form.Item>
          <Form.Item name="name" label={t('common.name')} rules={[{ required: true }]}><Input /></Form.Item>
          <Form.Item name="email" label={t('common.email')} rules={[{ required: true, type: 'email' }]}><Input /></Form.Item>
          <Form.Item name="business_unit" label={t('common.businessUnit')}><Input /></Form.Item>
          <Form.Item name="department" label={t('common.department')}><Input /></Form.Item>
          <Form.Item name="team" label={t('common.team')}><Input /></Form.Item>
          <BudgetOpening count={1} />
        </Form>
      </Modal>
      {delivery.dialog}
    </div>
  )
}

export default UserListPage

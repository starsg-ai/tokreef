import { useKeyDelivery } from '../components/useKeyDelivery'
import { isAuditor, adminRole } from '../permissions'
import React, { useEffect, useState } from 'react'
import { useParams, useNavigate } from 'react-router-dom'
import { Card, Descriptions, Button, Space, Tag, Modal, message, Spin, Typography, Progress, Form, Input } from 'antd'
import { useTranslation } from 'react-i18next'
import { userApi } from '../api'
import EmployeeBudget from '../components/EmployeeBudget'
import { formatUsd, orgNodeText } from '../utils'
import { useFormDirty } from '../hooks/useFormDirty'

const { Title } = Typography

const UserDetailPage: React.FC = () => {
  const { t } = useTranslation()
  const readOnly = isAuditor()
  const { id } = useParams<{ id: string }>()
  const delivery = useKeyDelivery(id)
  const [user, setUser] = useState<any>(null)
  const [loading, setLoading] = useState(true)

  const [editOpen, setEditOpen] = useState(false)
  const [editForm] = Form.useForm()
  const editDirty = useFormDirty(editForm)
  const navigate = useNavigate()

  useEffect(() => { if (id) loadUser() }, [id])

  const loadUser = async () => {
    setLoading(true)
    try {
      const res = await userApi.get(id!)
      setUser(res.data)
    } catch (err) {
      message.error(t('users.loadFailed'))
    } finally {
      setLoading(false)
    }
  }

  const change = (action: 'rotate-key' | 'deactivate' | 'revoke-key', title: string) => delivery.request({
    title,
    submit: async password => {
      const response = await userApi.changeKey(id!, action, user.auth_version, password)
      setUser({ ...user, is_active: response.data.is_active, sk_prefix: response.data.sk_prefix, auth_version: response.data.auth_version })
      return response.data.secret_key
    },
  })

  const handleEdit = async (values: any) => {
    try {
      await userApi.update(id!, values)
      message.success(t('users.updateSuccess'))
      setEditOpen(false)
      loadUser()
    } catch (err: any) {
      message.error(err.response?.data?.error?.message || t('common.failed'))
    }
  }


  if (loading) return <Spin size="large" style={{ display: 'block', margin: '100px auto' }} />
  if (!user) return <div>{t('users.userNotFound')}</div>

  const quota = user.quota
  const usagePct = quota && quota.amount_microcents > 0
    ? (quota.used_microcents / quota.amount_microcents * 100)
    : 0

  return (
    <div>
      <Space style={{ marginBottom: 16 }}>
        <Button onClick={() => navigate('/users')}>{t('users.backToList')}</Button>
        <Title level={4} style={{ margin: 0 }}>{user.name}</Title>
      </Space>
      <Card title={t('users.basicInfo')} extra={!readOnly &&
        <Space>
          <Button onClick={() => { editForm.setFieldsValue(user); editDirty.takeSnapshot(); setEditOpen(true) }}>{t('common.edit')}</Button>
          {adminRole() === 'super_admin' && user.is_active && <>
            <Button onClick={() => change('rotate-key', t('users.confirmRotateKey'))}>{t(user.sk_prefix ? 'users.rotateKey' : 'keys.issue')}</Button>
            {user.sk_prefix && <Button danger onClick={() => change('revoke-key', t('keys.revoke'))}>{t('keys.revoke')}</Button>}
            <Button danger onClick={() => change('deactivate', t('users.confirmDeactivate'))}>{t('users.deactivate')}</Button>
          </>}
        </Space>
      }>
        <Descriptions column={2}>
          <Descriptions.Item label={t('users.id')}>{user.id}</Descriptions.Item>
          <Descriptions.Item label={t('common.employeeId')}>{user.employee_id}</Descriptions.Item>
          <Descriptions.Item label={t('common.email')}>{user.email}</Descriptions.Item>
          <Descriptions.Item label={t('common.status')}>{user.is_active ? <Tag color="green">{t('common.enabled')}</Tag> : <Tag color="red">{t('common.disabled')}</Tag>}</Descriptions.Item>
          {/* Use memberships for departments and show historical divisions and teams only when present. */}
          {user.business_unit && <Descriptions.Item label={t('common.businessUnit')}>{user.business_unit}</Descriptions.Item>}
          <Descriptions.Item label={t('common.department')}>{orgNodeText(user.org_nodes, user.department)}</Descriptions.Item>
          {user.team && <Descriptions.Item label={t('common.team')}>{user.team}</Descriptions.Item>}
          {!readOnly &&  <Descriptions.Item label={t('users.skPrefix')}>{user.sk_prefix || '-'}</Descriptions.Item>}
          <Descriptions.Item label={t('common.createdAt')}>{user.created_at}</Descriptions.Item>
          <Descriptions.Item label={t('common.updatedAt')}>{user.updated_at}</Descriptions.Item>
        </Descriptions>
        {delivery.dialog}
      </Card>
      {quota && (
        <Card title={t('users.quotaInfo')} style={{ marginTop: 16 }}>
          <Descriptions column={{ xs: 1, sm: 2 }}>
            <Descriptions.Item label={t('budget.total')}>{formatUsd(quota.amount_microcents)}</Descriptions.Item>
            <Descriptions.Item label={t('budget.remaining')}>{formatUsd(quota.remaining_microcents)}</Descriptions.Item>
            <Descriptions.Item label={t('users.currentUsed')}>{formatUsd(quota.used_microcents)}</Descriptions.Item>
            <Descriptions.Item label={t('users.periodStart')}>{quota.period_start}</Descriptions.Item>
            <Descriptions.Item label={t('users.usageRate')}><Progress percent={Math.round(usagePct)} size="small" /></Descriptions.Item>
          </Descriptions>
          {!readOnly && <EmployeeBudget key={user.id} user={user} refresh={loadUser} />}
        </Card>
      )}
      <Modal title={t('users.editUser')} open={editOpen} onCancel={() => setEditOpen(false)} onOk={() => editForm.submit()} okButtonProps={{ disabled: !editDirty.dirty }} destroyOnHidden>
        <Form form={editForm} onFinish={handleEdit} onValuesChange={editDirty.onValuesChange} layout="vertical">
          <Form.Item name="name" label={t('common.name')}><Input /></Form.Item>
          <Form.Item name="business_unit" label={t('common.businessUnit')}><Input /></Form.Item>
          <Form.Item name="department" label={t('common.department')}><Input /></Form.Item>
          <Form.Item name="team" label={t('common.team')}><Input /></Form.Item>
        </Form>
      </Modal>
    </div>
  )
}

export default UserDetailPage

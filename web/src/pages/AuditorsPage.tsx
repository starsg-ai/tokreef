import { useEffect, useState } from 'react'
import { Button, Card, Form, Input, Modal, Switch, Table, message } from 'antd'
import { useTranslation } from 'react-i18next'
import api from '../api/client'

export default function AuditorsPage() {
  const { t } = useTranslation()
  const [accounts, setAccounts] = useState<any[]>([])
  const [open, setOpen] = useState(false)
  const [busy, setBusy] = useState(false)
  const [form] = Form.useForm()
  const load = async () => { const res = await api.get('/auditors'); setAccounts(res.data.accounts) }
  useEffect(() => { load().catch(() => message.error(t('common.failed'))) }, [])
  const create = async (values: any) => {
    setBusy(true)
    try { await api.post('/auditors', values); setOpen(false); form.resetFields(); await load() }
    catch (err: any) { message.error(err.response?.data?.error?.message || t('common.failed')) }
    finally { setBusy(false) }
  }
  return <Card title={t('auditors.title')} extra={<Button type="primary" onClick={() => setOpen(true)}>{t('auditors.create')}</Button>}>
    <Table dataSource={accounts} rowKey="id" columns={[
      { title: t('auditors.username'), dataIndex: 'username' },
      { title: t('common.name'), dataIndex: 'display_name' },
      { title: t('auditors.role'), render: () => t('auditors.readOnly') },
      { title: t('common.status'), dataIndex: 'is_active', render: (active, row) => <Switch checked={active} onChange={value => {
        Modal.confirm({ title: value ? t('auditors.enable') : t('auditors.disable'), onOk: async () => {
          try { await api.patch(`/auditors/${row.id}`, { is_active: value }); await load() }
          catch (err: any) {
            message.error(err.response?.data?.error?.message || t('common.failed'))
            throw err
          }
        } })
      }} /> },
    ]} />
    <Modal title={t('auditors.create')} open={open} onCancel={() => setOpen(false)} onOk={() => form.submit()} confirmLoading={busy}>
      <Form form={form} layout="vertical" onFinish={create}>
        <Form.Item name="username" label={t('auditors.username')} rules={[{ required: true, whitespace: true }]}><Input autoComplete="off" /></Form.Item>
        <Form.Item name="display_name" label={t('common.name')} rules={[{ required: true, whitespace: true }]}><Input /></Form.Item>
        <Form.Item name="password" label={t('auditors.password')} rules={[{ required: true, min: 8 }]}><Input.Password autoComplete="new-password" /></Form.Item>
      </Form>
    </Modal>
  </Card>
}

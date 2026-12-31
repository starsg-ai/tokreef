import { useCallback, useEffect, useState } from 'react'
import { Alert, Button, DatePicker, Drawer, Form, Input, Modal, Select, Space, Table, Typography, message } from 'antd'
import { useTranslation } from 'react-i18next'
import api from '../api/client'
import { adminRole } from '../permissions'

interface Receipt {
  request_id: string
  user_id: string
  model_name: string
  upstream_model: string
  operation: string
  route_ref: string
  provider_request_id: string
  reason: string
  state: string
  gmt_create: number
}

export default function DispatchReview() {
  const { t } = useTranslation()
  const [open, setOpen] = useState(false)
  const [state, setState] = useState('review')
  const [params, setParams] = useState<Record<string, string | number>>({})
  const [page, setPage] = useState(1)
  const [rows, setRows] = useState<Receipt[]>([])
  const [total, setTotal] = useState(0)
  const [selected, setSelected] = useState<Receipt>()
  const [evidence, setEvidence] = useState('')
  const [loading, setLoading] = useState(false)
  const [saving, setSaving] = useState(false)
  const [refresh, setRefresh] = useState(0)
  const reload = useCallback(() => setRefresh(x => x + 1), [])

  useEffect(() => {
    if (!open) return
    const controller = new AbortController()
    setLoading(true)
    setRows([])
    setTotal(0)
    api.get('/settlement-intents', { params: { ...params, state, page }, signal: controller.signal })
      .then(({ data }) => {
        if (controller.signal.aborted) return
        setRows(data.records)
        setTotal(data.total)
      })
      .catch(() => { if (!controller.signal.aborted) message.error(t('dispatch.failed')) })
      .finally(() => { if (!controller.signal.aborted) setLoading(false) })
    return () => controller.abort()
  }, [open, params, state, page, refresh, t])

  async function close() {
    if (!selected) return
    setSaving(true)
    try {
      await api.post('/settlement-intents/' + encodeURIComponent(selected.request_id) + '/close', { reference: evidence })
      setSelected(undefined)
      if (rows.length === 1 && page > 1) setPage(page - 1)
      reload()
    } catch {
      message.error(t('dispatch.closeFailed'))
    } finally {
      setSaving(false)
    }
  }

  return <>
    <Button onClick={() => setOpen(true)}>{t('dispatch.title')}</Button>
    <Drawer width="min(1140px, 100vw)" open={open} title={t('dispatch.title')} onClose={() => setOpen(false)}>
      <Space direction="vertical" size="middle" style={{ width: '100%' }}>
        <Alert showIcon type="info" message={t('dispatch.hint')} />
        <Space wrap>
          <Select aria-label={t('dispatch.state')} value={state} style={{ width: 180 }}
            onChange={value => { setState(value); setPage(1) }}
            options={['review', 'pending', 'closed'].map(value => ({ value, label: t('dispatch.' + value) }))} />
          <Button onClick={reload}>{t('dispatch.refresh')}</Button>
        </Space>
        <Form layout="inline" onFinish={({ range, ...values }) => {
          setParams({ ...values, start: range?.[0].startOf('day').valueOf(), end: range?.[1].endOf('day').valueOf() })
          setPage(1)
        }}>
          {['request_id', 'user_id', 'model'].map(key => <Form.Item key={key} name={key} style={{ marginBottom: 8 }}>
            <Input allowClear maxLength={256} placeholder={t('dispatch.' + key)} />
          </Form.Item>)}
          <Form.Item name="range"><DatePicker.RangePicker /></Form.Item>
          <Button type="primary" htmlType="submit">{t('usage.query')}</Button>
        </Form>
        <Table<Receipt> rowKey="request_id" dataSource={rows} loading={loading} scroll={{ x: 1080 }}
          pagination={{ current: page, pageSize: 25, total, showSizeChanger: false, onChange: setPage }}
          expandable={{ expandedRowRender: r => <Space direction="vertical">
            {r.upstream_model && r.upstream_model !== r.model_name && (
              <Typography.Text>{t('models.upstreamModelId')} · {r.upstream_model}</Typography.Text>
            )}
            <Typography.Text copyable>{r.request_id}</Typography.Text>
            <Typography.Text>{t('dispatch.provider')} · {r.provider_request_id || '—'}</Typography.Text>
            <Typography.Text>{t('dispatch.route')} · {r.route_ref}</Typography.Text>
          </Space> }}
          columns={[
            { title: t('usage.timestamp'), dataIndex: 'gmt_create', width: 195, render: v => new Date(v).toLocaleString() },
            { title: t('dispatch.user_id'), dataIndex: 'user_id', ellipsis: true },
            { title: t('usage.model'), dataIndex: 'model_name', ellipsis: true },
            { title: t('dispatch.operation'), dataIndex: 'operation', width: 125 },
            { title: t('dispatch.reason'), dataIndex: 'reason', width: 200, render: v => v ? t('dispatch.' + v) : '—' },
            { title: t('dispatch.request_id'), dataIndex: 'request_id', ellipsis: true },
            { key: 'action', width: 172, render: (_, r) => r.state === 'review' && adminRole() === 'super_admin'
              ? <Button onClick={() => { setSelected(r); setEvidence('') }}>{t('dispatch.close')}</Button> : null },
          ]} />
      </Space>
    </Drawer>
    <Modal title={t('dispatch.close')} open={!!selected} onCancel={() => setSelected(undefined)} onOk={close}
      confirmLoading={saving} okButtonProps={{ disabled: !/^[a-zA-Z0-9_.-]{3,96}$/.test(evidence) || evidence.startsWith('sk-') }}>
      <p>{selected?.request_id}</p>
      <p>{t('dispatch.evidence')}</p>
      <Input aria-label={t('dispatch.reference')} value={evidence} maxLength={96} onChange={e => setEvidence(e.target.value)} />
    </Modal>
  </>
}

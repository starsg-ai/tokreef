import { adminRole } from '../permissions'
import React, { useEffect, useState } from 'react'
import { Card, Table, Switch, Button, message, Typography, Modal, Form, Input, InputNumber, Space, Tag, Radio } from 'antd'
import { PlusOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { modelApi } from '../api'
import { formatMoney, dollarsToCents, centsToDollars, currencySymbol } from '../utils'
import { useFormDirty } from '../hooks/useFormDirty'

const { Title } = Typography

// Form field, API field and label of each cache price. An empty price is derived
// by the server, so it must be sent as null and never as zero.
const cachePrices = [
  { field: 'cache_read_dollars', api: 'cache_read_price_per_million_cents', label: 'cacheReadPrice', hint: 'cacheReadPriceHint' },
  { field: 'cache_5m_dollars', api: 'cache_creation_5m_price_per_million_cents', label: 'cache5mPrice', hint: 'cache5mPriceHint' },
  { field: 'cache_1h_dollars', api: 'cache_creation_1h_price_per_million_cents', label: 'cache1hPrice', hint: 'cache1hPriceHint' },
]

const splitCachePrices = (values: Record<string, any>) => {
  const rest = { ...values }
  const prices: Record<string, number | null> = {}
  for (const { field, api } of cachePrices) {
    prices[api] = rest[field] == null ? null : dollarsToCents(rest[field])
    delete rest[field]
  }
  return { rest, prices }
}

const tokenPrices = [
  { field: 'input_price_dollars', api: 'input_price_per_million_tokens_cents', label: 'inputPrice' },
  { field: 'output_price_dollars', api: 'output_price_per_million_tokens_cents', label: 'outputPrice' },
]

const TokenPriceFields: React.FC<{ currency?: string }> = ({ currency }) => {
  const { t } = useTranslation()
  return <>{tokenPrices.map(({ field, label }) => (
    <Form.Item key={field} name={field} label={t(`models.${label}`)} rules={[{ required: true }]}>
      <InputNumber min={0} step={0.01} precision={2} style={{ width: '100%' }} prefix={currencySymbol(currency)} />
    </Form.Item>
  ))}</>
}

const CachePriceFields: React.FC<{ currency?: string }> = ({ currency }) => {
  const { t } = useTranslation()
  return <>
    {cachePrices.map(({ field, label, hint }) => (
      <Form.Item key={field} name={field} label={t(`models.${label}`)} extra={t(`models.${hint}`)}>
        <InputNumber min={0} step={0.01} precision={2} style={{ width: '100%' }} prefix={currencySymbol(currency)} />
      </Form.Item>
    ))}
  </>
}

const ModelListPage: React.FC = () => {
  const { t } = useTranslation()
  const readOnly = adminRole() !== 'super_admin'
  const [mode, setMode] = useState('rules')
  const [execution, setExecution] = useState('observe')
  const [guardDefault, setGuardDefault] = useState(true)
  const [models, setModels] = useState<any[]>([])
  const [loading, setLoading] = useState(false)
  const [editOpen, setEditOpen] = useState(false)
  const [editModel, setEditModel] = useState<any>(null)
  const [editForm] = Form.useForm()
  const editDirty = useFormDirty(editForm)
  const editCurrency = Form.useWatch('currency', editForm) || editModel?.currency || 'USD'
  const [createOpen, setCreateOpen] = useState(false)
  const [createForm] = Form.useForm()
  const createCurrency = Form.useWatch('currency', createForm)

  useEffect(() => { loadModels() }, [])

  const loadModels = async () => {
    setLoading(true)
    try {
      const res = await modelApi.list()
      setExecution(res.data.review_enforcement || 'observe')
      setMode(res.data.review_mode || 'rules')
      setGuardDefault(res.data.anti_distillation_enabled ?? true)
      setModels(res.data.models || [])
    } catch {} finally {
      setLoading(false)
    }
  }

  const toggleModel = async (id: string, enabled: boolean) => {
    try {
      if (enabled) {
        await modelApi.enable(id)
      } else {
        await modelApi.disable(id)
      }
      message.success(enabled ? t('models.enabled') : t('models.disabled'))
      loadModels()
    } catch (err: any) {
      message.error(err.response?.data?.error?.message || t('common.failed'))
    }
  }

  const openEdit = (model: any) => {
    setEditModel(model)
    const prices = Object.fromEntries([...tokenPrices, ...cachePrices].map(({ field, api }) =>
      [field, model[api] == null ? null : centsToDollars(model[api])]))
    editForm.setFieldsValue({ ...model, ...prices, currency: model.currency || 'USD' })
    editDirty.takeSnapshot()
    setEditOpen(true)
  }

  const handleEdit = async (values: any) => {
    try {
      const { rest, prices } = splitCachePrices(values)
      const patch: Record<string, unknown> = {}
      for (const key of ['display_name', 'upstream_model_id']) {
        if ((rest[key] ?? '') !== (editModel[key] ?? '')) patch[key] = rest[key]
      }
      if (rest.prompt_guard_policy && rest.prompt_guard_policy !== (editModel.prompt_guard_policy ?? 'inherit')) {
        patch.prompt_guard_policy = rest.prompt_guard_policy
      }
      if (rest.prompt_guard_profile && rest.prompt_guard_profile !== (editModel.prompt_guard_profile ?? 'general')) {
        patch.prompt_guard_profile = rest.prompt_guard_profile
      }
      const originalCurrency = editModel.currency || 'USD'
      const switching = rest.currency !== originalCurrency
      if (switching) patch.currency = rest.currency
      for (const { field, api } of tokenPrices) {
        const cents = dollarsToCents(rest[field])
        if (switching || cents !== editModel[api]) patch[api] = cents
      }
      const changed = cachePrices.filter(({ api }) => switching || prices[api] !== (editModel[api] ?? null))
      if (changed.length) {
        patch.cache_prices = Object.fromEntries(changed.map(({ api }) => [api, prices[api]]))
      }
      if (patch.cache_prices || tokenPrices.some(({ api }) => api in patch)) {
        patch.expected_currency = originalCurrency
      }
      await modelApi.update(editModel.id, patch)
      message.success(t('models.updateSuccess'))
      setEditOpen(false)
      loadModels()
    } catch (err: any) {
      if (err.response?.status === 409) {
        message.error(t('models.currencyConflict'))
        loadModels()
        setEditOpen(false)
        return
      }
      message.error(err.response?.data?.error?.message || t('common.failed'))
    }
  }

  const handleCreate = async (values: any) => {
    try {
      const { rest: fields, prices } = splitCachePrices(values)
      const { input_price_dollars, output_price_dollars, ...rest } = fields
      await modelApi.create({
        ...rest,
        input_price_per_million_tokens_cents: dollarsToCents(input_price_dollars ?? 0),
        output_price_per_million_tokens_cents: dollarsToCents(output_price_dollars ?? 0),
        cache_prices: prices,
      })
      message.success(t('models.createSuccess'))
      createForm.resetFields()
      setCreateOpen(false)
      loadModels()
    } catch (err: any) {
      message.error(err.response?.data?.error?.message || t('models.createFailed'))
    }
  }

  const currencyField = (editing: boolean) => (
    <Form.Item name="currency" label={t('models.currency')} initialValue={editing ? undefined : 'USD'}
      extra={t(editing && editModel?.can_change_currency ? 'models.currencyReset' : 'models.currencyRule')}>
      <Radio.Group disabled={editing && !editModel?.can_change_currency} onChange={() => {
        const form = editing ? editForm : createForm
        form.setFieldsValue(Object.fromEntries([...tokenPrices, ...cachePrices].map(({ field }) => [field, null])))
      }}>
        {editing && editModel?.currency && !['USD', 'CNY'].includes(editModel.currency) && (
          <Radio disabled value={editModel.currency}>{editModel.currency}</Radio>
        )}
        <Radio value="USD">{t('billing.currencyUSD')}</Radio>
        <Radio value="CNY">{t('billing.currencyCNY')}</Radio>
      </Radio.Group>
    </Form.Item>
  )

  const guardField = (<>
    <Form.Item name="prompt_guard_profile" label={t('review.templates')} initialValue="general">
      <Radio.Group>
        <Radio value="general">{t('review.general')}</Radio>
        <Radio value="gemini">{t('review.gemini')}</Radio>
      </Radio.Group>
    </Form.Item>
    <Form.Item name="prompt_guard_policy" label={t('models.guard')} initialValue="inherit">
      <Radio.Group>
        <Radio value="inherit">{t('models.guardInherit', { state: t(guardDefault ? 'models.enabled' : 'models.disabled') })}</Radio>
        <Radio value="anti_distillation">{t('models.guardOn')}</Radio>
        <Radio value="off">{t('models.guardOff')}</Radio>
      </Radio.Group>
    </Form.Item>
  </>)

  return (
    <Card>
      <div style={{ display: 'flex', justifyContent: 'space-between', flexWrap: 'wrap', gap: 12, marginBottom: 16 }}>
        <Title level={4} style={{ margin: 0 }}>{t('models.title')}</Title>
        {!readOnly && (
          <Button type="primary" icon={<PlusOutlined />} onClick={() => setCreateOpen(true)}>
            {t('models.createModel')}
          </Button>
        )}
      </div>
      <Table
        dataSource={models}
        rowKey="id"
        loading={loading}
        scroll={{ x: 980 }}
        columns={[
          { title: t('models.modelName'), dataIndex: 'model_name', key: 'name' },
          { title: t('models.displayName'), dataIndex: 'display_name', key: 'display' },
          {
            title: t('models.guard'), key: 'guard',
            render: (_: any, r: any) => {
              const inherited = (r.prompt_guard_policy ?? 'inherit') === 'inherit'
              const enabled = inherited ? guardDefault : r.prompt_guard_policy === 'anti_distillation'
              return <Space direction="vertical" size={0}><Tag color={enabled ? 'green' : 'default'}>
                {t(enabled ? 'models.enabled' : 'models.disabled')} · {t(inherited ? 'models.guardGlobal' : 'models.guardOverride')}
              </Tag>{enabled && <Typography.Text type="secondary" style={{ fontSize: 12 }}>
                {t('review.' + execution)} · {t('review.' + mode)} · {t('review.' + (r.prompt_guard_profile || 'general'))}
              </Typography.Text>}</Space>
            },
          },
          { title: t('models.inputPrice'), dataIndex: 'input_price_per_million_tokens_cents', key: 'inp', render: (v: number, r: any) => formatMoney(v ?? 0, r.currency) },
          { title: t('models.outputPrice'), dataIndex: 'output_price_per_million_tokens_cents', key: 'out', render: (v: number, r: any) => formatMoney(v ?? 0, r.currency) },
          {
            title: t('models.enable'), key: 'enabled',
            render: (_: any, r: any) => readOnly ? (r.is_enabled ? t('common.enabled') : t('common.disabled')) : <Switch checked={r.is_enabled} onChange={(v) => toggleModel(r.id, v)} />,
          },
          {
            title: t('common.actions'), key: 'action',
            render: (_: any, r: any) => <Button type="link" onClick={() => openEdit(r)}>{t('common.edit')}</Button>,
          },
        ].filter(c => !readOnly || c.key !== 'action')}
      />
      <Modal title={t('models.editModel')} open={editOpen} onCancel={() => setEditOpen(false)} onOk={() => editForm.submit()} okButtonProps={{ disabled: !editDirty.dirty }} destroyOnHidden>
        <Form form={editForm} onFinish={handleEdit} onValuesChange={editDirty.onValuesChange} layout="vertical">
          <Form.Item name="display_name" label={t('models.displayName')}><Input /></Form.Item>
          <Form.Item name="upstream_model_id" label={t('models.upstreamModelId')} extra={t('models.upstreamModelIdHint')}><Input /></Form.Item>
          {currencyField(true)}
          <TokenPriceFields currency={editCurrency} />
          {guardField}
          <CachePriceFields currency={editCurrency} />
        </Form>
      </Modal>
      <Modal title={t('models.createModel')} open={createOpen} onCancel={() => setCreateOpen(false)} onOk={() => createForm.submit()} destroyOnHidden>
        <Form form={createForm} onFinish={handleCreate} layout="vertical">
          <Form.Item name="model_name" label={t('models.modelName')} rules={[{ required: true, message: t('models.modelNameRequired') }]}>
            <Input placeholder="e.g. gpt-4o, claude-sonnet-4-20250514" />
          </Form.Item>
          <Form.Item name="display_name" label={t('models.displayName')}>
            <Input placeholder="e.g. GPT-4o, Claude Sonnet 4" />
          </Form.Item>
          <Form.Item name="upstream_model_id" label={t('models.upstreamModelId')} extra={t('models.upstreamModelIdHint')}>
            <Input placeholder={t('models.modelName')} />
          </Form.Item>
          {currencyField(false)}
          <TokenPriceFields currency={createCurrency} />
          {guardField}
          <CachePriceFields currency={createCurrency} />
        </Form>
      </Modal>
    </Card>
  )
}

export default ModelListPage

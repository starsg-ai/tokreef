import { useEffect, useState } from 'react'
import { Alert, Checkbox, Form, InputNumber, Select, Space, Spin } from 'antd'
import { useTranslation } from 'react-i18next'
import { publicApi, quotaApi } from '../api'
import { adminRole } from '../permissions'
import { dollarsToMicrocents, formatUsd, microcentsToDollars } from '../utils'

export type Opening = { amount_microcents: number; models: string[] }

export default function BudgetOpening({ count }: { count: number }) {
  const { t } = useTranslation()
  const form = Form.useFormInstance()
  const canGrant = adminRole() === 'super_admin'
  const [only, setOnly] = useState(!canGrant)
  const [options, setOptions] = useState<string[]>()
  const [failed, setFailed] = useState(false)
  const [amount, setAmount] = useState(0)
  const [models, setModels] = useState<string[]>([])
  const [approved, setApproved] = useState(false)

  useEffect(() => {
    if (!canGrant) return
    let active = true
    Promise.all([quotaApi.getGlobal(), publicApi.listModels()]).then(([config, catalog]) => {
      if (!active) return
      const names = catalog.data.models.map((m: { model_name: string }) => m.model_name)
      setModels(names)
      setOptions(names)
      setAmount(config.data.default_monthly_microcents)
    }).catch(() => { if (active) setFailed(true) })
    return () => { active = false }
  }, [canGrant])

  useEffect(() => {
    form.setFieldValue('opening', !only && approved && amount > 0 && models.length
      ? { amount_microcents: amount, models } : undefined)
  }, [form, only, approved, amount, models])

  return <Space direction="vertical" style={{ width: '100%' }}>
    <Checkbox checked={only} disabled={!canGrant} onChange={e => {
      setOnly(e.target.checked)
      setApproved(false)
    }}>{t('budget.only')}</Checkbox>
    {!only && (failed ? <Alert type="error" message={t('budget.failed')} /> : !options ? <Spin /> :
      !options.length ? <Alert type="warning" message={t('budget.empty')} /> : <>
        <Form.Item label={t('budget.monthly')}>
          <InputNumber prefix="$" min={0} precision={2} max={90071992} value={microcentsToDollars(amount)}
            onChange={value => { setApproved(false); setAmount(dollarsToMicrocents(value ?? 0)) }} />
        </Form.Item>
        <Form.Item label={t('budget.models')}>
          <Select mode="multiple" allowClear value={models} options={options.map(value => ({ value }))}
            onChange={value => { setApproved(false); setModels(value) }} />
        </Form.Item>
        <Alert message={t('budget.review', { count, total: formatUsd(amount * count) })} />
        <Checkbox checked={approved} disabled={!amount || !models.length}
          onChange={e => setApproved(e.target.checked)}>{t('budget.approve')}</Checkbox>
      </>)}
    <Form.Item name="opening" rules={[{ required: !only, message: t('budget.missing') }]}>
      <FormValue />
    </Form.Item>
  </Space>
}

function FormValue() { return null }

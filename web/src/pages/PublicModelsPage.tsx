import { useEffect, useState } from 'react'
import { Table, Typography, Spin, Alert } from 'antd'
import { useTranslation } from 'react-i18next'
import { formatMoney } from '../utils'

const { Title } = Typography

interface PublicModel {
  model_name: string
  currency: string
  display_name: string | null
  input_price_per_million_tokens_cents: number
  output_price_per_million_tokens_cents: number
}

const PublicModelsPage = () => {
  const { t } = useTranslation()
  const [models, setModels] = useState<PublicModel[]>([])
  const [loading, setLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    fetch('/public/v1/models')
      .then(res => {
        if (!res.ok) throw new Error(`HTTP ${res.status}`)
        return res.json()
      })
      .then(data => setModels(data.models || []))
      .catch(err => setError(err.message))
      .finally(() => setLoading(false))
  }, [])

  const columns = [
    {
      title: t('publicModels.modelName'),
      dataIndex: 'model_name',
      key: 'model_name',
    },
    {
      title: t('publicModels.displayName'),
      dataIndex: 'display_name',
      key: 'display_name',
      render: (v: string | null) => v || '-',
    },
    {
      title: t('models.inputPrice'),
      dataIndex: 'input_price_per_million_tokens_cents',
      key: 'input_price',
      render: (v: number, model: PublicModel) => formatMoney(v, model.currency),
    },
    {
      title: t('models.outputPrice'),
      dataIndex: 'output_price_per_million_tokens_cents',
      key: 'output_price',
      render: (v: number, model: PublicModel) => formatMoney(v, model.currency),
    },
  ]

  if (loading) return <Spin size="large" style={{ display: 'block', margin: '100px auto' }} />
  if (error) return <Alert type="error" message={error} style={{ margin: 24 }} />

  return (
    <div style={{ padding: 24 }}>
      <Title level={4}>{t('publicModels.title')}</Title>
      <Table
        dataSource={models}
        columns={columns}
        rowKey="model_name"
        pagination={false}
        size="middle"
      />
    </div>
  )
}

export default PublicModelsPage

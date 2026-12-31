import BudgetOpening, { type Opening } from '../components/BudgetOpening'
import { adminRole } from '../permissions'
import { useKeyDelivery } from '../components/useKeyDelivery'
import React, { useState, useEffect } from 'react'
import { Card, Modal, Form, Upload, Button, message, Table, Typography, Space } from 'antd'
import { UploadOutlined, DownloadOutlined } from '@ant-design/icons'
import { useNavigate } from 'react-router-dom'
import { useTranslation } from 'react-i18next'
import { userApi } from '../api'

const { Title } = Typography

const UserImportPage: React.FC = () => {
  const { t } = useTranslation()
  const delivery = useKeyDelivery()
  const [importing, setImporting] = useState(false)
  const [result, setResult] = useState<any>(null)
  const [history, setHistory] = useState<any[]>([])
  const navigate = useNavigate()

  useEffect(() => { loadHistory() }, [])

  const loadHistory = async () => {
    try {
      const res = await userApi.importHistory()
      setHistory(res.data.imports || [])
    } catch {}
  }

  const [batch, setBatch] = useState<{ file: File; count: number }>()
  const handleUpload = async (file: File) => {
    const rows = (await file.text()).match(/(?:[^"\r\n]|"[^"]*")+/g) || []
    if (rows.length < 2) message.error(t('users.importFailed'))
    else setBatch({ file, count: rows.length - 1 })
    return false
  }
  const upload = async ({ opening }: { opening?: Opening }) => {
    if (!batch || importing) return
    setImporting(true)
    try {
      const res = await userApi.importCsv(batch.file, batch.count, opening)
      setBatch(undefined)
      setResult(res.data)
      message.success(t('users.importComplete'))
      loadHistory()
    } catch (err: any) {
      message.error(err.response?.data?.error?.message || t('users.importFailed'))
    } finally {
      setImporting(false)
    }
    return false
  }

  const downloadResult = async (batchId: string, password?: string) => {
    try {
      const res = password ? await userApi.downloadKeys(batchId, password) : await userApi.importResult(batchId)
      const url = URL.createObjectURL(new Blob([res.data]))
      const a = document.createElement('a')
      a.href = url
      a.download = password ? `credentials_${batchId}.csv` : `import_result_${batchId}.csv`
      a.click()
      URL.revokeObjectURL(url)
    } catch (err: any) {
      message.error(err.response?.data?.error?.message || t('users.downloadFailed'))
    }
  }

  return (
    <div>
      {delivery.dialog}
      <Modal title={batch?.file.name} open={!!batch} destroyOnHidden footer={null} onCancel={() => setBatch(undefined)}>
        <Form layout="vertical" preserve={false} onFinish={upload}>
          <BudgetOpening count={batch?.count ?? 0} />
          <Button type="primary" htmlType="submit" loading={importing}>{t('budget.confirm')}</Button>
        </Form>
      </Modal>
      <Space style={{ marginBottom: 16 }}>
        <Button onClick={() => navigate('/users')}>{t('users.backToList')}</Button>
        <Title level={4} style={{ margin: 0 }}>{t('users.importTitle')}</Title>
      </Space>
      <Card title={t('users.uploadCsv')} style={{ marginBottom: 16 }}>
        <p>{t('users.csvFormat')}</p><p>{t('keys.batch')}</p>
        <Upload
          accept=".csv"
          beforeUpload={handleUpload}
          showUploadList={false}
        >
          <Button icon={<UploadOutlined />} loading={importing}>{t('users.selectFile')}</Button>
        </Upload>
        {result && (
          <div style={{ marginTop: 16 }}>
            <p>{t('users.importResult', { total: result.total, success: result.success, skipped: result.skipped, failed: result.failed })}</p>
          </div>
        )}
      </Card>
      <Card title={t('users.importHistory')}>
        <Table
          dataSource={history}
          rowKey="id"
          size="small"
          columns={[
            { title: t('users.fileName'), dataIndex: 'file_name', key: 'file' },
            { title: t('users.totalRows'), dataIndex: 'total_rows', key: 'total' },
            { title: t('users.success'), dataIndex: 'success_count', key: 'success' },
            { title: t('users.skipped'), dataIndex: 'skipped_count', key: 'skipped' },
            { title: t('users.failed'), dataIndex: 'failed_count', key: 'failed' },
            { title: t('common.status'), dataIndex: 'status', key: 'status' },
            { title: t('common.createdAt'), dataIndex: 'created_at', key: 'time' },
            {
              title: t('common.actions'), key: 'action',
              render: (_: any, record: any) => (
                record.result_expired
                  ? <span style={{ color: 'rgba(0,0,0,0.25)' }}>{t('users.expired')}</span>
                  : <Space>
                    <Button type="link" icon={<DownloadOutlined />} onClick={() => downloadResult(record.id)}>{t('users.downloadResult')}</Button>
                    {record.can_download_keys && adminRole() === 'super_admin' && <Button onClick={() => delivery.request({
                      title: t('keys.download'), submit: password => downloadResult(record.id, password),
                    })}>{t('keys.download')}</Button>}
                  </Space>
              ),
            },
          ]}
        />
      </Card>
    </div>
  )
}

export default UserImportPage

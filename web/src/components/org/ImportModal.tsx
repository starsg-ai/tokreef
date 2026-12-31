import { useState } from 'react'
import { Modal, Button, Upload, Space, Typography, message } from 'antd'
import { UploadOutlined, DownloadOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import type { UploadProps } from 'antd'
import { ORG_CSV_TEMPLATE, MEMBERS_CSV_TEMPLATE, MANAGERS_CSV_TEMPLATE, downloadCsv } from './csv'

const { Text } = Typography

type ImportKind = 'orgs' | 'members' | 'managers'

// Import CSV templates for nodes, members and managers with per-row errors.
export default function ImportModal({
  open,
  onClose,
  importers,
  onImported,
}: {
  open: boolean
  onClose: () => void
  importers: { orgs: (f: File) => Promise<any>; members: (f: File) => Promise<any>; managers: (f: File) => Promise<any> }
  onImported: () => void
}) {
  const { t } = useTranslation()
  const [result, setResult] = useState<any>(null)

  const kindLabel: Record<ImportKind, string> = {
    orgs: t('orgQuota.importKindOrgs'),
    members: t('orgQuota.importKindMembers'),
    managers: t('orgQuota.importKindManagers'),
  }

  const uploadProps = (kind: ImportKind): UploadProps => ({
    beforeUpload: async (file) => {
      try {
        const data = await importers[kind](file as File)
        setResult({ kind, ...data })
        message.success(t('orgQuota.importDone', { ok: data.ok, failed: data.failed }))
        onImported()
      } catch (e: any) {
        message.error(e?.response?.data?.message || t('orgQuota.importFailed'))
      }
      return Upload.LIST_IGNORE
    },
    accept: '.csv',
    showUploadList: false,
  })

  const rows: { kind: ImportKind; file: string; template: string; hint: string }[] = [
    { kind: 'orgs', file: 'org.csv', template: ORG_CSV_TEMPLATE, hint: t('orgQuota.orgCsvHint') },
    { kind: 'members', file: 'members.csv', template: MEMBERS_CSV_TEMPLATE, hint: t('orgQuota.membersCsvHint') },
    { kind: 'managers', file: 'managers.csv', template: MANAGERS_CSV_TEMPLATE, hint: t('orgQuota.managersCsvHint') },
  ]

  return (
    <Modal title={t('orgQuota.importTitle')} open={open} onCancel={onClose} width={560}
      footer={<Button onClick={onClose}>{t('orgQuota.close')}</Button>}>
      <Space direction="vertical" style={{ width: '100%' }} size="middle">
        <Text type="secondary" style={{ fontSize: 13 }}>
          {t('orgQuota.importOrder')}
        </Text>
        {rows.map((r) => (
          <div key={r.kind}
            style={{ border: '1px solid var(--tokreef-card-border)', borderRadius: 8, padding: '12px 14px' }}>
            <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', gap: 12 }}>
              <code style={{ fontFamily: 'var(--tokreef-mono)', fontSize: 13, color: 'var(--tokreef-ink)' }}>{r.file}</code>
              <Space size="small">
                <Upload {...uploadProps(r.kind)}>
                  <Button size="small" icon={<UploadOutlined />}>{t('orgQuota.importBtn')}</Button>
                </Upload>
                <Button size="small" icon={<DownloadOutlined />} onClick={() => downloadCsv(r.file, r.template)}>{t('orgQuota.templateBtn')}</Button>
              </Space>
            </div>
            <div style={{ marginTop: 6, fontSize: 12, color: 'var(--tokreef-ink-2)' }}>{r.hint}</div>
          </div>
        ))}
        {result && (
          <div style={{ border: '1px solid var(--tokreef-card-border)', borderRadius: 8, padding: '12px 14px', background: '#FAFAF8' }}>
            <span className="tokreef-eyebrow">{t('orgQuota.importResult')} · {kindLabel[result.kind as ImportKind]}</span>
            <div style={{ marginTop: 8 }}>
              <Text>{t('orgQuota.importStat', { ok: result.ok, failed: result.failed })}</Text>
            </div>
            {result.errors?.length > 0 && (
              <ul style={{ marginTop: 8, paddingLeft: 18 }}>{result.errors.map((er: any, i: number) => (
                <li key={i}><Text type="danger">{t('orgQuota.importRowError', { row: er.row, message: er.message })}</Text></li>
              ))}</ul>
            )}
          </div>
        )}
      </Space>
    </Modal>
  )
}

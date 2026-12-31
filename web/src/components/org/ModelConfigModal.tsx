import { useEffect, useState } from 'react'
import { Modal, Select, Button, Tag, Space, Typography, message } from 'antd'
import { useTranslation } from 'react-i18next'
import type { ModelOption, Preset } from '../MemberListView'

const { Text } = Typography

// Shared user model dialog for the tree and member list.
export interface ModelConfigApi {
  getUserModels: (userId: string) => Promise<string[]>
  addUserModel: (userId: string, model: string) => Promise<void>
  removeUserModel: (userId: string, model: string) => Promise<void>
  listPresets: () => Promise<Preset[]>
  applyPreset: (userId: string, presetId: string) => Promise<void>
}

export default function ModelConfigModal({
  open,
  target,
  api,
  enabledModels,
  onClose,
  onGoToPresets,
}: {
  open: boolean
  target: { id: string; name?: string } | null
  api: ModelConfigApi
  enabledModels: ModelOption[]
  onClose: () => void
  onGoToPresets?: () => void
}) {
  const { t } = useTranslation()
  const [userModels, setUserModels] = useState<string[]>([])
  const [presets, setPresets] = useState<Preset[]>([])
  const [newModel, setNewModel] = useState<string[]>([])

  useEffect(() => {
    if (!open || !target) return
    setNewModel([])
    Promise.all([api.getUserModels(target.id), api.listPresets()])
      .then(([um, pr]) => { setUserModels(um); setPresets(pr) })
      .catch(() => { setUserModels([]); setPresets([]) })
  }, [open, target?.id])

  const refresh = async () => {
    if (target) setUserModels(await api.getUserModels(target.id))
  }
  const addModel = async () => {
    if (!target || newModel.length === 0) return
    for (const m of newModel) await api.addUserModel(target.id, m)
    setNewModel([]); refresh()
  }
  const removeModel = async (model: string) => {
    if (!target) return
    await api.removeUserModel(target.id, model)
    refresh()
  }
  const applyPreset = async (presetId: string) => {
    if (!target) return
    await api.applyPreset(target.id, presetId)
    refresh()
    message.success(t('orgQuota.presetApplied'))
  }

  const modelOptions = enabledModels
    .filter((m) => !userModels.includes(m.model_name))
    .map((m) => ({ value: m.model_name, label: m.display_name ? `${m.display_name} (${m.model_name})` : m.model_name }))

  return (
    <Modal title={t('orgQuota.modelConfigTitle', { name: target?.name || '' })} open={open}
      footer={<Button onClick={onClose}>{t('orgQuota.close')}</Button>} onCancel={onClose}>
      <Space direction="vertical" style={{ width: '100%' }} size="middle">
        <div>
          <span className="tokreef-eyebrow">{t('orgQuota.currentModels')}</span>
          <div style={{ marginTop: 8 }}>
            {userModels.length === 0 ? <Text type="secondary">{t('orgQuota.emptyModels')}</Text> :
              userModels.map((m) => (
                <Tag key={m} closable onClose={(e) => { e.preventDefault(); removeModel(m) }} style={{ marginBottom: 4 }}>{m}</Tag>
              ))}
          </div>
        </div>
        <Space.Compact style={{ width: '100%' }}>
          <Select showSearch mode="multiple" style={{ width: '100%' }} placeholder={t('orgQuota.selectModelsPlaceholder')} value={newModel}
            options={modelOptions} onChange={(v) => setNewModel(v)}
            optionFilterProp="label" notFoundContent={t('orgQuota.noModelOptions')} />
          <Button type="primary" onClick={addModel} disabled={newModel.length === 0}>{t('orgQuota.add')}</Button>
        </Space.Compact>
        <div>
          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'baseline' }}>
            <span className="tokreef-eyebrow">{t('orgQuota.applyPreset')}</span>
            {onGoToPresets && (
              <Button type="link" size="small" style={{ padding: 0 }}
                onClick={() => { onClose(); onGoToPresets() }}>{t('orgQuota.goPresets')}</Button>
            )}
          </div>
          <Select style={{ width: '100%', marginTop: 8 }} placeholder={t('orgQuota.selectPresetPlaceholder')} value={null}
            options={presets.map((p) => ({ value: p.id, label: p.name }))}
            onChange={(v) => v && applyPreset(v)} />
        </div>
      </Space>
    </Modal>
  )
}

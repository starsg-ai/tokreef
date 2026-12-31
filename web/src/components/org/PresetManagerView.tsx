import { useEffect, useState } from 'react'
import { Button, Empty, Form, Input, Modal, Popconfirm, Select, Space, Table, Tag, Typography, message } from 'antd'
import { PlusOutlined, ReloadOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import type { ModelOption } from '../MemberListView'

const { Text } = Typography

export interface PresetRow { id: string; name: string; description?: string }

// Admin and portal adapters use orgQuotaApi and managerApi respectively.
export interface PresetManagerApi {
  listPresets: () => Promise<PresetRow[]>
  createPreset: (data: { name: string; description?: string }) => Promise<PresetRow>
  deletePreset: (id: string) => Promise<void>
  presetItems: (id: string) => Promise<string[]>
  addPresetItem: (id: string, model: string) => Promise<void>
  removePresetItem: (id: string, model: string) => Promise<void>
  listEnabledModels: () => Promise<ModelOption[]>
}

const MAX_INLINE_TAGS = 6

export default function PresetManagerView({ api }: { api: PresetManagerApi }) {
  const { t } = useTranslation()
  const [presets, setPresets] = useState<PresetRow[]>([])
  // Models in each preset for the list column
  const [itemsMap, setItemsMap] = useState<Record<string, string[]>>({})
  const [enabledModels, setEnabledModels] = useState<ModelOption[]>([])
  const [loading, setLoading] = useState(false)
  const [createOpen, setCreateOpen] = useState(false)
  const [creating, setCreating] = useState(false)
  const [form] = Form.useForm()
  // Select a preset to edit its models.
  const [selPreset, setSelPreset] = useState<PresetRow | null>(null)
  const [items, setItems] = useState<string[]>([])
  const [newItems, setNewItems] = useState<string[]>([])

  const load = async () => {
    setLoading(true)
    try {
      const ps = await api.listPresets()
      setPresets(ps)
      const entries = await Promise.all(
        ps.map(async (p) => [p.id, await api.presetItems(p.id).catch(() => [] as string[])] as const),
      )
      setItemsMap(Object.fromEntries(entries))
    } catch (e: any) {
      message.error(e?.response?.data?.message || t('orgQuota.loadPresetsFailed'))
    } finally {
      setLoading(false)
    }
  }
  useEffect(() => { load() }, [])
  useEffect(() => {
    api.listEnabledModels().then(setEnabledModels).catch(() => setEnabledModels([]))
  }, [])

  const toOptions = (exclude: string[]) => enabledModels
    .filter((m) => !exclude.includes(m.model_name))
    .map((m) => ({ value: m.model_name, label: m.display_name ? `${m.display_name} (${m.model_name})` : m.model_name }))

  const submitCreate = async () => {
    let v: any
    try { v = await form.validateFields() } catch { return }
    setCreating(true)
    try {
      const p = await api.createPreset({ name: v.name, description: v.description || '' })
      for (const m of v.models || []) await api.addPresetItem(p.id, m)
      message.success(t('orgQuota.presetCreated'))
      setCreateOpen(false)
      form.resetFields()
      load()
    } catch (e: any) {
      message.error(e?.response?.data?.message || t('orgQuota.createFailed'))
    } finally {
      setCreating(false)
    }
  }

  const doDelete = async (p: PresetRow) => {
    try {
      await api.deletePreset(p.id)
      message.success(t('orgQuota.presetDeleted'))
      if (selPreset?.id === p.id) setSelPreset(null)
      load()
    } catch (e: any) {
      message.error(e?.response?.data?.message || t('orgQuota.deleteFailed'))
    }
  }

  const openItems = async (p: PresetRow) => {
    setSelPreset(p)
    setNewItems([])
    setItems(itemsMap[p.id] || [])
    try { setItems(await api.presetItems(p.id)) } catch { /* Keep cached list data. */ }
  }
  const refreshItems = async (presetId: string) => {
    const ms = await api.presetItems(presetId).catch(() => [] as string[])
    setItems(ms)
    setItemsMap((prev) => ({ ...prev, [presetId]: ms }))
  }
  const addItems = async () => {
    if (!selPreset || newItems.length === 0) return
    try {
      for (const m of newItems) await api.addPresetItem(selPreset.id, m)
      setNewItems([])
    } catch (e: any) {
      message.error(e?.response?.data?.message || t('common.failed'))
    }
    refreshItems(selPreset.id)
  }
  const removeItem = async (model: string) => {
    if (!selPreset) return
    try { await api.removePresetItem(selPreset.id, model) }
    catch (e: any) { message.error(e?.response?.data?.message || t('orgQuota.deleteFailed')) }
    refreshItems(selPreset.id)
  }

  // Offer an add action for empty presets and monospace names otherwise.
  const renderModels = (p: PresetRow) => {
    const ms = itemsMap[p.id] || []
    if (ms.length === 0) {
      return (
        <Button size="small" type="dashed" icon={<PlusOutlined />} onClick={() => openItems(p)}>
          {t('orgQuota.addModels')}
        </Button>
      )
    }
    return (
      <>
        {ms.slice(0, MAX_INLINE_TAGS).map((m) => (
          <Tag key={m} style={{ marginBottom: 2, fontFamily: 'var(--tokreef-mono)', fontSize: 12 }}>{m}</Tag>
        ))}
        {ms.length > MAX_INLINE_TAGS && (
          <Tag style={{ marginBottom: 2 }} title={ms.slice(MAX_INLINE_TAGS).join(', ')}>
            +{ms.length - MAX_INLINE_TAGS}
          </Tag>
        )}
      </>
    )
  }

  const openCreate = () => { form.resetFields(); setCreateOpen(true) }

  return (
    <Space direction="vertical" style={{ width: '100%' }} size="middle">
      {/* Keep instructions on the left and primary action on the far right. */}
      <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', gap: 12, flexWrap: 'wrap' }}>
        <Text type="secondary" style={{ fontSize: 13 }}>{t('orgQuota.presetListHint')}</Text>
        <Space>
          <Button icon={<ReloadOutlined />} onClick={load}>{t('orgQuota.refresh')}</Button>
          <Button type="primary" icon={<PlusOutlined />} onClick={openCreate}>{t('orgQuota.newPreset')}</Button>
        </Space>
      </div>

      <Table rowKey="id" size="middle" loading={loading} dataSource={presets} pagination={false}
        locale={{ emptyText: (
          <div style={{ padding: '24px 0' }}>
            <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t('orgQuota.noPresets')}>
              <Button type="primary" icon={<PlusOutlined />} onClick={openCreate}>{t('orgQuota.newPreset')}</Button>
            </Empty>
          </div>
        ) }}
        columns={[
          // Stack name and optional description in one cell.
          { title: t('orgQuota.presetName'), dataIndex: 'name', width: 280,
            render: (v: string, p: PresetRow) => (
              <div>
                <Text strong>{v}</Text>
                {p.description && (
                  <div style={{ fontSize: 12, color: 'var(--tokreef-ink-2)', marginTop: 2 }}>{p.description}</div>
                )}
              </div>
            ) },
          { title: t('orgQuota.presetModelsLabel'), render: (_: any, p: PresetRow) => renderModels(p) },
          { title: t('common.actions'), width: 170, align: 'right' as const, render: (_: any, p: PresetRow) => (
            <Space size={4}>
              <Button size="small" type="link" onClick={() => openItems(p)}>{t('orgQuota.editModels')}</Button>
              <Popconfirm title={t('orgQuota.deletePresetConfirm', { name: p.name })}
                okButtonProps={{ danger: true }} onConfirm={() => doDelete(p)}>
                <Button size="small" type="link" danger>{t('common.delete')}</Button>
              </Popconfirm>
            </Space>
          ) },
        ]} />

      <Modal title={t('orgQuota.newPreset')} open={createOpen} onOk={submitCreate}
        confirmLoading={creating} onCancel={() => setCreateOpen(false)} destroyOnClose>
        <Form form={form} layout="vertical" style={{ marginTop: 8 }}>
          <Form.Item name="name" label={t('orgQuota.presetName')}
            rules={[{ required: true, message: t('orgQuota.presetNameRequired') }]}>
            <Input placeholder={t('orgQuota.presetNamePlaceholder')} maxLength={64} />
          </Form.Item>
          <Form.Item name="description" label={t('orgQuota.presetDesc')}>
            <Input placeholder={t('orgQuota.presetDescPlaceholder')} maxLength={128} />
          </Form.Item>
          <Form.Item name="models" label={t('orgQuota.presetModelsLabel')}
            extra={t('orgQuota.presetModelsHint')}>
            <Select mode="multiple" showSearch allowClear optionFilterProp="label"
              placeholder={t('orgQuota.selectModelsPlaceholder')}
              options={toOptions([])} notFoundContent={t('orgQuota.noModelOptions')} />
          </Form.Item>
        </Form>
      </Modal>

      <Modal title={t('orgQuota.presetItemsTitle', { name: selPreset?.name || '' })} open={!!selPreset}
        footer={<Button onClick={() => setSelPreset(null)}>{t('orgQuota.close')}</Button>}
        onCancel={() => setSelPreset(null)}>
        <Space direction="vertical" style={{ width: '100%' }} size="middle">
          <div>
            <span className="tokreef-eyebrow">{t('orgQuota.currentItems')}</span>
            <div style={{ marginTop: 8 }}>
              {items.length === 0 ? <Text type="secondary">{t('orgQuota.emptyItems')}</Text> :
                items.map((m) => (
                  <Tag key={m} closable onClose={(e) => { e.preventDefault(); removeItem(m) }}
                    style={{ marginBottom: 4 }}>{m}</Tag>
                ))}
            </div>
          </div>
          <Space.Compact style={{ width: '100%' }}>
            <Select mode="multiple" showSearch allowClear style={{ width: '100%' }}
              placeholder={t('orgQuota.selectModelsPlaceholder')} value={newItems}
              options={toOptions(items)} onChange={(v) => setNewItems(v)}
              optionFilterProp="label" notFoundContent={t('orgQuota.noModelOptions')} />
            <Button type="primary" onClick={addItems} disabled={newItems.length === 0}>{t('orgQuota.add')}</Button>
          </Space.Compact>
        </Space>
      </Modal>
    </Space>
  )
}

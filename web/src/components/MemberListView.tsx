import { adminRole } from '../permissions'
import { useKeyDelivery } from './useKeyDelivery'
import { useEffect, useState } from 'react'
import {
  Table, Tag, Typography, Space, Button, Input, Modal, Form, InputNumber,
  DatePicker, message, Drawer, Descriptions, Divider, Empty, Tooltip,
} from 'antd'
import { ReloadOutlined, EyeOutlined, EyeInvisibleOutlined, CopyOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { formatMoneyMicro } from '../utils'
import ModelConfigModal from './org/ModelConfigModal'

const { Text } = Typography

const D2MC = (d: number) => Math.round(d * 1e8)
const MC2D = (mc: number) => mc / 1e8

export interface ModelOption { model_name: string; display_name?: string }
export interface Preset { id: string; name: string }

// The admin and portal views supply separate implementations of this interface.
export interface MemberSourceAdapter {
  listMembers: (search?: string) => Promise<any[]>
  allocate: (payload: Record<string, any>) => Promise<void>
  listGrants: (userId: string) => Promise<any[]>
  getUserModels: (userId: string) => Promise<string[]>
  addUserModel: (userId: string, model: string) => Promise<void>
  removeUserModel: (userId: string, model: string) => Promise<void>
  listPresets: () => Promise<Preset[]>
  applyPreset: (userId: string, presetId: string) => Promise<void>
  getUserUsage: (userId: string) => Promise<{ records: any[]; total: number }>
  listEnabledModels: () => Promise<ModelOption[]>
  /// Fetch key prefix and plaintext. Omit to hide the key section.
  getUserKey?: (userId: string) => Promise<{ sk_prefix?: string; auth_version?: number; is_active?: boolean }>
  /// Rotate and return the key. Omit to hide the rotation button.
  rotateUserKey?: (userId: string, version: number, password: string) => Promise<any>
  /// Available node balance in microcents. Omit to hide the quota hint.
  nodeAllocatable?: (nodeId: string) => Promise<number>
}

export interface MemberListFeatures {
  showTopup: boolean
}

export default function MemberListView({
  adapter,
  features,
  onGoToPresets,
}: {
  adapter: MemberSourceAdapter
  features: MemberListFeatures
  onGoToPresets?: () => void
}) {
  const { t } = useTranslation()
  const [members, setMembers] = useState<any[]>([])
  const [loading, setLoading] = useState(false)
  const [kw, setKw] = useState('')
  const [enabledModels, setEnabledModels] = useState<ModelOption[]>([])

  // Quota settings
  const [allocOpen, setAllocOpen] = useState(false)
  const [allocKind, setAllocKind] = useState<'base' | 'topup'>('base')
  const [target, setTarget] = useState<any>(null)
  const [allocatableMc, setAllocatableMc] = useState<number | null>(null)
  const [allocForm] = Form.useForm()

  // Model settings with local list and preset state
  const [modelOpen, setModelOpen] = useState(false)
  const [modelTarget, setModelTarget] = useState<any>(null)

  // Details drawer
  const [detailOpen, setDetailOpen] = useState(false)
  const [detailMember, setDetailMember] = useState<any>(null)
  const [detailGrants, setDetailGrants] = useState<any[]>([])
  const [detailModels, setDetailModels] = useState<string[]>([])
  const [detailUsage, setDetailUsage] = useState<{ records: any[]; total: number }>({ records: [], total: 0 })
  const [detailKey, setDetailKey] = useState<{ sk_prefix?: string; auth_version?: number; is_active?: boolean }>({})
  const delivery = useKeyDelivery(detailMember?.id)
  const [detailLoading, setDetailLoading] = useState(false)

  const load = async () => {
    setLoading(true)
    try {
      setMembers(await adapter.listMembers(kw || undefined))
    } catch (e: any) {
      message.error(e?.response?.data?.message || t('orgQuota.loadMembersFailed'))
    } finally { setLoading(false) }
  }
  useEffect(() => { load() /* eslint-disable-next-line */ }, [kw])
  useEffect(() => {
    adapter.listEnabledModels().then(setEnabledModels).catch(() => setEnabledModels([]))
  }, [])

  // Quota settings
  const openAlloc = async (m: any, kind: 'base' | 'topup') => {
    setTarget(m); setAllocKind(kind); allocForm.resetFields(); setAllocatableMc(null); setAllocOpen(true)
    if (adapter.nodeAllocatable && m.org_node_id) {
      try { setAllocatableMc(await adapter.nodeAllocatable(m.org_node_id)) } catch { setAllocatableMc(null) }
    }
  }
  const submitAlloc = async () => {
    if (!target) return
    try {
      const v = await allocForm.validateFields()
      const payload: any = {
        source_org_node_id: target.org_node_id,
        owner_type: 'user', owner_id: target.id,
        amount_microcents: D2MC(v.amount_usd),
        category: allocKind, priority: 100, source_label: '',
      }
      if (allocKind === 'topup') payload.valid_to = v.valid_to.format('YYYY-MM-DDT00:00:00')
      await adapter.allocate(payload)
      message.success(allocKind === 'base' ? t('orgQuota.baseQuotaSaved') : t('orgQuota.topupIssued'))
      setAllocOpen(false); load()
    } catch (e: any) {
      if (e?.response) message.error(e.response.status === 409 ? t('budget.conflict') : t('orgQuota.allocFailedGeneric'))
    }
  }

  // Model settings
  const openModels = (m: any) => { setModelTarget(m); setModelOpen(true) }

  // Details drawer
  const openDetail = async (m: any) => {
    setDetailMember(m); setDetailOpen(true); setDetailLoading(true)
    setDetailGrants([]); setDetailModels([]); setDetailUsage({ records: [], total: 0 })
    setDetailKey({}); delivery.close()
    try {
      const [grants, models, usage, key] = await Promise.all([
        adapter.listGrants(m.id).catch(() => []),
        adapter.getUserModels(m.id).catch(() => []),
        adapter.getUserUsage(m.id).catch(() => ({ records: [], total: 0 })),
        adapter.getUserKey ? adapter.getUserKey(m.id).catch(() => ({})) : Promise.resolve({}),
      ])
      setDetailGrants(grants); setDetailModels(models); setDetailUsage(usage); setDetailKey(key)
    } finally { setDetailLoading(false) }
  }

  const rotateKey = () => {
    if (!detailMember || !adapter.rotateUserKey || !detailKey.auth_version) return
    delivery.request({
      title: t('orgQuota.rotateKeyConfirm'),
      submit: async password => {
        const k = await adapter.rotateUserKey!(detailMember.id, detailKey.auth_version!, password)
        setDetailKey({ sk_prefix: k.sk_prefix, auth_version: k.auth_version, is_active: k.is_active })
        return k.secret_key
      },
    })
  }

  const baseGrants = detailGrants.filter((g) => g.category === 'base' && g.effective)

  return (
    <Space direction="vertical" style={{ width: '100%' }} size="middle">
      <Space>
        <Input.Search placeholder={t('orgQuota.memberSearch')} allowClear style={{ width: 300 }}
          onSearch={(v) => setKw(v)} onChange={(e) => { if (!e.target.value) setKw('') }} />
        <Button icon={<ReloadOutlined />} onClick={load}>{t('orgQuota.refresh')}</Button>
      </Space>
      <Table rowKey={(r) => `${r.id}-${r.org_node_id}`} size="small" loading={loading} dataSource={members}
        pagination={{ pageSize: 20, showSizeChanger: true }}
        locale={{ emptyText: t('orgQuota.noMembers') }}
        columns={[
          { title: t('common.employeeId'), dataIndex: 'employee_id', width: 100 },
          { title: t('common.name'), width: 180, render: (_: any, r: any) => (
            <span>{r.name}</span>
          ) },
          { title: t('common.email'), dataIndex: 'email', ellipsis: true },
          { title: t('orgQuota.orgColumn'), width: 160, render: (_: any, r: any) => <span>{r.org_node_name} <Text type="secondary" style={{ fontSize: 12 }}>{r.org_node_code}</Text></span> },
          { title: t('orgQuota.allocatedUsd'), width: 110, render: (_: any, r: any) => MC2D(r.allocated_microcents ?? 0).toFixed(2) },
          { title: t('orgQuota.remainingUsd'), width: 120, render: (_: any, r: any) => <Text strong>${MC2D(r.remaining_microcents ?? 0).toFixed(2)}</Text> },
          { title: t('common.actions'), width: 260, render: (_: any, r: any) => (
            <Space size="small">
              <Button size="small" type="link" onClick={() => openDetail(r)}>{t('common.details')}</Button>
              <Button size="small" type="link" onClick={() => openAlloc(r, 'base')}>{t('orgQuota.allocAction')}</Button>
              {features.showTopup && <Button size="small" type="link" onClick={() => openAlloc(r, 'topup')}>{t('orgQuota.topupAction')}</Button>}
              <Button size="small" type="link" onClick={() => openModels(r)}>{t('orgQuota.modelAction')}</Button>
            </Space>
          ) },
        ]} />

      {/* Quota settings */}
      <Modal title={allocKind === 'base'
        ? t('orgQuota.allocBaseTitle', { name: target?.name || '' })
        : t('orgQuota.topupTitle', { name: target?.name || '' })}
        open={allocOpen} onOk={submitAlloc} onCancel={() => setAllocOpen(false)}>
        <Form form={allocForm} layout="vertical">
          {allocatableMc !== null && (
            <div style={{ marginBottom: 12 }}>
              <Text type="secondary">
                {t('orgQuota.nodeAllocatableOf', { name: target?.org_node_name || t('orgQuota.defaultNode') })}
                <Text strong>${MC2D(allocatableMc).toFixed(2)}</Text>
              </Text>
            </div>
          )}
          <Form.Item name="amount_usd" label={t('orgQuota.amountLabel')} rules={[{ required: true, message: t('orgQuota.amountRequired') }]}>
            <InputNumber min={0} step={100} style={{ width: '100%' }} />
          </Form.Item>
          {allocKind === 'topup' && (
            <Form.Item name="valid_to" label={t('orgQuota.validTo')} rules={[{ required: true, message: t('orgQuota.validToRequired') }]}>
              <DatePicker style={{ width: '100%' }} />
            </Form.Item>
          )}
        </Form>
      </Modal>

      {/* Model settings */}
      <ModelConfigModal open={modelOpen} target={modelTarget}
        api={{
          getUserModels: adapter.getUserModels,
          addUserModel: adapter.addUserModel,
          removeUserModel: adapter.removeUserModel,
          listPresets: adapter.listPresets,
          applyPreset: adapter.applyPreset,
        }}
        enabledModels={enabledModels}
        onClose={() => setModelOpen(false)}
        onGoToPresets={onGoToPresets} />

      {/* Details drawer */}
      <Drawer width={720} title={t('orgQuota.memberDetailTitle', { name: detailMember?.name || '' })} open={detailOpen}
        onClose={() => { delivery.close(); setDetailOpen(false) }} loading={detailLoading}>
        {detailMember && (
          <>
            <Divider orientation="left" style={{ marginTop: 0 }}>{t('orgQuota.basicInfo')}</Divider>
            <Descriptions column={1} size="small">
              <Descriptions.Item label={t('common.employeeId')}>{detailMember.employee_id || '-'}</Descriptions.Item>
              <Descriptions.Item label={t('common.name')}>{detailMember.name || '-'}</Descriptions.Item>
              <Descriptions.Item label={t('common.email')}>{detailMember.email || '-'}</Descriptions.Item>
              <Descriptions.Item label={t('orgQuota.orgColumn')}>{detailMember.org_node_name || '-'} <Text type="secondary">{detailMember.org_node_code}</Text></Descriptions.Item>
              <Descriptions.Item label={t('orgQuota.allocatedUsd')}>{MC2D(detailMember.allocated_microcents ?? 0).toFixed(2)}</Descriptions.Item>
              <Descriptions.Item label={t('orgQuota.remainingUsd')}><Text strong>${MC2D(detailMember.remaining_microcents ?? 0).toFixed(2)}</Text></Descriptions.Item>
              {adapter.getUserKey && (
                <Descriptions.Item label={t('orgQuota.keyLabel')}>
                  {delivery.dialog}
                  <Text type="secondary">{detailKey.sk_prefix ? detailKey.sk_prefix + '…' : '-'}</Text>
                  {adminRole() === 'super_admin' && detailKey.is_active && adapter.rotateUserKey &&
                    <Button size="small" onClick={rotateKey}>{t(detailKey.sk_prefix ? 'orgQuota.rotateKey' : 'keys.issue')}</Button>}
                </Descriptions.Item>
              )}
            </Descriptions>

            <Divider orientation="left">{t('orgQuota.baseGrantDetail')}</Divider>
            {baseGrants.length === 0 ? <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t('orgQuota.noBaseGrants')} /> : (
              <Table rowKey="id" size="small" pagination={false} dataSource={baseGrants}
                columns={[
                  { title: t('orgQuota.amountUsd'), render: (_: any, g: any) => MC2D(g.amount_microcents).toFixed(2) },
                  { title: t('orgQuota.usedUsd'), render: (_: any, g: any) => MC2D(g.used_microcents).toFixed(2) },
                  { title: t('orgQuota.priority'), dataIndex: 'priority', width: 70 },
                  { title: t('orgQuota.source'), render: (_: any, g: any) => g.source_label || g.source_org_node_id || t('budget.direct') },
                ]} />
            )}

            <Divider orientation="left">{t('orgQuota.modelList')}</Divider>
            {detailModels.length === 0 ? <Text type="secondary">{t('orgQuota.emptyModels')}</Text> :
              detailModels.map((m) => <Tag key={m} style={{ marginBottom: 4 }}>{m}</Tag>)}

            <Divider orientation="left">{t('orgQuota.recentUsage', { count: detailUsage.records.length, total: detailUsage.total })}</Divider>
            {detailUsage.records.length === 0 ? <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t('orgQuota.noUsage')} /> : (
              <Table rowKey={(r: any) => r.id ?? `${r.model_name}-${r.created_at}`} size="small" pagination={false}
                dataSource={detailUsage.records.slice(0, 10)}
                columns={[
                  { title: t('common.time'), dataIndex: 'request_timestamp', ellipsis: true },
                  { title: t('orgQuota.model'), dataIndex: 'model_name', ellipsis: true },
                  { title: t('orgQuota.cost'), width: 90, render: (_: any, r: any) => formatMoneyMicro(r.total_cost_cents ?? 0, r.currency) },
                ]} />
            )}
          </>
        )}
      </Drawer>
    </Space>
  )
}

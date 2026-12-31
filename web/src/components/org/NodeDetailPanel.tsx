import { useState } from 'react'
import { Table, Button, Select, Tag, Space, Typography, Alert, Divider, Popover } from 'antd'
import { TeamOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { COLORS } from '../../theme'
import type { OrgNodeData, OrgTreeFeatures } from '../OrgTreeView'

const { Text } = Typography

const MC2D = (mc: number) => mc / 1e8

// Use distinct shades for child allocations, member allocations and available funds.
// Keep member allocations distinct from empty space even when the pool is full.
const SEG_CHILDREN = '#6F6C66'
const SEG_MEMBERS = '#C9C6BF'
const SEG_FREE = '#F1EFEA'

// Compact pool statistics use StatCard labels and tabular numerals.
// Match the dot to its bar segment and show supporting figures below.
function PoolStat({ label, value, tone, dot, caption }: {
  label: string; value: number; tone?: 'good' | 'muted'; dot?: string; caption?: string
}) {
  const color = tone === 'good' ? COLORS.success : tone === 'muted' ? 'var(--tokreef-ink-3)' : 'var(--tokreef-ink)'
  return (
    <div style={{ minWidth: 120 }}>
      <span style={{ display: 'inline-flex', alignItems: 'center', gap: 6 }}>
        {dot && <span style={{ width: 8, height: 8, borderRadius: 2, background: dot, border: '1px solid var(--tokreef-card-border)', flexShrink: 0 }} />}
        <span className="tokreef-eyebrow">{label}</span>
      </span>
      <div className="tokreef-num" style={{ fontSize: 22, fontWeight: 600, color, marginTop: 6, lineHeight: 1.1 }}>
        ${MC2D(value).toFixed(2)}
      </div>
      {caption && <div style={{ fontSize: 12, color: 'var(--tokreef-ink-3)', marginTop: 4 }}>{caption}</div>}
    </div>
  )
}

// Show children, members and available funds. Gray out a zero pool.
function PoolBar({ total, children, members }: { total: number; children: number; members: number }) {
  const free = Math.max(0, total - children - members)
  const denom = Math.max(total, children + members) || 1
  const pct = (v: number) => `${(v / denom) * 100}%`
  return (
    <div style={{ display: 'flex', height: 8, borderRadius: 4, overflow: 'hidden', background: SEG_FREE, border: '1px solid var(--tokreef-card-border)' }}>
      {children > 0 && <div style={{ width: pct(children), background: SEG_CHILDREN }} />}
      {members > 0 && <div style={{ width: pct(members), background: SEG_MEMBERS }} />}
      {free > 0 && <div style={{ width: pct(free), background: SEG_FREE }} />}
    </div>
  )
}

// Node overview with quota controls, managers and direct members.
// Render details and delegate actions to OrgTreeView.
export default function NodeDetailPanel({
  node,
  grants,
  allocatable,
  outflow,
  members,
  managers,
  features,
  canAlloc,
  onOpenAlloc,
  onOpenMemberAlloc,
  onOpenModels,
  searchUsers,
  onAddManager,
  onRemoveManager,
}: {
  node: OrgNodeData
  grants: any[]
  allocatable: number
  outflow: { children: number; members: number; used: number }
  members: any[]
  managers: any[]
  features: OrgTreeFeatures
  canAlloc: boolean
  onOpenAlloc: () => void
  onOpenMemberAlloc: (member: any, kind: 'base' | 'topup') => void
  onOpenModels: (member: any) => void
  searchUsers?: (kw: string) => Promise<{ value: string; label: string }[]>
  onAddManager?: (userId: string) => void
  onRemoveManager?: (userId: string) => void
}) {
  const { t } = useTranslation()
  const [userOpts, setUserOpts] = useState<any[]>([])

  const doSearch = async (kw: string) => {
    if (!kw || !kw.trim() || !searchUsers) { setUserOpts([]); return }
    try { setUserOpts(await searchUsers(kw.trim())) } catch { setUserOpts([]) }
  }

  const poolTotal = grants.reduce((s, g) => s + (g.amount_microcents || 0), 0)
  const overIssued = (node.allocated_microcents ?? 0) > (node.total_microcents ?? 0)
  // Show the single funding source as a caption.
  const sourceLabels = Array.from(new Set(
    grants.map((g) => g.source_org_node_id ? t('orgQuota.parentPool') : t('orgQuota.rootPool')),
  )).join(' + ')

  return (
    <Space direction="vertical" style={{ width: '100%' }} size="large">
      {overIssued && (
        <Alert type="error" showIcon
          message={t('orgQuota.overIssued', {
            issued: MC2D(node.allocated_microcents ?? 0).toFixed(2),
            total: MC2D(node.total_microcents ?? 0).toFixed(2),
          })} />
      )}

      {/* A summary replaces the single-row funding table.
          Show the funding source below the bar.
          Keep quota and manager controls in the upper right. */}
      <div>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', marginBottom: 12, gap: 12 }}>
          <span className="tokreef-eyebrow">{t('orgQuota.pool')}</span>
          <Space size={8}>
            {features.showManagers && (
              <Popover trigger="click" placement="bottomRight"
                content={(
                  <div style={{ width: 320 }}>
                    <div style={{ fontSize: 12, color: 'var(--tokreef-ink-3)', marginBottom: 8 }}>{t('orgQuota.managersHint')}</div>
                    <div style={{ marginBottom: 8 }}>
                      {managers.length === 0 ? <Text type="secondary" style={{ fontSize: 12 }}>{t('orgQuota.noManagers')}</Text> :
                        managers.map((m: any) => (
                          <Tag key={m.id} color="blue" closable style={{ marginBottom: 4 }}
                            onClose={(e) => { e.preventDefault(); onRemoveManager?.(m.id) }}>
                            {m.name} <Text type="secondary" style={{ fontSize: 11 }}>{m.employee_id}</Text>
                          </Tag>
                        ))}
                    </div>
                    <Select showSearch filterOption={false} placeholder={t('orgQuota.managerSearch')}
                      style={{ width: '100%' }} value={null} options={userOpts}
                      onSearch={doSearch} onChange={(v) => { if (v) { onAddManager?.(v); setUserOpts([]) } }} notFoundContent={null} />
                  </div>
                )}>
                <Button size="small" icon={<TeamOutlined />}>
                  {t('orgQuota.managers')}{managers.length > 0 ? `(${managers.length})` : ''}
                </Button>
              </Popover>
            )}
            {canAlloc
              ? <Button size="small" type="primary" onClick={onOpenAlloc}>{t('orgQuota.configQuota')}</Button>
              : features.rootHint
                ? <Text type="secondary" style={{ fontSize: 12 }}>{features.rootHint}</Text>
                : null}
          </Space>
        </div>
        <div style={{ display: 'flex', gap: 36, flexWrap: 'wrap', padding: '2px 0 14px' }}>
          <PoolStat label={t('orgQuota.poolTotal')} value={poolTotal} />
          <PoolStat label={t('orgQuota.poolToChildren')} value={outflow.children} dot={SEG_CHILDREN} />
          <PoolStat label={t('orgQuota.poolToMembers')} value={outflow.members} dot={SEG_MEMBERS}
            caption={t('orgQuota.poolMemberUsed', { amount: MC2D(outflow.used).toFixed(2) })} />
          <PoolStat label={t('orgQuota.poolAllocatable')} value={allocatable} dot={SEG_FREE}
            tone={allocatable > 0 ? 'good' : 'muted'} />
        </div>
        <PoolBar total={poolTotal} children={outflow.children} members={outflow.members} />
        <div style={{ fontSize: 12, color: 'var(--tokreef-ink-3)', marginTop: 8 }}>
          {grants.length === 0
            ? t('orgQuota.noPoolGrant')
            : `${t('orgQuota.source')}:${sourceLabels}`}
        </div>
      </div>


      <Divider style={{ margin: 0 }} />
      <div>
        <span className="tokreef-eyebrow">{t('orgQuota.directMembers', { count: members.length })}</span>
        <Text type="secondary" style={{ marginLeft: 8, fontSize: 12 }}>
          {features.showMemberAlloc ? t('orgQuota.memberAllocHint') : t('orgQuota.memberAllocElsewhere')}
        </Text>
        <Table rowKey="id" size="small" pagination={{ pageSize: 10 }} dataSource={members} style={{ marginTop: 12 }}
          locale={{ emptyText: t('orgQuota.noDirectMembers') }}
          columns={[
            { title: t('common.employeeId'), dataIndex: 'employee_id', width: 100 },
            { title: t('common.name'), dataIndex: 'name', width: 200, render: (v: string, r: any) => (
              <span>{v}</span>
            ) },
            { title: t('common.email'), dataIndex: 'email', ellipsis: true },
            { title: t('orgQuota.allocatedUsd'), width: 110, render: (_: any, r: any) => MC2D(r.allocated_microcents ?? 0).toFixed(4) },
            { title: t('orgQuota.remainingUsd'), width: 120, render: (_: any, r: any) => <Text strong>${MC2D(r.remaining_microcents ?? 0).toFixed(4)}</Text> },
            ...((features.showMemberAlloc || features.showMemberModel) ? [{
              title: t('common.actions'), width: 260, render: (_: any, r: any) => (
                <Space size="small">
                  {features.showMemberAlloc && <Button size="small" type="link" onClick={() => onOpenMemberAlloc(r, 'base')}>{t('orgQuota.allocAction')}</Button>}
                  {features.showMemberAlloc && features.showTopup && <Button size="small" type="link" onClick={() => onOpenMemberAlloc(r, 'topup')}>{t('orgQuota.topupAction')}</Button>}
                  {features.showMemberModel && <Button size="small" type="link" onClick={() => onOpenModels(r)}>{t('orgQuota.modelAction')}</Button>}
                </Space>
              ),
            }] : []),
          ]} />
      </div>
    </Space>
  )
}

import { useEffect, useState } from 'react'
import { Card, Typography, Empty, Alert, Tabs } from 'antd'
import { useTranslation } from 'react-i18next'
import { managerApi, publicApi } from '../../api'
import MemberListView from '../../components/MemberListView'
import type { MemberSourceAdapter } from '../../components/MemberListView'
import OrgTreeView from '../../components/OrgTreeView'
import type { OrgTreeAdapter, OrgTreeFeatures } from '../../components/OrgTreeView'
import PresetManagerView from '../../components/org/PresetManagerView'
import type { PresetManagerApi } from '../../components/org/PresetManagerView'

const { Title } = Typography

// The manager API enforces subtree access under /user/v1/manager.
const managerAdapter: MemberSourceAdapter = {
  listMembers: (search) => managerApi.myMembers(search).then((r) => r.data.members || []),
  allocate: (payload) => managerApi.allocate(payload).then(() => undefined),
  listGrants: (userId) => managerApi.getMemberGrants(userId).then((r) => r.data.grants || []),
  getUserModels: (userId) => managerApi.getMemberModels(userId).then((r) => r.data.models || []),
  addUserModel: (userId, model) => managerApi.addMemberModel(userId, model).then(() => undefined),
  removeUserModel: (userId, model) => managerApi.removeMemberModel(userId, model).then(() => undefined),
  listPresets: () => managerApi.presets().then((r) => r.data.presets || []),
  applyPreset: (userId, presetId) => managerApi.applyPreset(userId, presetId).then(() => undefined),
  getUserUsage: (userId) => managerApi.getMemberUsage(userId).then((r) => ({ records: r.data.records || [], total: r.data.total || 0 })),
  listEnabledModels: () => publicApi.listModels().then((r) => r.data.models || []),
}

// Private presets owned by this manager
const managerPresetApi: PresetManagerApi = {
  listPresets: () => managerApi.presets().then((r) => r.data.presets || []),
  createPreset: (data) => managerApi.createPreset(data).then((r) => r.data),
  deletePreset: (id) => managerApi.deletePreset(id).then(() => undefined),
  presetItems: (id) => managerApi.presetItems(id).then((r) => r.data.models || []),
  addPresetItem: (id, model) => managerApi.addPresetItem(id, model).then(() => undefined),
  removePresetItem: (id, model) => managerApi.removePresetItem(id, model).then(() => undefined),
  listEnabledModels: () => publicApi.listModels().then((r) => r.data.models || []),
}

function PresetManagerTab() {
  return <PresetManagerView api={managerPresetApi} />
}

// Department quota tab with subtree permissions in OrgTreeView
const managerTreeAdapter: OrgTreeAdapter = {
  loadFlatSubtree: () => managerApi.subtree().then((r) => r.data.nodes || []),
  nodeDetail: (nodeId) => managerApi.nodeDetail(nodeId).then((r) => ({
    grants: r.data.grants || [],
    allocatable: r.data.allocatable_microcents ?? 0,
    allocatedChildren: r.data.allocated_children_microcents ?? 0,
    allocatedMembers: r.data.allocated_members_microcents ?? 0,
    memberUsed: r.data.member_used_microcents ?? 0,
    members: r.data.members || [],
  })),
  allocate: (payload) => managerApi.allocate(payload).then(() => undefined),
  memberGrants: (userId) => managerApi.getMemberGrants(userId).then((r) => r.data.grants || []),
  getUserModels: (userId) => managerApi.getMemberModels(userId).then((r) => r.data.models || []),
  addUserModel: (userId, model) => managerApi.addMemberModel(userId, model).then(() => undefined),
  removeUserModel: (userId, model) => managerApi.removeMemberModel(userId, model).then(() => undefined),
  listPresets: () => managerApi.presets().then((r) => r.data.presets || []),
  applyPreset: (userId, presetId) => managerApi.applyPreset(userId, presetId).then(() => undefined),
  listEnabledModels: () => publicApi.listModels().then((r) => r.data.models || []),
  // Derive child limits from unallocated parent funds. Managed roots are read-only.
  parentCap: async (node, nodeMap) => {
    const parent = node.parent_id ? nodeMap[node.parent_id] : undefined
    if (!parent) return 0
    return Math.max(0, (parent.total_microcents ?? 0) - (parent.allocated_microcents ?? 0))
  },
}

function DeptQuotaTab({ onGoToPresets }: { onGoToPresets?: () => void }) {
  const { t } = useTranslation()
  const features: OrgTreeFeatures = {
    title: t('orgQuota.deptTreeTitle'),
    showManagers: false,      // Only super admins can change managers.
    showCreateImport: false,  // No node creation or imports.
    showMemberAlloc: true,    // Managers can set base quotas for members.
    showMemberModel: true,    // Managers can assign models or apply presets.
    showTopup: true,
    showFallback: false,
    // Only nodes with managed parents are editable. Superiors or admins fund managed roots.
    canAllocNode: (node, nodeMap) => !!(node.parent_id && nodeMap[node.parent_id]),
    rootHint: t('orgQuota.rootHint'),
    emptyText: t('orgQuota.noDepts'),
    stateKey: 'manager',
  }
  return <OrgTreeView adapter={managerTreeAdapter} features={features} onGoToPresets={onGoToPresets} />
}

// Manager view with members, department budgets and model presets.
export default function MyTeamPage() {
  const { t } = useTranslation()
  const [nodes, setNodes] = useState<any[]>([])
  const [loading, setLoading] = useState(true)
  const [tab, setTab] = useState('members')
  const goToPresets = () => setTab('presets')

  useEffect(() => {
    managerApi.myNodes()
      .then((r) => setNodes(r.data.nodes || []))
      .catch(() => setNodes([]))
      .finally(() => setLoading(false))
  }, [])

  if (!loading && nodes.length === 0) {
    return (
      <Card>
        <Title level={4} style={{ marginTop: 0 }}>{t('orgQuota.myTeam')}</Title>
        <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={t('orgQuota.notManager')} />
      </Card>
    )
  }

  return (
    <Card>
      <Title level={4} style={{ marginTop: 0 }}>{t('orgQuota.myTeam')}</Title>
      <Alert type="info" showIcon style={{ marginBottom: 16 }}
        message={t('orgQuota.myTeamIntro', { count: nodes.length })} />
      <Tabs
        activeKey={tab}
        onChange={setTab}
        items={[
          { key: 'members', label: t('orgQuota.tabMembers'), children: <MemberListView adapter={managerAdapter} features={{ showTopup: true }} onGoToPresets={goToPresets} /> },
          { key: 'dept-quota', label: t('orgQuota.tabDeptQuota'), children: <DeptQuotaTab onGoToPresets={goToPresets} /> },
          { key: 'presets', label: t('orgQuota.tabPresets'), children: <PresetManagerTab /> },
        ]}
      />
    </Card>
  )
}

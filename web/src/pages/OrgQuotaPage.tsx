import { adminRole } from '../permissions'
import { useState } from 'react'
import { Tabs, Card } from 'antd'
import { useTranslation } from 'react-i18next'
import { orgQuotaApi, userApi, usageApi, publicApi } from '../api'
import MemberListView from '../components/MemberListView'
import type { MemberSourceAdapter } from '../components/MemberListView'
import OrgTreeView from '../components/OrgTreeView'
import type { OrgTreeAdapter, OrgTreeFeatures, OrgNodeData } from '../components/OrgTreeView'
import PresetManagerView from '../components/org/PresetManagerView'
import type { PresetManagerApi } from '../components/org/PresetManagerView'


// Organization tab with full admin access to OrgTreeView
const adminTreeAdapter: OrgTreeAdapter = {
  // Fetch each level concurrently. The flat endpoint omits parent IDs and quotas.
  // Breadth-first loading is sufficient for a tree of a few hundred nodes.
  loadFlatSubtree: async () => {
    const all: OrgNodeData[] = []
    let frontier: OrgNodeData[] = (await orgQuotaApi.listNodes()).data.nodes || []
    while (frontier.length > 0) {
      all.push(...frontier)
      const childLists = await Promise.all(frontier.map((n) =>
        orgQuotaApi.listNodes(n.id).then((r) => r.data.nodes || [])))
      frontier = childLists.flat()
    }
    return all
  },
  // Combine four admin endpoints and fetch each member's allocation and balance.
  nodeDetail: async (nodeId) => {
    const [m, g, a, mg] = await Promise.all([
      orgQuotaApi.nodeMembers(nodeId),
      orgQuotaApi.listGrants('org_node', nodeId),
      orgQuotaApi.nodeAllocatable(nodeId),
      orgQuotaApi.listManagers(nodeId),
    ])
    const raw = m.data.members || []
    const members = await Promise.all(raw.map(async (u: any) => {
      const gg = await orgQuotaApi.listGrants('user', u.id)
      // Count only active grants funded by this node, summing amounts and balances.
      // Exclude direct personal grants and funding from other departments.
      const scoped = (gg.data.grants || []).filter((x: any) => x.effective && x.source_org_node_id === nodeId)
      const allocated = scoped.reduce((s: number, x: any) => s + (x.amount_microcents || 0), 0)
      const remaining = scoped.reduce((s: number, x: any) => s + Math.max(0, (x.amount_microcents || 0) - (x.used_microcents || 0)), 0)
      return { ...u, allocated_microcents: allocated, remaining_microcents: remaining }

    }))
    return {
      grants: g.data.grants || [],
      allocatable: a.data.allocatable_microcents ?? 0,
      allocatedChildren: a.data.allocated_children_microcents ?? 0,
      allocatedMembers: a.data.allocated_members_microcents ?? 0,
      memberUsed: a.data.member_used_microcents ?? 0,
      members,
      managers: mg.data.managers || [],
    }
  },
  allocate: (payload) => orgQuotaApi.allocate(payload).then(() => undefined),
  memberGrants: (userId) => orgQuotaApi.listGrants('user', userId).then((r) => r.data.grants || []),
  getUserModels: (userId) => orgQuotaApi.getUserModels(userId).then((r) => r.data.models || []),
  addUserModel: (userId, model) => orgQuotaApi.addUserModel(userId, model).then(() => undefined),
  removeUserModel: (userId, model) => orgQuotaApi.removeUserModel(userId, model).then(() => undefined),
  listPresets: () => orgQuotaApi.listPresets().then((r) => r.data.presets || []),
  applyPreset: (userId, presetId) => orgQuotaApi.applyPreset(userId, presetId).then(() => undefined),
  listEnabledModels: () => publicApi.listModels().then((r) => r.data.models || []),
  // Limit children to parent capacity. Roots have no limit.
  parentCap: async (node) => {
    if (!node.parent_id) return null
    const { data } = await orgQuotaApi.nodeAllocatable(node.parent_id)
    return data.allocatable_microcents ?? 0
  },
  addManager: (nodeId, userId) => orgQuotaApi.addManager(nodeId, userId).then(() => undefined),
  removeManager: (nodeId, userId) => orgQuotaApi.removeManager(nodeId, userId).then(() => undefined),
  searchUsers: (kw) => userApi.list({ page: 1, page_size: 20, search: kw })
    .then((r) => (r.data.users || []).map((u: any) => ({ value: u.id, label: `${u.name}(${u.employee_id})` }))),
  createNode: (data) => orgQuotaApi.createNode(data).then(() => undefined),
  importOrgs: (file) => orgQuotaApi.importOrgs(file).then((r) => r.data),
  importMembers: (file) => orgQuotaApi.importMembers(file).then((r) => r.data),
  importManagers: (file) => orgQuotaApi.importManagers(file).then((r) => r.data),
  loadFallbackUsers: () => userApi.list({ page: 1, page_size: 200 }).then((r) => r.data.users || []),
}

function OrgTreeTab({ onGoToPresets }: { onGoToPresets?: () => void }) {
  const { t } = useTranslation()
  const features: OrgTreeFeatures = {
    title: t('orgQuota.treeTitle'),
    showManagers: adminRole() === 'super_admin',
    showCreateImport: true,
    showMemberAlloc: true,
    showMemberModel: true,
    showTopup: true,
    showFallback: true,
    canAllocNode: node => !!node.parent_id || adminRole() === 'super_admin',
    stateKey: 'admin',
  }
  return <OrgTreeView adapter={adminTreeAdapter} features={features} onGoToPresets={onGoToPresets} />
}

// Private model presets owned by the current user
const adminPresetApi: PresetManagerApi = {
  listPresets: () => orgQuotaApi.listPresets().then((r) => r.data.presets || []),
  createPreset: (data) => orgQuotaApi.createPreset(data).then((r) => r.data),
  deletePreset: (id) => orgQuotaApi.deletePreset(id).then(() => undefined),
  presetItems: (id) => orgQuotaApi.presetItems(id).then((r) => r.data.models || []),
  addPresetItem: (id, model) => orgQuotaApi.addPresetItem(id, model).then(() => undefined),
  removePresetItem: (id, model) => orgQuotaApi.removePresetItem(id, model).then(() => undefined),
  listEnabledModels: () => publicApi.listModels().then((r) => r.data.models || []),
}

function PresetManager() {
  return <PresetManagerView api={adminPresetApi} />
}

const adminMemberAdapter: MemberSourceAdapter = {
  listMembers: (search) => orgQuotaApi.listAllMembers(search).then((r) => r.data.members || []),
  allocate: (payload) => orgQuotaApi.allocate(payload).then(() => undefined),
  listGrants: (userId) => orgQuotaApi.listGrants('user', userId).then((r) => r.data.grants || []),
  getUserModels: (userId) => orgQuotaApi.getUserModels(userId).then((r) => r.data.models || []),
  addUserModel: (userId, model) => orgQuotaApi.addUserModel(userId, model).then(() => undefined),
  removeUserModel: (userId, model) => orgQuotaApi.removeUserModel(userId, model).then(() => undefined),
  listPresets: () => orgQuotaApi.listPresets().then((r) => r.data.presets || []),
  applyPreset: (userId, presetId) => orgQuotaApi.applyPreset(userId, presetId).then(() => undefined),
  getUserUsage: (userId) => usageApi.userUsage(userId).then((r) => ({ records: r.data.records || [], total: r.data.total || 0 })),
  listEnabledModels: () => publicApi.listModels().then((r) => r.data.models || []),
  nodeAllocatable: (nodeId) => orgQuotaApi.nodeAllocatable(nodeId).then((r) => r.data.allocatable_microcents ?? 0),
  getUserKey: (userId) => userApi.get(userId).then((r) => ({ sk_prefix: r.data.sk_prefix, auth_version: r.data.auth_version, is_active: r.data.is_active })),
  rotateUserKey: (userId, version, password) => userApi.changeKey(userId, 'rotate-key', version, password).then(r => r.data),
}

function MemberListTab({ onGoToPresets }: { onGoToPresets?: () => void }) {
  return <MemberListView adapter={adminMemberAdapter} features={{ showTopup: true }} onGoToPresets={onGoToPresets} />
}

export default function OrgQuotaPage() {
  const { t } = useTranslation()
  const [tab, setTab] = useState('tree')
  const goToPresets = () => setTab('models')
  return (
    <div>
      {/* Align title and subtitle to leave room for both panes. */}
      <div style={{ display: 'flex', alignItems: 'baseline', gap: 12, flexWrap: 'wrap', margin: '4px 0 20px' }}>
        <div style={{ fontSize: 22, fontWeight: 650, letterSpacing: '-0.02em', color: 'var(--tokreef-ink)', lineHeight: 1.2 }}>
          {t('orgQuota.title')}
        </div>
        <div style={{ fontSize: 13, color: 'var(--tokreef-ink-2)' }}>
          {t('orgQuota.subtitle')}
        </div>
      </div>
      <Tabs
        activeKey={tab}
        onChange={setTab}
        tabPosition="left"
        className="tokreef-vtabs"
        items={[
          { key: 'tree', label: t('orgQuota.tabTree'), children: <OrgTreeTab onGoToPresets={goToPresets} /> },
          { key: 'members', label: t('orgQuota.tabMembers'), children: <Card><MemberListTab onGoToPresets={goToPresets} /></Card> },
          { key: 'models', label: t('orgQuota.tabPresets'), children: <Card><PresetManager /></Card> },
        ]}
      />
    </div>
  )
}

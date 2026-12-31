import { useEffect, useMemo, useState, type Key } from 'react'
import {
  Card, Tree, Table, Modal, Form, Input, InputNumber, Button,
  message, Space, Typography, Alert, DatePicker, Empty,
} from 'antd'
import { PlusOutlined, UploadOutlined, ReloadOutlined, DownloadOutlined, ApartmentOutlined, WarningOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import type { ModelOption, Preset } from './MemberListView'
import { COLORS } from '../theme'
import { ORG_CSV_TEMPLATE, downloadCsv } from './org/csv'
import ImportModal from './org/ImportModal'
import ModelConfigModal from './org/ModelConfigModal'
import NodeDetailPanel from './org/NodeDetailPanel'

const { Text } = Typography

const D2MC = (d: number) => Math.round(d * 1e8)
const MC2D = (mc: number) => mc / 1e8

export interface OrgNodeData {
  id: string
  code: string
  parent_id: string | null
  name: string
  total_microcents?: number
  allocated_microcents?: number
  [k: string]: any
}

export interface NodeDetailData {
  grants: any[]
  allocatable: number
  allocatedChildren?: number // Child allocations in microcents
  allocatedMembers?: number  // Direct member allocations in microcents
  memberUsed?: number        // Member spending in microcents
  members: any[]     // Each row includes allocated_microcents and remaining_microcents.
  managers?: any[]   // Used only with showManagers.
}

// Admin and manager adapters fetch the entire visible subtree once.
// Build the small tree locally to support search and path expansion.
export interface OrgTreeAdapter {
  // Fetch the full tree for admins or the managed subtree for managers.
  loadFlatSubtree: () => Promise<OrgNodeData[]>
  // Pool, available balance, direct members and optional managers.
  nodeDetail: (nodeId: string) => Promise<NodeDetailData>
  // Allocate funds to nodes or members.
  allocate: (payload: Record<string, any>) => Promise<void>
  // Fetch grants to calculate the maximum replacement base.
  memberGrants: (userId: string) => Promise<any[]>

  // Member models and presets when showMemberModel is enabled.
  getUserModels?: (userId: string) => Promise<string[]>
  addUserModel?: (userId: string, model: string) => Promise<void>
  removeUserModel?: (userId: string, model: string) => Promise<void>
  listPresets?: () => Promise<Preset[]>
  applyPreset?: (userId: string, presetId: string) => Promise<void>
  listEnabledModels?: () => Promise<ModelOption[]>
  // Limit children to the parent's available pool. Root has no limit.
  parentCap?: (node: OrgNodeData, nodeMap: Record<string, OrgNodeData>) => Promise<number | null>

  // Manage assignments when showManagers is enabled.
  addManager?: (nodeId: string, userId: string) => Promise<void>
  removeManager?: (nodeId: string, userId: string) => Promise<void>
  searchUsers?: (kw: string) => Promise<{ value: string; label: string }[]>

  // Create and import when showCreateImport is enabled.
  createNode?: (data: Record<string, any>) => Promise<void>
  importOrgs?: (file: File) => Promise<any>
  importMembers?: (file: File) => Promise<any>
  importManagers?: (file: File) => Promise<any>
  // Fallback user list when showFallback is enabled.
  loadFallbackUsers?: () => Promise<any[]>
}

export interface OrgTreeFeatures {
  title: string          // The page supplies a localized title for the visible tree.
  showManagers: boolean
  showCreateImport: boolean
  showMemberAlloc: boolean
  showMemberModel: boolean
  showTopup: boolean
  showFallback: boolean
  // Admins can edit all nodes. Managers need access to the parent.
  canAllocNode: (node: OrgNodeData, nodeMap: Record<string, OrgNodeData>) => boolean
  // Explain why a node such as a managed root cannot be funded here.
  rootHint?: string
  emptyText?: string     // Empty tree hint
  // Separate storage keys for admin and manager tree state.
  stateKey?: string
}

// Remember expanded branches and the selected node.
function readTreeState(key: string): { expanded?: string[]; selected?: string } | null {
  try { return JSON.parse(localStorage.getItem(key) || 'null') } catch { return null }
}
function saveTreeState(key: string, expanded: Key[], selected?: string) {
  try { localStorage.setItem(key, JSON.stringify({ expanded, selected })) } catch { /* ignore */ }
}

// Follow parent_id to list ancestors excluding the current node.
function ancestorsOf(id: string, map: Record<string, OrgNodeData>): string[] {
  const chain: string[] = []
  let cur = map[id]?.parent_id
  while (cur && map[cur]) { chain.push(cur); cur = map[cur].parent_id ?? null }
  return chain
}

export default function OrgTreeView({
  adapter,
  features,
  onGoToPresets,
}: {
  adapter: OrgTreeAdapter
  features: OrgTreeFeatures
  onGoToPresets?: () => void
}) {
  const { t } = useTranslation()
  const storeKey = `tokreef_orgtree_${features.stateKey || 'default'}`

  const [flatNodes, setFlatNodes] = useState<OrgNodeData[]>([])
  const [treeData, setTreeData] = useState<any[]>([])
  const [expandedKeys, setExpandedKeys] = useState<Key[]>([])
  const [nodeMap, setNodeMap] = useState<Record<string, OrgNodeData>>({})
  const [hasTree, setHasTree] = useState<boolean | null>(null) // Null means unknown. False selects the fallback view.
  const [fallbackUsers, setFallbackUsers] = useState<any[]>([])
  const [treeKw, setTreeKw] = useState('') // Tree search term

  const [selNode, setSelNode] = useState<OrgNodeData | null>(null)
  const [grants, setGrants] = useState<any[]>([])
  const [allocatable, setAllocatable] = useState<number>(0)
  // Child allocations, member allocations and member spending
  const [outflow, setOutflow] = useState<{ children: number; members: number; used: number }>({ children: 0, members: 0, used: 0 })
  const [members, setMembers] = useState<any[]>([])
  const [managers, setManagers] = useState<any[]>([])

  const [createOpen, setCreateOpen] = useState(false)
  const [form] = Form.useForm()
  const [importOpen, setImportOpen] = useState(false)

  const [allocOpen, setAllocOpen] = useState(false)
  const [allocMax, setAllocMax] = useState<number | null>(null) // Parent capacity for node funding. Null means unlimited.
  const [allocForm] = Form.useForm()

  const [mAllocOpen, setMAllocOpen] = useState(false)
  const [mAllocKind, setMAllocKind] = useState<'base' | 'topup'>('base')
  const [mTarget, setMTarget] = useState<any>(null)
  const [mAllocMax, setMAllocMax] = useState<number | null>(null)
  const [mForm] = Form.useForm()

  // Member model settings
  const [enabledModels, setEnabledModels] = useState<ModelOption[]>([])
  const [modelOpen, setModelOpen] = useState(false)
  const [modelTarget, setModelTarget] = useState<any>(null)

  // Build from flat data. Missing parents identify roots, childless nodes are leaves.
  const buildFlatTree = (flat: OrgNodeData[]) => {
    const ids = new Set(flat.map((n) => n.id))
    const build = (n: OrgNodeData): any => {
      const kids = flat.filter((c) => c.parent_id === n.id).map(build)
      return { key: n.id, node: n, isLeaf: kids.length === 0, ...(kids.length ? { children: kids } : {}) }
    }
    const roots = flat.filter((n) => !n.parent_id || !ids.has(n.parent_id))
    return roots.map(build)
  }

  const loadDetail = async (node: OrgNodeData) => {
    setSelNode(node)
    try {
      const d = await adapter.nodeDetail(node.id)
      setGrants(d.grants || [])
      setAllocatable(d.allocatable ?? 0)
      setOutflow({ children: d.allocatedChildren ?? 0, members: d.allocatedMembers ?? 0, used: d.memberUsed ?? 0 })
      setMembers(d.members || [])
      setManagers(d.managers || [])
    } catch (e: any) {
      message.error(e?.response?.data?.message || t('orgQuota.loadDetailFailed'))
      setGrants([]); setAllocatable(0); setOutflow({ children: 0, members: 0, used: 0 }); setMembers([]); setManagers([])
    }
  }

  const loadTree = async (preserveExpansion = false) => {
    try {
      const flat = (await adapter.loadFlatSubtree()) || []
      const map = Object.fromEntries(flat.map((n) => [n.id, n]))
      const ids = new Set(flat.map((n) => n.id))
      const roots = flat.filter((n) => !n.parent_id || !ids.has(n.parent_id))
      setFlatNodes(flat)
      setNodeMap(map)
      setTreeData(buildFlatTree(flat))
      setHasTree(flat.length > 0)
      if (flat.length === 0) {
        if (features.showFallback && adapter.loadFallbackUsers) {
          setFallbackUsers(await adapter.loadFallbackUsers())
        }
        return
      }
      if (!preserveExpansion) {
        // Restore saved state or expand roots and select the first one.
        const saved = readTreeState(storeKey)
        const savedExpanded = (saved?.expanded || []).filter((id) => ids.has(id))
        const selectedId = saved?.selected && ids.has(saved.selected) ? saved.selected : roots[0]?.id
        const expanded = new Set<string>(savedExpanded.length > 0 ? savedExpanded : roots.map((r) => r.id))
        if (selectedId) {
          // Expand the selected path to reveal its immediate children.
          ancestorsOf(selectedId, map).forEach((id) => expanded.add(id))
          expanded.add(selectedId)
        }
        setExpandedKeys(Array.from(expanded))
        if (selectedId && map[selectedId]) loadDetail(map[selectedId])
      }
    } catch (e: any) {
      message.error(e?.response?.data?.message || t('orgQuota.loadTreeFailed'))
    }
  }
  useEffect(() => { loadTree() }, [])
  useEffect(() => {
    if (features.showMemberModel && adapter.listEnabledModels) {
      adapter.listEnabledModels().then(setEnabledModels).catch(() => setEnabledModels([]))
    }
  }, [])

  // Load details, expand one level and persist selection.
  const selectNode = (n: OrgNodeData) => {
    loadDetail(n)
    setExpandedKeys((prev) => {
      const next = prev.includes(n.id) ? prev : [...prev, n.id]
      saveTreeState(storeKey, next, n.id)
      return next
    })
  }

  const onExpandChange = (keys: Key[]) => {
    setExpandedKeys(keys)
    saveTreeState(storeKey, keys, selNode?.id)
  }

  // Expand ancestors of matches, highlight titles and restore expansion on clear.
  const kw = treeKw.trim().toLowerCase()
  const searchExpandedKeys = useMemo(() => {
    if (!kw) return null
    const expanded = new Set<string>(expandedKeys.map(String))
    for (const n of flatNodes) {
      if (n.name.toLowerCase().includes(kw) || n.code.toLowerCase().includes(kw)) {
        ancestorsOf(n.id, nodeMap).forEach((id) => expanded.add(id))
      }
    }
    return Array.from(expanded)
  }, [kw, flatNodes, nodeMap, expandedKeys])

  // Keep name and code together above the quota figures.
  const renderNodeTitle = (tn: any) => {
    const n: OrgNodeData = tn.node
    if (!n) return tn.title
    const over = (n.allocated_microcents ?? 0) > (n.total_microcents ?? 0)
    const matched = !!kw && (n.name.toLowerCase().includes(kw) || n.code.toLowerCase().includes(kw))
    return (
      <div style={{ padding: '2px 0' }}>
        <div style={{ display: 'flex', gap: 8, alignItems: 'baseline' }}>
          <span style={{ fontWeight: matched ? 600 : undefined, color: matched ? 'var(--tokreef-primary)' : undefined }}>{n.name}</span>
          <Text type="secondary" style={{ fontSize: 12, fontFamily: 'var(--tokreef-mono)' }}>{n.code}</Text>
        </div>
        {n.total_microcents != null && (
          <div className="tokreef-num" style={{ fontSize: 12, color: 'var(--tokreef-ink-3)', marginTop: 1 }}>
            {t('orgQuota.quotaShort')} ${MC2D(n.total_microcents).toFixed(0)}
            <span style={{ color: over ? COLORS.danger : undefined, fontWeight: over ? 600 : undefined }}>
              {' · '}{t('orgQuota.issuedShort')} ${MC2D(n.allocated_microcents ?? 0).toFixed(0)}
              {over && <WarningOutlined style={{ marginLeft: 4 }} />}
            </span>
          </div>
        )}
      </div>
    )
  }

  const addManager = async (userId: string) => {
    if (!selNode || !adapter.addManager) return
    await adapter.addManager(selNode.id, userId)
    message.success(t('orgQuota.managerAdded')); loadDetail(selNode)
  }
  const removeManager = async (userId: string) => {
    if (!selNode || !adapter.removeManager) return
    await adapter.removeManager(selNode.id, userId); loadDetail(selNode)
  }

  const canAlloc = selNode ? features.canAllocNode(selNode, nodeMap) : false

  const openAlloc = async () => {
    if (!selNode) return
    let cap: number | null = null
    if (adapter.parentCap) cap = await adapter.parentCap(selNode, nodeMap)
    // Include the existing base amount released to the parent on replacement.
    const ownBase = grants.find((g) => g.category === 'base' && g.status === 'active')?.amount_microcents || 0
    setAllocMax(cap === null ? null : cap + ownBase)
    allocForm.resetFields()
    setAllocOpen(true)
  }

  const submitAlloc = async () => {
    if (!selNode) return
    try {
      const v = await allocForm.validateFields()
      await adapter.allocate({
        source_org_node_id: selNode.parent_id || null,
        owner_type: 'org_node',
        owner_id: selNode.id,
        amount_microcents: D2MC(v.amount_usd),
        category: 'base',
        priority: v.priority,
        source_label: v.source_label || '',
      })
      message.success(t('orgQuota.nodeQuotaSaved'))
      setAllocOpen(false); allocForm.resetFields()
      await loadTree(true); loadDetail(selNode)
    } catch (e: any) {
      if (e?.response) message.error(e.response.data?.message || t('orgQuota.allocNodeFailed'))
    }
  }

  const openMemberAlloc = async (member: any, kind: 'base' | 'topup') => {
    if (!selNode) return
    setMTarget(member); setMAllocKind(kind); mForm.resetFields(); setMAllocMax(null)
    if (kind === 'base') {
      try {
        const g = await adapter.memberGrants(member.id)
        const ownBase = g.find((x: any) => x.category === 'base' && x.effective && x.source_org_node_id === selNode.id)?.amount_microcents || 0
        setMAllocMax(allocatable + ownBase)
      } catch { setMAllocMax(allocatable) }
    }
    setMAllocOpen(true)
  }

  const submitMemberAlloc = async () => {
    if (!selNode || !mTarget) return
    try {
      const v = await mForm.validateFields()
      const payload: any = {
        source_org_node_id: selNode.id,
        owner_type: 'user',
        owner_id: mTarget.id,
        amount_microcents: D2MC(v.amount_usd),
        category: mAllocKind,
        priority: v.priority ?? 100,
        source_label: v.source_label || '',
      }
      if (mAllocKind === 'topup') payload.valid_to = v.valid_to.format('YYYY-MM-DDT00:00:00')
      await adapter.allocate(payload)
      message.success(mAllocKind === 'base' ? t('orgQuota.baseQuotaSaved') : t('orgQuota.topupIssued'))
      setMAllocOpen(false); loadDetail(selNode)
    } catch (e: any) {
      if (e?.response) message.error(e.response.status === 409 ? t('budget.conflict') : t('orgQuota.allocMemberFailed'))
    }
  }

  const submitCreate = async () => {
    if (!adapter.createNode) return
    try {
      const v = await form.validateFields()
      await adapter.createNode({ code: v.code, name: v.name, parent_id: v.parent_id || null })
      message.success(t('orgQuota.nodeCreated'))
      setCreateOpen(false); form.resetFields(); loadTree(true)
    } catch (e: any) {
      if (e?.response) message.error(e.response.data?.message || t('orgQuota.createFailed'))
    }
  }

  return (
    <Space direction="vertical" style={{ width: '100%' }} size="middle">
      <Space wrap>
        {features.showCreateImport && (
          <Button icon={<PlusOutlined />} type="primary" onClick={() => setCreateOpen(true)}>{t('orgQuota.newNode')}</Button>
        )}
        <Button icon={<ReloadOutlined />} onClick={() => loadTree()}>{t('orgQuota.refresh')}</Button>
        {features.showCreateImport && (
          <Button icon={<UploadOutlined />} onClick={() => setImportOpen(true)}>{t('orgQuota.importData')}</Button>
        )}
      </Space>

      {hasTree === false && features.showFallback ? (
        <Card>
          {/* Guide users through creating their first tree. */}
          <div style={{ textAlign: 'center', padding: '48px 24px 40px' }}>
            <div style={{
              width: 56, height: 56, borderRadius: 14, margin: '0 auto',
              display: 'flex', alignItems: 'center', justifyContent: 'center',
              background: '#F1EFEA', color: 'var(--tokreef-ink-2)', fontSize: 24,
            }}>
              <ApartmentOutlined />
            </div>
            <div style={{ fontSize: 17, fontWeight: 600, color: 'var(--tokreef-ink)', marginTop: 16 }}>{t('orgQuota.emptyTreeTitle')}</div>
            <div style={{ fontSize: 13, color: 'var(--tokreef-ink-2)', marginTop: 6, lineHeight: 1.6 }}>
              {t('orgQuota.emptyTreeDesc')}
            </div>
            <Space style={{ marginTop: 20 }}>
              <Button type="primary" icon={<UploadOutlined />} onClick={() => setImportOpen(true)}>{t('orgQuota.importData')}</Button>
              <Button icon={<DownloadOutlined />} onClick={() => downloadCsv('org.csv', ORG_CSV_TEMPLATE)}>{t('orgQuota.downloadOrgTemplate')}</Button>
            </Space>
          </div>
          {fallbackUsers.length > 0 && (
            <div style={{ marginTop: 8 }}>
              <div style={{ marginBottom: 12 }}>
                <span className="tokreef-eyebrow">{t('orgQuota.fallbackUsers')}</span>
              </div>
              <Table rowKey="id" size="small" pagination={{ pageSize: 20 }} dataSource={fallbackUsers}
                columns={[
                  { title: t('common.employeeId'), dataIndex: 'employee_id', width: 120 },
                  { title: t('common.name'), dataIndex: 'name', width: 120 },
                  { title: t('common.email'), dataIndex: 'email', ellipsis: true },
                  { title: t('common.businessUnit'), dataIndex: 'business_unit', width: 140, render: (v: string) => v || '-' },
                  { title: t('common.department'), dataIndex: 'department', width: 140, render: (v: string) => v || '-' },
                ]} />
            </div>
          )}
        </Card>
      ) : (
        // Stretch both cards to equal height and scroll inside their bodies.
        <div style={{ display: 'flex', gap: 16, alignItems: 'stretch' }}>
          <Card size="small" title={features.title}
            style={{ flex: '0 0 400px', maxWidth: 440, display: 'flex', flexDirection: 'column' }}
            styles={{ body: { flex: 1, maxHeight: 'calc(100vh - 240px)', minHeight: 360, overflow: 'auto' } }}>
            {treeData.length === 0 ? (
              <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description={features.emptyText || t('orgQuota.noNodes')} />
            ) : (
              <Space direction="vertical" style={{ width: '100%' }} size="small">
                <Input.Search placeholder={t('orgQuota.treeSearch')} allowClear size="small"
                  onChange={(e) => setTreeKw(e.target.value)} onSearch={(v) => setTreeKw(v)} />
                <Tree treeData={treeData}
                  titleRender={renderNodeTitle}
                  selectedKeys={selNode ? [selNode.id] : []}
                  expandedKeys={searchExpandedKeys ?? expandedKeys}
                  onExpand={onExpandChange}
                  onSelect={(_, info: any) => info.node?.node && selectNode(info.node.node)} />
              </Space>
            )}
          </Card>

          <Card size="small" style={{ flex: '1 1 auto', minWidth: 0, display: 'flex', flexDirection: 'column' }}
            styles={{ body: { flex: 1, maxHeight: 'calc(100vh - 240px)', minHeight: 360, overflow: 'auto' } }}
            title={selNode ? `${selNode.name}(${selNode.code})` : t('orgQuota.nodeDetailTitle')}>
            {!selNode ? (
              <div style={{ textAlign: 'center', padding: '72px 24px' }}>
                <ApartmentOutlined style={{ fontSize: 26, color: 'var(--tokreef-ink-3)' }} />
                <div style={{ fontSize: 15, fontWeight: 600, color: 'var(--tokreef-ink)', marginTop: 12 }}>{t('orgQuota.selectNode')}</div>
                <div style={{ fontSize: 13, color: 'var(--tokreef-ink-2)', marginTop: 4 }}>{t('orgQuota.selectNodeHint')}</div>
              </div>
            ) : (
              <NodeDetailPanel
                node={selNode} grants={grants} allocatable={allocatable} outflow={outflow}
                members={members} managers={managers}
                features={features} canAlloc={canAlloc}
                onOpenAlloc={openAlloc}
                onOpenMemberAlloc={openMemberAlloc}
                onOpenModels={(m) => { setModelTarget(m); setModelOpen(true) }}
                searchUsers={adapter.searchUsers}
                onAddManager={addManager}
                onRemoveManager={removeManager}
              />
            )}
          </Card>
        </div>
      )}

      {features.showCreateImport && (
        <Modal title={t('orgQuota.createNodeTitle')} open={createOpen} onOk={submitCreate} onCancel={() => setCreateOpen(false)}>
          <Form form={form} layout="vertical">
            <Form.Item name="code" label={t('orgQuota.codeLabel')} rules={[{ required: true }]}><Input /></Form.Item>
            <Form.Item name="name" label={t('orgQuota.nameLabel')} rules={[{ required: true }]}><Input /></Form.Item>
            <Form.Item name="parent_id" label={t('orgQuota.parentIdLabel')}><Input /></Form.Item>
            <Text type="secondary" style={{ fontSize: 12 }}>{t('orgQuota.createNodeHint')}</Text>
          </Form>
        </Modal>
      )}

      {features.showCreateImport && (
        <ImportModal open={importOpen} onClose={() => setImportOpen(false)}
          importers={{
            orgs: (f) => adapter.importOrgs!(f),
            members: (f) => adapter.importMembers!(f),
            managers: (f) => adapter.importManagers!(f),
          }}
          onImported={() => loadTree()} />
      )}

      <Modal title={t('orgQuota.allocNodeTitle', { name: selNode?.name || '' })} open={allocOpen}
        onOk={submitAlloc} onCancel={() => setAllocOpen(false)}>
        <Alert type={allocMax !== null ? 'warning' : 'info'} showIcon style={{ marginBottom: 12 }}
          message={allocMax !== null
            ? t('orgQuota.allocFromParent', { max: MC2D(allocMax).toFixed(4) })
            : t('orgQuota.allocFromRoot')} />
        <Form form={allocForm} layout="vertical" initialValues={{ priority: 100 }}>
          <Form.Item name="amount_usd"
            label={allocMax !== null ? t('orgQuota.amountLabelMax', { max: MC2D(allocMax).toFixed(4) }) : t('orgQuota.amountLabel')}
            rules={[
              { required: true, message: t('orgQuota.amountRequired') },
              () => ({
                validator(_, value) {
                  if (allocMax !== null && value > MC2D(allocMax)) {
                    return Promise.reject(new Error(t('orgQuota.exceedParentCap', { max: MC2D(allocMax).toFixed(4) })))
                  }
                  return Promise.resolve()
                },
              }),
            ]}>
            <InputNumber min={0} step={100} style={{ width: '100%' }} />
          </Form.Item>
        </Form>
      </Modal>

      <Modal title={mAllocKind === 'base'
        ? t('orgQuota.allocBaseTitle', { name: mTarget?.name || '' })
        : t('orgQuota.topupTitle', { name: mTarget?.name || '' })}
        open={mAllocOpen} onOk={submitMemberAlloc} onCancel={() => setMAllocOpen(false)}>
        <Alert type="info" showIcon style={{ marginBottom: 12 }}
          message={t('orgQuota.allocSource', { name: selNode?.name || '', max: MC2D(allocatable).toFixed(4) })} />
        <Form form={mForm} layout="vertical" initialValues={{ priority: 100 }}>
          <Form.Item name="amount_usd"
            label={mAllocKind === 'base' && mAllocMax !== null
              ? t('orgQuota.amountLabelMax', { max: MC2D(mAllocMax).toFixed(4) })
              : t('orgQuota.amountLabel')}
            rules={[
              { required: true, message: t('orgQuota.amountRequired') },
              () => ({
                validator(_, value) {
                  if (mAllocKind === 'base' && mAllocMax !== null && value > MC2D(mAllocMax)) {
                    return Promise.reject(new Error(t('orgQuota.exceedNodeCap', { max: MC2D(mAllocMax).toFixed(4) })))
                  }
                  return Promise.resolve()
                },
              }),
            ]}>
            <InputNumber min={0} step={100} style={{ width: '100%' }} />
          </Form.Item>
          {mAllocKind === 'topup' && (
            <Form.Item name="valid_to" label={t('orgQuota.validTo')} rules={[{ required: true, message: t('orgQuota.validToRequired') }]}>
              <DatePicker style={{ width: '100%' }} />
            </Form.Item>
          )}
        </Form>
      </Modal>

      {features.showMemberModel && adapter.getUserModels && (
        <ModelConfigModal open={modelOpen} target={modelTarget}
          api={{
            getUserModels: adapter.getUserModels,
            addUserModel: adapter.addUserModel!,
            removeUserModel: adapter.removeUserModel!,
            listPresets: adapter.listPresets!,
            applyPreset: adapter.applyPreset!,
          }}
          enabledModels={enabledModels}
          onClose={() => setModelOpen(false)}
          onGoToPresets={onGoToPresets} />
      )}
    </Space>
  )
}

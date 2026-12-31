import api from './client'
import { userClient } from './client'
import axios from 'axios'
import type { LoginRequest, LoginResponse, QuotaConfig } from './types'

export const authApi = {
  login: (data: LoginRequest) => api.post<LoginResponse>('/auth/login', data),
}

export const userApi = {
  list: (params?: Record<string, any>) => api.get('/users', { params }),
  get: (id: string) => api.get(`/users/${id}`),
  create: (data: Record<string, any>) => api.post('/users', data),
  update: (id: string, data: Record<string, any>) => api.patch(`/users/${id}`, data),
  changeKey: (id: string, action: 'rotate-key' | 'revoke-key' | 'activate' | 'deactivate', auth_version: number, password: string) => {
    const data = { auth_version, password }
    return action === 'deactivate'
      ? api.delete(`/users/${id}`, { data })
      : api.post(`/users/${id}/${action}`, data)
  },
  downloadKeys: (id: string, password: string) => api.post(`/users/import/${id}/keys`, { password }, { responseType: 'blob' }),
  importCsv: (file: File, count: number, opening?: { amount_microcents: number; models: string[] }) => {
    const formData = new FormData()
    formData.append('count', String(count))
    if (opening) formData.append('opening', JSON.stringify(opening))
    formData.append('file', file)
    return api.post('/users/import', formData, {
      headers: { 'Content-Type': 'multipart/form-data' },
    })
  },
  importHistory: (params?: Record<string, any>) => api.get('/users/import/history', { params }),
  importResult: (batchId: string) => api.get(`/users/import/${batchId}/result`, { responseType: 'blob' }),
}

export const modelApi = {
  list: () => api.get('/models'),
  get: (id: string) => api.get(`/models/${id}`),
  create: (data: Record<string, any>) => api.post('/models', data),
  update: (id: string, data: Record<string, any>) => api.patch(`/models/${id}`, data),
  enable: (id: string) => api.post(`/models/${id}/enable`),
  disable: (id: string) => api.post(`/models/${id}/disable`),
}

export const quotaApi = {
  getGlobal: () => api.get<QuotaConfig>('/quotas/global'),
  updateGlobal: (data: QuotaConfig) => api.put('/quotas/global', data),
  getUser: (userId: string) => api.get(`/quotas/users/${userId}`),
}

export const usageApi = {
  list: (params?: Record<string, any>) => api.get('/usage', { params }),
  summary: (params?: Record<string, any>) => api.get('/usage/summary', { params }),
  userUsage: (userId: string, params?: Record<string, any>) => api.get(`/usage/users/${userId}`, { params }),
  exportCsv: (params?: Record<string, any>) => api.get('/usage/export', { params, responseType: 'blob' }),
}

export const statsApi = {
  overview: (params?: Record<string, any>) => api.get('/stats/overview', { params }),
  models: (params?: Record<string, any>) => api.get('/stats/models', { params }),
  modelDetail: (id: string, params?: Record<string, any>) => api.get(`/stats/models/${id}`, { params }),
  users: (params?: Record<string, any>) => api.get('/stats/users', { params }),
  userDetail: (id: string, params?: Record<string, any>) => api.get(`/stats/users/${id}`, { params }),
  trends: (params?: Record<string, any>) => api.get('/stats/trends', { params }),
  departments: (params?: Record<string, any>) => api.get('/stats/departments', { params }),
  quotaAlerts: (params?: Record<string, any>) => api.get('/stats/quota-alerts', { params }),
}

export const auditApi = {
  list: (params?: Record<string, any>) => api.get('/audit-log', { params }),
}

export const requestLogApi = {
  list: (params?: Record<string, any>) => api.get('/request-logs', { params }),
}

export const systemConfigApi = {
  get: () => api.get('/system-config'),
  update: (data: Record<string, any>) => api.put('/system-config', data),
  restart: () => api.post('/system/restart'),
  testUpstream: (data: { base_url: string; api_key: string }) => api.post('/system/test-upstream', data),
  changePassword: (data: { old_password: string; new_password: string }) => api.post('/auth/change-password', data),
}

export const brandingApi = {
  uploadLogo: (file: File) => {
    const formData = new FormData()
    formData.append('file', file)
    return api.post('/branding/logo', formData, {
      headers: { 'Content-Type': 'multipart/form-data' },
    })
  },
  deleteLogo: () => api.delete('/branding/logo'),
  setTheme: (patch: { colorPrimary?: string; siteTitle?: string }) => api.post('/branding/theme', patch),
  deleteTheme: () => api.delete('/branding/theme'),
  uploadFavicon: (file: File) => {
    const formData = new FormData()
    formData.append('file', file)
    return api.post('/branding/favicon', formData, {
      headers: { 'Content-Type': 'multipart/form-data' },
    })
  },
  deleteFavicon: () => api.delete('/branding/favicon'),
}

// SSO API (no auth needed, uses absolute paths)
export const ssoApi = {
  config: () => axios.get('/sso/config'),
  login: () => axios.get('/sso/login', {
    headers: {
      'X-TokReef-Session': 'browser',
    },
  }),
  // Silent login: browser's SSO cookie (same origin, auto-attached) → web-session JWT
  webLogin: () => axios.get('/sso/web-login', {
    headers: {
      'X-TokReef-Session': 'browser',
    },
  }),
}

// User login (API key based)
export const userAuthApi = {
  login: (data: { employee_id: string; api_key: string }) => axios.post('/user/login', data, { headers: { 'X-TokReef-Session': 'browser' } }),
}

// User portal API (UserAuth JWT)
export const userPortalApi = {
  reveal: (api_key: string) => userClient.post('/me/api-key/reveal', { api_key }),
  me: () => userClient.get('/me'),
  usageSummary: (params?: Record<string, any>) => userClient.get('/usage/summary', { params }),
  usage: (params?: Record<string, any>) => userClient.get('/usage', { params }),
}

// Admin organization budgets, grants, models, presets and imports
// Department manager portal using userClient at /user/v1
export const managerApi = {
  myNodes: () => userClient.get('/manager/nodes'),
  subtree: () => userClient.get('/manager/subtree'),
  nodeDetail: (nodeId: string) => userClient.get(`/manager/nodes/${nodeId}/detail`),
  myMembers: (search?: string) => userClient.get('/manager/members', { params: search ? { search } : {} }),
  presets: () => userClient.get('/manager/presets'),
  allocate: (data: Record<string, any>) => userClient.post('/manager/grants', data),
  getMemberModels: (userId: string) => userClient.get(`/manager/users/${userId}/models`),
  addMemberModel: (userId: string, model: string) =>
    userClient.post(`/manager/users/${userId}/models`, { model }),
  removeMemberModel: (userId: string, model: string) =>
    userClient.delete(`/manager/users/${userId}/models/${encodeURIComponent(model)}`),
  applyPreset: (userId: string, presetId: string) =>
    userClient.post(`/manager/users/${userId}/apply-preset`, { preset_id: presetId }),
  getMemberUsage: (userId: string, params?: Record<string, any>) =>
    userClient.get(`/manager/users/${userId}/usage`, { params }),
  getMemberGrants: (userId: string) => userClient.get(`/manager/users/${userId}/grants`),
  createPreset: (data: { name: string; description?: string }) =>
    userClient.post('/manager/presets', data),
  deletePreset: (id: string) => userClient.delete(`/manager/presets/${id}`),
  presetItems: (id: string) => userClient.get(`/manager/presets/${id}/items`),
  addPresetItem: (id: string, model: string) =>
    userClient.post(`/manager/presets/${id}/items`, { model }),
  removePresetItem: (id: string, model: string) =>
    userClient.delete(`/manager/presets/${id}/items/${encodeURIComponent(model)}`),
}

// Public enabled models for member and preset selectors.
export const publicApi = {
  listModels: () => axios.get('/public/v1/models'),
}

export const orgQuotaApi = {
  // Organization tree
  listNodes: (parentId?: string) =>
    api.get('/org/nodes', { params: parentId ? { parent_id: parentId } : {} }),
  // Flat parent-first list ordered by path for department filters.
  nodesFlat: () => api.get('/org/nodes/flat'),
  createNode: (data: Record<string, any>) => api.post('/org/nodes', data),
  subtree: (id: string) => api.get(`/org/nodes/${id}/subtree`),
  nodeMembers: (id: string) => api.get(`/org/nodes/${id}/members`),
  moveNode: (id: string, newParentId: string | null) =>
    api.post(`/org/nodes/${id}/move`, { new_parent_id: newParentId }),
  // Many-to-many department managers
  listManagers: (nodeId: string) => api.get(`/org/nodes/${nodeId}/managers`),
  addManager: (nodeId: string, userId: string) => api.post(`/org/nodes/${nodeId}/managers`, { user_id: userId }),
  removeManager: (nodeId: string, userId: string) => api.delete(`/org/nodes/${nodeId}/managers/${userId}`),
  addMembership: (userId: string, orgNodeId: string) =>
    api.post('/org/memberships', { user_id: userId, org_node_id: orgNodeId }),
  removeMembership: (userId: string, orgNodeId: string) =>
    api.delete('/org/memberships', { data: { user_id: userId, org_node_id: orgNodeId } }),
  userNodes: (userId: string) => api.get(`/org/users/${userId}/nodes`),
  // All memberships across organizations for super admins
  listAllMembers: (search?: string) =>
    api.get('/org/members', { params: search ? { search } : {} }),
  // Budget grants
  listGrants: (ownerType: string, ownerId: string) =>
    api.get('/grants', { params: { owner_type: ownerType, owner_id: ownerId } }),
  allocate: (data: Record<string, any>) => api.post('/grants', data),
  userRemaining: (userId: string) => api.get(`/grants/users/${userId}/remaining`),
  nodeAllocatable: (nodeId: string) => api.get(`/grants/nodes/${nodeId}/allocatable`),
  transfer: (data: Record<string, any>) => api.post('/grants/transfer', data),
  voidGrant: (grantId: string) => api.post(`/grants/${grantId}/void`),
  // Model lists and presets
  getUserModels: (userId: string) => api.get(`/model-access/users/${userId}/models`),
  addUserModel: (userId: string, model: string) =>
    api.post(`/model-access/users/${userId}/models`, { model }),
  removeUserModel: (userId: string, model: string) =>
    api.delete(`/model-access/users/${userId}/models/${encodeURIComponent(model)}`),
  applyPreset: (userId: string, presetId: string) =>
    api.post(`/model-access/users/${userId}/apply-preset`, { preset_id: presetId }),
  listPresets: () => api.get('/model-access/presets'),
  createPreset: (data: Record<string, any>) => api.post('/model-access/presets', data),
  deletePreset: (id: string) => api.delete(`/model-access/presets/${id}`),
  presetItems: (id: string) => api.get(`/model-access/presets/${id}/items`),
  addPresetItem: (id: string, model: string) => api.post(`/model-access/presets/${id}/items`, { model }),
  removePresetItem: (id: string, model: string) =>
    api.delete(`/model-access/presets/${id}/items/${encodeURIComponent(model)}`),
  // Imports
  importOrgs: (file: File) => {
    const fd = new FormData()
    fd.append('file', file)
    return api.post('/import/orgs', fd, { headers: { 'Content-Type': 'multipart/form-data' } })
  },
  importMembers: (file: File) => {
    const fd = new FormData()
    fd.append('file', file)
    return api.post('/import/members', fd, { headers: { 'Content-Type': 'multipart/form-data' } })
  },
  importManagers: (file: File) => {
    const fd = new FormData()
    fd.append('file', file)
    return api.post('/import/managers', fd, { headers: { 'Content-Type': 'multipart/form-data' } })
  },
}

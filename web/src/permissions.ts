let current: { role?: string; username?: string; display_name?: string } = {}
export function setAdminProfile(admin?: typeof current) { current = admin || {} }
export const adminRole = () => current.role || ''
export const adminName = () => current.display_name || current.username || 'Admin'
export const isAuditor = () => adminRole() === 'auditor'

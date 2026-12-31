import { setCsrf, restoreSession, endSession } from './api/client'
import { setAdminProfile } from './permissions'
import { useState, useEffect, lazy, Suspense } from 'react'
import { Routes, Route, Navigate, useNavigate, useLocation } from 'react-router-dom'
import { Layout, Menu, Space, Typography, Avatar, Dropdown, Spin, Modal } from 'antd'
import { useTranslation } from 'react-i18next'
import {
  DashboardOutlined,
  UserOutlined,
  ApiOutlined,
  BarChartOutlined,
  AuditOutlined,
  TeamOutlined,
  LogoutOutlined,
  LineChartOutlined,
  InfoCircleOutlined,
  FileTextOutlined,
  SettingOutlined,
  RocketOutlined,
  ApartmentOutlined,
  MenuFoldOutlined,
  MenuUnfoldOutlined,
} from '@ant-design/icons'

import { ssoApi } from './api'
import BrandMark from './components/BrandMark'
import LanguageSwitch from './components/LanguageSwitch'
import ErrorBoundary from './components/ErrorBoundary'
import LoginPage from './pages/LoginPage'
import UserLayout from './layouts/UserLayout'

const DashboardPage = lazy(() => import('./pages/DashboardPage'))
const UserListPage = lazy(() => import('./pages/UserListPage'))
const UserDetailPage = lazy(() => import('./pages/UserDetailPage'))
const UserImportPage = lazy(() => import('./pages/UserImportPage'))
const ModelListPage = lazy(() => import('./pages/ModelListPage'))
const OrgQuotaPage = lazy(() => import('./pages/OrgQuotaPage'))
const UsagePage = lazy(() => import('./pages/UsagePage'))
const StatsPage = lazy(() => import('./pages/StatsPage'))
const AuditLogPage = lazy(() => import('./pages/AuditLogPage'))
const RequestLogsPage = lazy(() => import('./pages/RequestLogsPage'))
const AboutPage = lazy(() => import('./pages/AboutPage'))
const ReleaseNotesPage = lazy(() => import('./pages/ReleaseNotesPage'))
const AuditorsPage = lazy(() => import('./pages/AuditorsPage'))
const PasswordPage = lazy(() => import('./pages/PasswordPage'))
const SystemConfigPage = lazy(() => import('./pages/SystemConfigPage'))
const UserDashboardPage = lazy(() => import('./pages/portal/UserDashboardPage'))
const MyTeamPage = lazy(() => import('./pages/portal/MyTeamPage'))
const PublicModelsPage = lazy(() => import('./pages/PublicModelsPage'))
const AuthCallbackPage = lazy(() => import('./pages/AuthCallbackPage'))

const { Header, Sider, Content } = Layout
const { Text } = Typography

function App() {
  const [restoring, setRestoring] = useState(true)
  const [admin, setAdmin] = useState<any>(null)
  const [userInfo, setUserInfo] = useState<any>(null)
  const [role, setRole] = useState<'admin' | 'user' | null>(null)
  const [collapsed, setCollapsed] = useState(false)
  const [ssoLogoutButton, setSsoLogoutButton] = useState(true)
  const navigate = useNavigate()
  const location = useLocation()
  const { t } = useTranslation()

  useEffect(() => {
    let active = true
    restoreSession().then(({ data }) => {
      if (!active) return
      setCsrf(data.csrf)
      setAdminProfile(data.admin)
      setAdmin(data.admin)
      setUserInfo(data.user)
      setRole(data.admin ? 'admin' : 'user')
    }).catch(() => {}).finally(() => { if (active) setRestoring(false) })
    // Logout button visibility for SSO sessions is config-driven
    ssoApi.config()
      .then(res => setSsoLogoutButton(res.data.logout_button !== false))
      .catch(() => {})
    return () => { active = false }
  }, [])

  // Hide logout only for SSO-established sessions when configured; admin and
  // apikey sessions must always be able to log out.
  const showLogout = !(localStorage.getItem('tokreef_login_method') === 'sso' && !ssoLogoutButton)

  const handleLogin = (tk: string, info: any, r: 'admin' | 'user') => {
    setCsrf(tk)
    setAdminProfile(r === 'admin' ? info : undefined)
    if (r === 'admin') {
      setAdmin(info)
      setUserInfo(null)
      setRole('admin')
      navigate('/')
      // First login guidance
      if (info.role === 'super_admin' && !localStorage.getItem('tokreef_config_reviewed')) {
        setTimeout(() => {
          Modal.info({
            title: t('systemConfig.firstLoginTitle'),
            content: t('systemConfig.firstLoginContent'),
            okText: t('systemConfig.goToConfig'),
            onOk: () => navigate('/system-config'),
          })
        }, 500)
      }
    } else {
      setUserInfo(info)
      setAdmin(null)
      setRole('user')
      navigate('/portal')
    }
  }

  const handleLogout = async () => {
    // SSO single logout only applies to sessions established via SSO —
    // admin/apikey logins must not tear down the customer's SSO session.
    const loginMethod = localStorage.getItem('tokreef_login_method')
    // Resolve the SSO logout URL BEFORE tearing down state: clearing state
    // mounts LoginPage, whose silent SSO login (cookie still valid) would race
    // this async gap and write a fresh token back.
    let logoutUrl: string | undefined
    let logoutMethod = 'get'
    let logoutRedirect = true
    let logoutReturnUrl = '/login'
    if (loginMethod === 'sso') {
      try {
        const cfg = (await ssoApi.config()).data
        logoutUrl = cfg.logout_url
        logoutMethod = (cfg.logout_method || 'get').toLowerCase()
        logoutRedirect = cfg.logout_redirect !== false
        logoutReturnUrl = cfg.logout_return_url || '/login'
      } catch {}
    }
    try { await endSession() }
    catch { Modal.error({ title: t('common.failed') }); return }
    setCsrf('')
    localStorage.removeItem('tokreef_login_method')
    if (logoutUrl) {
      // SSO single logout — skip React state teardown so LoginPage never
      // mounts before the page unloads.
      if (logoutRedirect) {
        // The customer endpoint 302s the browser to its own login page.
        if (logoutMethod === 'post') {
          // Full-page POST via a throwaway form; the browser follows the 302.
          const form = document.createElement('form')
          form.method = 'post'
          form.action = logoutUrl
          document.body.appendChild(form)
          form.submit()
        } else {
          window.location.href = logoutUrl
        }
        return
      }
      // No server-side redirect: call the endpoint via XHR to clear the
      // cookie, then hand the browser to the configured landing page
      // (default /login, which nginx routes to the customer login page).
      sessionStorage.setItem('tokreef_sso_logout', String(Date.now()))
      try { await fetch(logoutUrl, { method: logoutMethod === 'post' ? 'POST' : 'GET' }) } catch {}
      window.location.href = logoutReturnUrl
      return
    }
    // Local logout (admin/apikey sessions, or SSO without a logout endpoint):
    // full-page navigation so nginx can route /login to the customer login
    // page — a client-side navigate() never reaches nginx. Timestamped
    // suppress flag stops our own login page (when it does render) from
    // silently logging the user right back in via a still-valid SSO cookie.
    // Skip React state teardown: mounting LoginPage before the page unloads
    // would consume the flag prematurely.
    sessionStorage.setItem('tokreef_sso_logout', String(Date.now()))
    window.location.href = '/login'
  }

  // Not logged in
  if (restoring) return <Spin fullscreen />
  if (!role) {
    return (
      <Suspense fallback={<Spin size="large" style={{ display: 'block', margin: '100px auto' }} />}>
        <div style={{ position: 'fixed', top: 16, right: 24, zIndex: 1000 }}>
          <LanguageSwitch />
        </div>
        <Routes>
          <Route path="/login" element={<LoginPage onLogin={handleLogin} />} />
          <Route path="/auth/callback" element={<AuthCallbackPage />} />
          <Route path="/manual" element={<AboutPage isAdmin={false} />} />
          <Route path="/release-notes" element={<ReleaseNotesPage />} />
          <Route path="/models" element={<PublicModelsPage />} />
          <Route path="*" element={<Navigate to="/login" replace />} />
        </Routes>
      </Suspense>
    )
  }

  // User portal
  if (role === 'user') {
    return (
      <UserLayout user={userInfo} onLogout={handleLogout} showLogout={showLogout}>
        <ErrorBoundary>
          <Suspense fallback={<Spin size="large" style={{ display: 'block', margin: '100px auto' }} />}>
            <Routes>
              <Route path="/auth/callback" element={<AuthCallbackPage />} />
              <Route path="/portal" element={<UserDashboardPage />} />
              <Route path="/portal/team" element={<MyTeamPage />} />
              <Route path="/portal/models" element={<PublicModelsPage />} />
              <Route path="/portal/manual" element={<AboutPage isAdmin={false} />} />
              <Route path="/portal/release-notes" element={<ReleaseNotesPage />} />
              <Route path="*" element={<Navigate to="/portal" replace />} />
            </Routes>
          </Suspense>
        </ErrorBoundary>
      </UserLayout>
    )
  }

  // Admin layout — sidebar entries grouped by concern, group labels render as eyebrow captions
  const readOnly = admin?.role === 'auditor'
  const menuGroups = [
    {
      label: t('nav.groupOverview'),
      items: [{ key: '/', icon: <DashboardOutlined />, label: t('nav.dashboard') }],
    },
    {
      label: t('nav.groupGovern'),
      items: [
        { key: '/users', icon: <UserOutlined />, label: t('nav.users') },
        { key: '/models', icon: <ApiOutlined />, label: t('nav.models') },
        ...(!readOnly ? [{ key: '/org-quota', icon: <ApartmentOutlined />, label: t('nav.orgQuota') }] : []),
      ],
    },
    {
      label: t('nav.groupObserve'),
      items: [
        { key: '/usage', icon: <BarChartOutlined />, label: t('nav.usage') },
        { key: '/stats', icon: <LineChartOutlined />, label: t('nav.stats') },
        { key: '/request-logs', icon: <FileTextOutlined />, label: t('nav.requestLogs') },
        { key: '/audit', icon: <AuditOutlined />, label: t('nav.audit') },
      ],
    },
    {
      label: t('nav.groupSystem'),
      items: [
        ...(admin?.role === 'super_admin' ? [{ key: '/system-config', icon: <SettingOutlined />, label: t('nav.systemConfig') }] : []),
        ...(admin?.role === 'super_admin' ? [{ key: '/auditors', icon: <TeamOutlined />, label: t('auditors.title') }] : []),
        { key: '/manual', icon: <InfoCircleOutlined />, label: t('nav.about') },
        { key: '/release-notes', icon: <RocketOutlined />, label: t('nav.releaseNotes') },
      ],
    },
  ]
  const menuItems = menuGroups.map(g => ({ type: 'group' as const, label: g.label, children: g.items }))

  const selectedKey = '/' + (location.pathname.split('/')[1] || '')
  const currentGroup = menuGroups.find(g => g.items.some(i => i.key === selectedKey))
  const currentItem = currentGroup?.items.find(i => i.key === selectedKey)

  const dropdownItems = [
    { key: 'password', label: t('systemConfig.changePassword'), onClick: () => navigate('/password') },
    {
      key: 'logout',
      icon: <LogoutOutlined />,
      label: t('header.logout'),
      onClick: handleLogout,
    },
  ]

  return (
    <Layout style={{ minHeight: '100vh' }}>
      <Sider
        width={220}
        collapsible
        collapsed={collapsed}
        onCollapse={setCollapsed}
        breakpoint="lg"
        trigger={null}
        style={{
          background: 'var(--tokreef-chrome)',
          borderRight: '1px solid var(--tokreef-card-border)',
        }}
      >
        <div style={{
          height: 64,
          display: 'flex',
          alignItems: 'center',
          justifyContent: collapsed ? 'center' : 'flex-start',
          borderBottom: '1px solid var(--tokreef-card-border)',
          padding: collapsed ? 0 : '0 20px',
        }}>
          <BrandMark collapsed={collapsed} />
        </div>
        <Menu
          mode="inline"
          selectedKeys={[selectedKey]}
          items={menuItems}
          onClick={({ key }) => navigate(key)}
          style={{ background: 'transparent', borderRight: 0 }}
        />
      </Sider>
      <Layout>
        <Header style={{
          padding: '0 24px',
          background: 'var(--tokreef-chrome)',
          display: 'flex',
          justifyContent: 'space-between',
          alignItems: 'center',
          borderBottom: '1px solid var(--tokreef-card-border)',
          height: 64,
          lineHeight: '64px',
        }}>
          <Space size={10} align="center">
            <span
              onClick={() => setCollapsed(!collapsed)}
              style={{
                cursor: 'pointer',
                color: 'var(--tokreef-ink-2)',
                fontSize: 14,
                display: 'inline-flex',
                alignItems: 'center',
                padding: 6,
                borderRadius: 6,
                marginLeft: -6,
              }}
              className="tokreef-collapse-btn"
            >
              {collapsed ? <MenuUnfoldOutlined /> : <MenuFoldOutlined />}
            </span>
            {currentGroup && <span className="tokreef-eyebrow">{currentGroup.label}</span>}
            {currentGroup && <span style={{ color: 'var(--tokreef-ink-3)', fontSize: 12 }}>›</span>}
            <span style={{ fontSize: 13, fontWeight: 500, color: 'var(--tokreef-ink)' }}>
              {currentItem?.label || ''}
            </span>
          </Space>
          <Space size={16} align="center">
            <LanguageSwitch />
            <Dropdown menu={{ items: dropdownItems }} placement="bottomRight">
              <Space style={{ cursor: 'pointer' }} size={8}>
                <Avatar size={32} icon={<UserOutlined />} style={{ backgroundColor: 'var(--tokreef-primary)' }} />
                <Text style={{ color: 'rgba(0,0,0,0.85)' }}>
                  {admin?.display_name || admin?.username || 'Admin'}
                </Text>
              </Space>
            </Dropdown>
          </Space>
        </Header>
        <Content style={{ margin: 24 }}>
          <ErrorBoundary>
            <Suspense fallback={<Spin size="large" style={{ display: 'block', margin: '100px auto' }} />}>
              <Routes>
                <Route path="/auth/callback" element={<AuthCallbackPage />} />
              <Route path="/" element={<DashboardPage />} />
                <Route path="/users" element={<UserListPage />} />
                <Route path="/users/import" element={readOnly ? <Navigate to="/" replace /> : <UserImportPage />} />
                <Route path="/users/:id" element={<UserDetailPage />} />
                <Route path="/models" element={<ModelListPage />} />
                <Route path="/org-quota" element={readOnly ? <Navigate to="/" replace /> : <OrgQuotaPage />} />
                <Route path="/usage" element={<UsagePage />} />
                <Route path="/stats" element={<StatsPage />} />
                <Route path="/request-logs" element={<RequestLogsPage />} />
                <Route path="/password" element={<PasswordPage />} />
                <Route path="/auditors" element={admin?.role === 'super_admin' ? <AuditorsPage /> : <Navigate to="/" replace />} />
                <Route path="/audit" element={<AuditLogPage />} />
                <Route path="/system-config" element={admin?.role !== 'super_admin' ? <Navigate to="/" replace /> : <SystemConfigPage />} />
                <Route path="/manual" element={<AboutPage isAdmin={true} />} />
                <Route path="/release-notes" element={<ReleaseNotesPage />} />
                <Route path="*" element={<Navigate to="/" replace />} />
              </Routes>
            </Suspense>
          </ErrorBoundary>
        </Content>
      </Layout>
    </Layout>
  )
}

export default App

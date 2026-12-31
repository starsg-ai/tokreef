import React, { useState, useEffect } from 'react'
import { Layout, Menu, Typography, Space, Avatar, Dropdown } from 'antd'
import { BarChartOutlined, UserOutlined, LogoutOutlined, BookOutlined, ApiOutlined, RocketOutlined, TeamOutlined, MenuFoldOutlined, MenuUnfoldOutlined } from '@ant-design/icons'
import { useNavigate, useLocation } from 'react-router-dom'
import { useTranslation } from 'react-i18next'
import BrandMark from '../components/BrandMark'
import LanguageSwitch from '../components/LanguageSwitch'
import { managerApi } from '../api'

const { Header, Sider, Content } = Layout
const { Text } = Typography

interface Props {
  user: any
  onLogout: () => void
  showLogout?: boolean
  children: React.ReactNode
}

const UserLayout: React.FC<Props> = ({ user, onLogout, showLogout = true, children }) => {
  const [collapsed, setCollapsed] = useState(false)
  const navigate = useNavigate()
  const location = useLocation()
  const { t } = useTranslation()
  // Show My Team only to department managers.
  const [isManager, setIsManager] = useState(false)
  useEffect(() => {
    managerApi.myNodes()
      .then(({ data }) => setIsManager((data.nodes || []).length > 0))
      .catch(() => setIsManager(false))
  }, [])

  const menuGroups = [
    {
      label: t('nav.groupUsage'),
      items: [
        { key: '/portal', icon: <BarChartOutlined />, label: t('portal.myUsage') },
        ...(isManager ? [{ key: '/portal/team', icon: <TeamOutlined />, label: t('portal.myTeam') }] : []),
        { key: '/portal/models', icon: <ApiOutlined />, label: t('portal.availableModels') },
      ],
    },
    {
      label: t('nav.groupHelp'),
      items: [
        { key: '/portal/manual', icon: <BookOutlined />, label: t('nav.about') },
        { key: '/portal/release-notes', icon: <RocketOutlined />, label: t('nav.releaseNotes') },
      ],
    },
  ]
  const menuItems = menuGroups.map(g => ({ type: 'group' as const, label: g.label, children: g.items }))

  const selectedKey = location.pathname
  const currentGroup = menuGroups.find(g => g.items.some(i => i.key === selectedKey))
  const currentItem = currentGroup?.items.find(i => i.key === selectedKey)

  const dropdownItems = [
    {
      key: 'logout',
      icon: <LogoutOutlined />,
      label: t('portal.logout'),
      onClick: onLogout,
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
        style={{ background: 'var(--tokreef-chrome)', borderRight: '1px solid var(--tokreef-card-border)' }}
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
            {showLogout ? (
              <Dropdown menu={{ items: dropdownItems }} placement="bottomRight">
                <Space style={{ cursor: 'pointer' }} size={8}>
                  <Avatar size={32} icon={<UserOutlined />} style={{ backgroundColor: 'var(--tokreef-primary)' }} />
                  <Text style={{ color: 'rgba(0,0,0,0.85)' }}>
                    {user?.name || user?.employee_id || 'User'}
                  </Text>
                </Space>
              </Dropdown>
            ) : (
              <Space size={8}>
                <Avatar size={32} icon={<UserOutlined />} style={{ backgroundColor: 'var(--tokreef-primary)' }} />
                <Text style={{ color: 'rgba(0,0,0,0.85)' }}>
                  {user?.name || user?.employee_id || 'User'}
                </Text>
              </Space>
            )}
          </Space>
        </Header>
        <Content style={{ margin: 24 }}>
          {children}
        </Content>
      </Layout>
    </Layout>
  )
}

export default UserLayout

import React, { useState, useEffect } from 'react'
import { Form, Input, Button, message, Spin, Divider } from 'antd'
import { UserOutlined, LockOutlined, KeyOutlined, SafetyCertificateOutlined, BookOutlined, ApiOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { Link } from 'react-router-dom'
import { authApi, ssoApi, userAuthApi } from '../api'
import BrandMark from '../components/BrandMark'
import { DEFAULT_TITLE, useSiteTitle } from '../hooks/useBrandingTheme'
import { defaultLogo, useBrandingLogo } from '../hooks/useBrandingLogo'

interface Props {
  onLogin: (csrf: string, info: any, role: 'admin' | 'user') => void
}

const LoginPage: React.FC<Props> = ({ onLogin }) => {
  const [loading, setLoading] = useState(false)
  const [ssoConfig, setSsoConfig] = useState<{ enabled: boolean; login_url?: string; exchange_enabled?: boolean } | null>(null)
  const [ssoChecking, setSsoChecking] = useState(true)
  const [mode, setMode] = useState<'sso' | 'apikey' | 'admin'>('apikey')
  const { t } = useTranslation()
  const brandingLogo = useBrandingLogo()
  const title = useSiteTitle()

  // Fetch SSO config on mount
  useEffect(() => {
    // One-shot flag set by logout: skip silent SSO login this once, or the
    // still-valid SSO cookie would immediately log the user back in. Only
    // honored briefly — a stale flag (e.g. logout landed on the customer
    // login page and never consumed it) must not suppress a later real login.
    const flag = sessionStorage.getItem('tokreef_sso_logout')
    sessionStorage.removeItem('tokreef_sso_logout')
    const suppressSilent = !!flag && Date.now() - Number(flag) < 5000
    ssoApi.config()
      .then(res => {
        const cfg = res.data
        setSsoConfig(cfg)
        const finishLogin = (loginRes: any) => {
          localStorage.setItem('tokreef_login_method', 'sso')
          onLogin(loginRes.data.csrf, loginRes.data.user, 'user')
          message.success(t('login.loginSuccess'))
        }
        // Silent login via customer SSO cookie (same-origin, auto-attached)
        const tryWebLogin = (): Promise<void> =>
          cfg.exchange_enabled
            ? ssoApi.webLogin().then(finishLogin)
            : Promise.reject()
        // [sso].enabled is the master switch for web SSO login (panel + silent
        // attempts); sso_exchange alone is a backend mechanism and must not
        // change the login page.
        if (cfg.enabled) {
          setMode('sso')
          if (suppressSilent) {
            setSsoChecking(false)
            return
          }
          // Try auto SSO login (gateway should have injected header), fall back to cookie exchange
          ssoApi.login().then(finishLogin).catch(() => tryWebLogin())
            .catch(() => {
              // Silent SSO login failed, show options
              setSsoChecking(false)
            })
        } else {
          setMode('apikey')
          setSsoChecking(false)
        }
      })
      .catch(() => {
        setSsoChecking(false)
      })
  }, [])

  const mapLoginError = (msg: string): string => {
    if (msg.includes('Too many requests')) return t('security.limited')
    if (msg.includes('Invalid credentials')) return t('login.invalidCredentials')
    if (msg.includes('Account is disabled')) return t('login.accountDisabled')
    if (msg.includes('Invalid employee ID or API key')) return t('login.invalidEmployeeOrKey')
    if (msg.includes('has been deactivated')) return t('login.accountDeactivated')
    if (msg.includes('has been revoked')) return t('login.apiKeyRevoked')
    return t('login.loginFailed')
  }

  const handleAdminLogin = async (values: { username: string; password: string }) => {
    setLoading(true)
    try {
      const res = await authApi.login(values)
      localStorage.setItem('tokreef_login_method', 'admin')
      onLogin(res.data.csrf, res.data.admin, 'admin')
      message.success(t('login.loginSuccess'))
    } catch (err: any) {
      message.error(mapLoginError(err.response?.data?.error?.message || ''))
    } finally {
      setLoading(false)
    }
  }

  const handleApiKeyLogin = async (values: { employee_id: string; api_key: string }) => {
    setLoading(true)
    try {
      const res = await userAuthApi.login(values)
      localStorage.setItem('tokreef_login_method', 'apikey')
      onLogin(res.data.csrf, res.data.user, 'user')
      message.success(t('login.loginSuccess'))
    } catch (err: any) {
      message.error(mapLoginError(err.response?.data?.error?.message || ''))
    } finally {
      setLoading(false)
    }
  }

  const ssoAvailable = !!ssoConfig?.enabled

  if (ssoChecking) {
    return (
      <div style={{
        display: 'flex',
        minHeight: '100vh',
        alignItems: 'center',
        justifyContent: 'center',
        background: '#f5f5f5',
      }}>
        <Spin size="large" tip={t('login.ssoLoggingIn')} />
      </div>
    )
  }

  return (
    <div
      style={{
        display: 'flex',
        minHeight: '100vh',
        background: '#f5f5f5',
        overflow: 'hidden',
        position: 'relative',
      }}
    >
      {/* Left side - Branding (hidden on mobile) */}
      <div
        className="login-branding"
        style={{
          flex: 1,
          display: 'flex',
          flexDirection: 'column',
          justifyContent: 'center',
          alignItems: 'center',
          padding: '48px',
          position: 'relative',
          background: 'linear-gradient(135deg, color-mix(in srgb, var(--tokreef-primary), white 94%) 0%, color-mix(in srgb, var(--tokreef-primary), white 90%) 50%, color-mix(in srgb, var(--tokreef-primary), white 84%) 100%)',
        }}
      >
        <div
          style={{
            position: 'absolute',
            top: '15%',
            left: '20%',
            width: 200,
            height: 200,
            borderRadius: '50%',
            background: 'radial-gradient(circle, rgba(var(--tokreef-primary-rgb),0.15) 0%, transparent 70%)',
            filter: 'blur(40px)',
            animation: 'float 6s ease-in-out infinite',
          }}
        />
        <div
          style={{
            position: 'absolute',
            bottom: '20%',
            right: '15%',
            width: 160,
            height: 160,
            borderRadius: '50%',
            background: 'radial-gradient(circle, rgba(var(--tokreef-primary-rgb),0.15) 0%, transparent 70%)',
            filter: 'blur(40px)',
            animation: 'float 8s ease-in-out infinite reverse',
          }}
        />

        <img
          src={brandingLogo}
          alt={title}
          style={{ width: brandingLogo === defaultLogo ? 108 : 220, borderRadius: 16, marginBottom: 24 }}
        />

        <div style={{ textAlign: 'center', position: 'relative', zIndex: 1 }}>
          {(brandingLogo === defaultLogo || title !== DEFAULT_TITLE) && (
            <h1 style={{ fontSize: 44, fontWeight: 650, letterSpacing: '-0.04em', margin: '0 0 12px', overflowWrap: 'anywhere' }}>{title}</h1>
          )}
          <p style={{ fontSize: 24, color: 'var(--tokreef-primary)', margin: 0, fontWeight: 500 }}>
            {t('login.subtitle')}
          </p>
          <p style={{ fontSize: 16, color: 'rgba(0,0,0,0.45)', margin: '12px 0 0 0', maxWidth: 420, lineHeight: 1.6 }}>
            {t('login.description')}
          </p>
        </div>
      </div>

      {/* Right side - Login form */}
      <div
        className="login-form"
        style={{
          width: 480,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'center',
          padding: '48px',
          background: '#ffffff',
          borderLeft: '1px solid #e8e8e8',
        }}
      >
        <div style={{ width: '100%', maxWidth: 360 }}>
          <div className="login-mobile-brand"><BrandMark /></div>
          {/* SSO Login */}
          {mode === 'sso' && ssoAvailable && (
            <>
              <h2 style={{ fontSize: 28, fontWeight: 600, color: 'rgba(0,0,0,0.85)', textAlign: 'center', marginTop: 0, marginBottom: 36 }}>
                {t('login.ssoLogin')}
              </h2>

              {ssoConfig.login_url ? (
                <Button
                  type="primary"
                  block
                  size="large"
                  icon={<SafetyCertificateOutlined />}
                  style={{
                    height: 48,
                    background: 'linear-gradient(135deg, var(--tokreef-primary), color-mix(in srgb, var(--tokreef-primary), white 12%))',
                    border: 'none',
                    borderRadius: 8,
                    fontSize: 16,
                    fontWeight: 600,
                  }}
                  onClick={() => { window.location.href = ssoConfig.login_url! }}
                >
                  {t('login.ssoRedirect')}
                </Button>
              ) : (
                <div style={{ textAlign: 'center', color: 'rgba(0,0,0,0.45)', fontSize: 14, padding: '24px 0' }}>
                  {t('login.ssoNotAvailable')}
                </div>
              )}

              <Divider style={{ color: 'rgba(0,0,0,0.25)', fontSize: 12 }}>or</Divider>

              <div style={{ display: 'flex', justifyContent: 'center', gap: 24 }}>
                <Button type="link" onClick={() => setMode('apikey')} style={{ color: 'var(--tokreef-primary)', padding: 0 }}>
                  {t('login.apiKeyLogin')}
                </Button>
                <Button type="link" onClick={() => setMode('admin')} style={{ color: 'rgba(0,0,0,0.45)', padding: 0 }}>
                  {t('login.adminLogin')}
                </Button>
              </div>
            </>
          )}

          {/* API Key Login */}
          {mode === 'apikey' && (
            <>
              <h2 style={{ fontSize: 28, fontWeight: 600, color: 'rgba(0,0,0,0.85)', textAlign: 'center', marginTop: 0, marginBottom: 36 }}>
                {t('login.apiKeyLogin')}
              </h2>

              <Form onFinish={handleApiKeyLogin} size="large" layout="vertical">
                <Form.Item
                  name="employee_id"
                  rules={[{ required: true, message: t('login.employeeIdRequired') }]}
                >
                  <Input
                    prefix={<UserOutlined style={{ color: 'rgba(0,0,0,0.25)' }} />}
                    placeholder={t('login.employeeIdPlaceholder')}
                    style={{ height: 48, borderRadius: 8 }}
                  />
                </Form.Item>

                <Form.Item
                  name="api_key"
                  rules={[{ required: true, message: t('login.apiKeyRequired') }]}
                >
                  <Input.Password
                    prefix={<KeyOutlined style={{ color: 'rgba(0,0,0,0.25)' }} />}
                    placeholder={t('login.apiKeyPlaceholder')}
                    style={{ height: 48, borderRadius: 8 }}
                  />
                </Form.Item>

                <Form.Item style={{ marginBottom: 0, marginTop: 8 }}>
                  <Button
                    htmlType="submit"
                    loading={loading}
                    block
                    style={{
                      height: 48,
                      background: 'linear-gradient(135deg, var(--tokreef-primary), color-mix(in srgb, var(--tokreef-primary), white 12%))',
                      color: '#ffffff',
                      border: 'none',
                      borderRadius: 8,
                      fontSize: 16,
                      fontWeight: 600,
                    }}
                  >
                    {t('login.loginButton')}
                  </Button>
                </Form.Item>
              </Form>

              <div style={{ display: 'flex', justifyContent: 'center', gap: 24, marginTop: 16 }}>
                {ssoAvailable && (
                  <Button type="link" onClick={() => setMode('sso')} style={{ color: 'var(--tokreef-primary)', padding: 0 }}>
                    {t('login.ssoLogin')}
                  </Button>
                )}
                <Button type="link" onClick={() => setMode('admin')} style={{ color: 'rgba(0,0,0,0.45)', padding: 0 }}>
                  {t('login.adminLogin')}
                </Button>
              </div>
            </>
          )}

          {/* Admin Login */}
          {mode === 'admin' && (
            <>
              <h2 style={{ fontSize: 28, fontWeight: 600, color: 'rgba(0,0,0,0.85)', textAlign: 'center', marginTop: 0, marginBottom: 36 }}>
                {t('login.adminLogin')}
              </h2>

              <Form onFinish={handleAdminLogin} size="large" layout="vertical">
                <Form.Item
                  name="username"
                  rules={[{ required: true, message: t('login.usernameRequired') }]}
                >
                  <Input
                    prefix={<UserOutlined style={{ color: 'rgba(0,0,0,0.25)' }} />}
                    placeholder={t('login.usernamePlaceholder')}
                    style={{ height: 48, borderRadius: 8 }}
                  />
                </Form.Item>

                <Form.Item
                  name="password"
                  rules={[{ required: true, message: t('login.passwordRequired') }]}
                >
                  <Input.Password
                    prefix={<LockOutlined style={{ color: 'rgba(0,0,0,0.25)' }} />}
                    placeholder={t('login.passwordPlaceholder')}
                    style={{ height: 48, borderRadius: 8 }}
                  />
                </Form.Item>

                <Form.Item style={{ marginBottom: 0, marginTop: 8 }}>
                  <Button
                    htmlType="submit"
                    loading={loading}
                    block
                    style={{
                      height: 48,
                      background: 'linear-gradient(135deg, var(--tokreef-primary), color-mix(in srgb, var(--tokreef-primary), white 12%))',
                      color: '#ffffff',
                      border: 'none',
                      borderRadius: 8,
                      fontSize: 16,
                      fontWeight: 600,
                    }}
                  >
                    {t('login.loginButton')}
                  </Button>
                </Form.Item>
              </Form>

              <div style={{ display: 'flex', justifyContent: 'center', gap: 24, marginTop: 16 }}>
                {ssoAvailable && (
                  <Button type="link" onClick={() => setMode('sso')} style={{ color: 'var(--tokreef-primary)', padding: 0 }}>
                    {t('login.ssoLogin')}
                  </Button>
                )}
                <Button type="link" onClick={() => setMode('apikey')} style={{ color: 'var(--tokreef-primary)', padding: 0 }}>
                  {t('login.apiKeyLogin')}
                </Button>
              </div>
            </>
          )}

          {/* User Manual link */}
          <div style={{ textAlign: 'center', marginTop: 32, paddingTop: 16, borderTop: '1px solid #f0f0f0', display: 'flex', justifyContent: 'center', gap: 24 }}>
            <Link
              to="/models"
              style={{ color: 'rgba(0,0,0,0.45)', fontSize: 13, display: 'inline-flex', alignItems: 'center', gap: 4 }}
            >
              <ApiOutlined />
              {t('publicModels.viewModels')}
            </Link>
            <Link
              to="/manual"
              style={{ color: 'rgba(0,0,0,0.45)', fontSize: 13, display: 'inline-flex', alignItems: 'center', gap: 4 }}
            >
              <BookOutlined />
              {t('about.viewManual')}
            </Link>
          </div>
        </div>
      </div>

      <style>{`
        @keyframes float {
          0%, 100% { transform: translateY(0px); }
          50% { transform: translateY(-20px); }
        }
      `}</style>
    </div>
  )
}

export default LoginPage

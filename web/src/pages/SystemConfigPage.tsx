import ReviewSettings from '../components/ReviewSettings'
import React, { useEffect, useRef, useState } from 'react'
import { Card, Form, Input, InputNumber, Button, message, Typography, Spin, Tabs, Switch, Select, Alert, Descriptions, Modal, Space, Tag, Upload, ColorPicker } from 'antd'
import { ExclamationCircleOutlined, CheckCircleOutlined, CloseCircleOutlined, UploadOutlined, DeleteOutlined } from '@ant-design/icons'
import { useTranslation } from 'react-i18next'
import { systemConfigApi, quotaApi, brandingApi } from '../api'
import { microcentsToDollars, dollarsToMicrocents, currencySymbol, usdToDisplayDollars, displayToUsdDollars } from '../utils'
import { invalidateBrandingLogo, defaultLogo } from '../hooks/useBrandingLogo'
import { applyPrimary, usePrimary, applySiteTitle, applyFavicon, DEFAULT_TITLE } from '../hooks/useBrandingTheme'
import { DEFAULT_PRIMARY } from '../theme'
import { useFormDirty } from '../hooks/useFormDirty'

const { Title } = Typography

// How long the "secret rotated, log in again" toast stays up before the
// forced redirect. The toast dies with the page, so the two must match.
const REDIRECT_DELAY_MS = 2500

// Keep saved credentials out of editable values. Only send the API's mask to retain a secret.
const SECRET_MASK = '••••••••'
const credentialValue = (input: string | undefined, stored: string | undefined) =>
  input || (stored === SECRET_MASK ? SECRET_MASK : '')

/** One branding setting: left title + description, right control. Stacks on narrow screens. */
const SettingRow: React.FC<{
  title: React.ReactNode
  desc: React.ReactNode
  last?: boolean
  children: React.ReactNode
}> = ({ title, desc, last, children }) => (
  <div
    style={{
      display: 'flex',
      flexWrap: 'wrap',
      alignItems: 'flex-start',
      gap: '12px 32px',
      padding: '20px 0',
      borderBottom: last ? undefined : '1px solid rgba(5,5,5,0.06)',
    }}
  >
    <div style={{ flex: '0 0 240px', minWidth: 200 }}>
      {/* 32px line height matches the controls' first line so title and controls share a baseline */}
      <div style={{ fontWeight: 600, lineHeight: '32px' }}>{title}</div>
      <div style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, marginTop: 2, lineHeight: 1.7 }}>{desc}</div>
    </div>
    <div style={{ flex: '1 1 300px', display: 'flex', alignItems: 'flex-start' }}>{children}</div>
  </div>
)

/** Neutral framed container so transparent/white images stay visible. */
const previewBoxStyle: React.CSSProperties = {
  display: 'inline-flex',
  alignItems: 'center',
  justifyContent: 'center',
  minWidth: 64,
  height: 64,
  padding: '8px 12px',
  background: '#fafafa',
  border: '1px solid rgba(5,5,5,0.06)',
  borderRadius: 8,
}

const SystemConfigPage: React.FC = () => {
  const { t } = useTranslation()
  const [loading, setLoading] = useState(true)
  const [config, setConfig] = useState<any>(null)
  const [restartRequired, setRestartRequired] = useState(false)
  const [upstreamForm] = Form.useForm()
  const currentUrl = Form.useWatch('base_url', upstreamForm)
  const upstreamChanged = (currentUrl || '').replace(/\/+$/, '') !== (config?.upstream.base_url || '').replace(/\/+$/, '')
  const canReuseKey = !upstreamChanged && config?.upstream.api_key === SECRET_MASK
  const [securityForm] = Form.useForm()
  const [authForm] = Form.useForm()
  const [ssoForm] = Form.useForm()
  // logout_return_url is only meaningful when the customer endpoint does NOT
  // redirect by itself — hide it otherwise.
  const ssoLogoutRedirect = Form.useWatch('logout_redirect', ssoForm)
  const [ssoExchangeForm] = Form.useForm()
  const [obsForm] = Form.useForm()
  const [storageForm] = Form.useForm()
  const [quotaForm] = Form.useForm()
  const [passwordForm] = Form.useForm()
  const upstreamDirty = useFormDirty(upstreamForm)
  const securityDirty = useFormDirty(securityForm)
  const authDirty = useFormDirty(authForm)
  const ssoDirty = useFormDirty(ssoForm)
  const ssoExchangeDirty = useFormDirty(ssoExchangeForm)
  const obsDirty = useFormDirty(obsForm)
  const storageDirty = useFormDirty(storageForm)
  const quotaDirty = useFormDirty(quotaForm)
  const passwordDirty = useFormDirty(passwordForm)
  // Watch at top level (unconditional) — must not be called inside the
  // quotaLoading ? <Spin/> : (...) branch, or hook count varies across renders.
  const quotaDisplayCurrency = Form.useWatch('display_currency', quotaForm)
  // Currency the limit input is currently expressed in. Tracked in a ref because
  // rc-field-form updates the store BEFORE the Select onChange fires, so
  // getFieldValue can't tell us the pre-switch currency.
  const limitCurrencyRef = useRef('USD')
  const [quotaLoading, setQuotaLoading] = useState(true)
  const [testingUpstream, setTestingUpstream] = useState(false)
  const [upstreamTest, setUpstreamTest] = useState<'pending' | 'verified' | 'unverified'>('pending')
  const canSaveUpstream = upstreamDirty.dirty && !testingUpstream && upstreamTest !== 'pending'
  const [logoPreview, setLogoPreview] = useState<string | null>(null)
  const [logoLoading, setLogoLoading] = useState(true)
  const appliedPrimary = usePrimary()
  const [themeColor, setThemeColor] = useState(appliedPrimary)
  const [themeSaving, setThemeSaving] = useState(false)
  const [siteTitle, setSiteTitle] = useState('')
  const [savedTitle, setSavedTitle] = useState('')
  const [titleSaving, setTitleSaving] = useState(false)
  const [faviconPreview, setFaviconPreview] = useState<string | null>(null)
  const [faviconLoading, setFaviconLoading] = useState(true)

  useEffect(() => {
    loadConfig()
    loadQuota()
    loadLogo()
    loadFavicon()
    loadSiteTitle()
    passwordDirty.takeSnapshot()
  }, [])

  const loadLogo = () => {
    setLogoLoading(true)
    fetch('/branding/logo', { method: 'HEAD' })
      .then(r => {
        setLogoPreview(r.ok ? `/branding/logo?v=${Date.now()}` : null)
      })
      .catch(() => setLogoPreview(null))
      .finally(() => setLogoLoading(false))
  }

  const loadFavicon = () => {
    setFaviconLoading(true)
    fetch('/branding/favicon', { method: 'HEAD' })
      .then(r => {
        setFaviconPreview(r.ok ? `/branding/favicon?v=${Date.now()}` : null)
      })
      .catch(() => setFaviconPreview(null))
      .finally(() => setFaviconLoading(false))
  }

  const loadSiteTitle = () => {
    fetch('/branding/theme')
      .then(r => (r.ok ? r.json() : null))
      .then(d => {
        setSiteTitle(d?.siteTitle || '')
        setSavedTitle(d?.siteTitle || '')
      })
      .catch(() => {})
  }

  const loadConfig = async () => {
    try {
      const res = await systemConfigApi.get()
      const cfg = res.data.config
      setConfig(cfg)
      setRestartRequired(!!res.data.restart_required)
      upstreamForm.setFieldsValue({ ...cfg.upstream, api_key: '' })
      securityForm.setFieldsValue({ ...cfg.security, review: cfg.review })
      authForm.setFieldsValue({ ...cfg.auth, jwt_secret: '' })
      ssoForm.setFieldsValue(cfg.sso)
      ssoExchangeForm.setFieldsValue(cfg.sso_exchange)
      obsForm.setFieldsValue({
        request_logging_enabled: cfg.observability.request_logging_enabled,
        debug_mode: cfg.observability.debug_mode,
        first_message_max_chars: cfg.observability.first_message_max_chars,
        error_detail_max_chars: cfg.observability.error_detail_max_chars,
        logging_level: cfg.observability.logging.level,
        logging_format: cfg.observability.logging.format,
        logging_retention_days: cfg.observability.logging.retention_days,
      })
      storageForm.setFieldsValue({
        request_logs_days: cfg.storage.retention.request_logs_days,
        audit_log_days: cfg.storage.retention.audit_log_days,
        cleanup_hour: cfg.storage.retention.cleanup_hour,
      })
      upstreamDirty.takeSnapshot()
      securityDirty.takeSnapshot()
      authDirty.takeSnapshot()
      ssoDirty.takeSnapshot()
      ssoExchangeDirty.takeSnapshot()
      obsDirty.takeSnapshot()
      storageDirty.takeSnapshot()
      localStorage.setItem('tokreef_config_reviewed', 'true')
    } catch {
    } finally {
      setLoading(false)
    }
  }

  const loadQuota = async () => {
    try {
      const res = await quotaApi.getGlobal()
      const d = res.data
      const cur = d.display_currency ?? 'USD'
      const rate = d.usd_to_cny_rate ?? 7.0
      quotaForm.setFieldsValue({
        display_currency: cur,
        // limit stored in USD; show in the display currency
        default_monthly_microcents: usdToDisplayDollars(microcentsToDollars(d.default_monthly_microcents), cur, rate),
        reset_day_of_month: d.reset_day_of_month,
        usd_to_cny_rate: rate,
      })
      limitCurrencyRef.current = cur
      quotaDirty.takeSnapshot()
    } catch {} finally { setQuotaLoading(false) }
  }

  const handleSave = async (section: string, values: any) => {
    try {
      let payload: Record<string, any> = {}
      if (section === 'upstream') {
        payload = { upstream: { ...values, api_key: credentialValue(values.api_key, config.upstream.api_key) } }
      } else if (section === 'security') {
        payload = { security: { anti_distillation_enabled: values.anti_distillation_enabled }, review: values.review }
      } else if (section === 'auth') {
        payload = { auth: { ...values, jwt_secret: credentialValue(values.jwt_secret, config.auth.jwt_secret) } }
      } else if (section === 'sso') {
        payload = { sso: values }
      } else if (section === 'sso_exchange') {
        payload = { sso_exchange: values }
      } else if (section === 'observability') {
        payload = {
          observability: {
            request_logging_enabled: values.request_logging_enabled,
            debug_mode: values.debug_mode,
            first_message_max_chars: values.first_message_max_chars,
            error_detail_max_chars: values.error_detail_max_chars,
            logging: {
              dir: config.observability.logging.dir,
              level: values.logging_level,
              format: values.logging_format,
              retention_days: values.logging_retention_days,
            },
          },
        }
      } else if (section === 'storage') {
        payload = {
          storage: {
            retention: {
              request_logs_days: values.request_logs_days,
              audit_log_days: values.audit_log_days,
              cleanup_hour: values.cleanup_hour,
            },
          },
        }
      }
      const res = await systemConfigApi.update(payload)
      if (section === 'security') {
        setConfig(res.data.config)
        securityForm.setFieldValue('review', res.data.config.review)
      }
      if (section === 'upstream') {
        upstreamForm.setFieldValue('api_key', '')
        setConfig(res.data.config)
      } else if (section === 'auth') {
        authForm.setFieldValue('jwt_secret', '')
        setConfig(res.data.config)
      }
      // Server-derived, so reverting a log level clears the banner too.
      setRestartRequired(!!res.data.restart_required)
      if (res.data.restart_required) {
        message.success(t('systemConfig.saveSuccess'))
      } else {
        message.success(t('systemConfig.saveSuccessNoRestart'))
      }
      // Rotating jwt_secret takes effect immediately and invalidates this session.
      if (res.data.jwt_secret_rotated) {
        message.warning(t('systemConfig.jwtRotatedRelogin'), REDIRECT_DELAY_MS / 1000)
        setTimeout(() => {
          window.location.href = '/login'
        }, REDIRECT_DELAY_MS)
        return
      }
      if (section === 'upstream') upstreamDirty.takeSnapshot()
      else if (section === 'security') securityDirty.takeSnapshot()
      else if (section === 'auth') authDirty.takeSnapshot()
      else if (section === 'sso') ssoDirty.takeSnapshot()
      else if (section === 'sso_exchange') ssoExchangeDirty.takeSnapshot()
      else if (section === 'observability') obsDirty.takeSnapshot()
      else if (section === 'storage') storageDirty.takeSnapshot()
    } catch (err: any) {
      message.error(err.response?.data?.error?.message || t('common.failed'))
    }
  }

  const handleChangePassword = async (values: any) => {
    try {
      await systemConfigApi.changePassword({
        old_password: values.old_password,
        new_password: values.new_password,
      })
      message.success(t('systemConfig.passwordChanged'))
      passwordForm.resetFields()
      passwordDirty.takeSnapshot()
    } catch (err: any) {
      const msg = err.response?.data?.error?.message || ''
      if (msg.includes('Old password is incorrect')) {
        message.error(t('systemConfig.oldPasswordIncorrect'))
      } else {
        message.error(msg || t('systemConfig.passwordChangeFailed'))
      }
    }
  }

  const handleQuotaSave = async (values: any) => {
    try {
      const cur = values.display_currency ?? 'USD'
      await quotaApi.updateGlobal({
        // input is in the display currency; store back as USD
        default_monthly_microcents: dollarsToMicrocents(displayToUsdDollars(values.default_monthly_microcents, cur, values.usd_to_cny_rate)),
        reset_day_of_month: values.reset_day_of_month,
        usd_to_cny_rate: values.usd_to_cny_rate,
        display_currency: cur,
      })
      message.success(t('billing.quotaUpdateSuccess'))
      quotaDirty.takeSnapshot()
    } catch (err: any) {
      message.error(err.response?.data?.error?.message || t('common.failed'))
    }
  }

  const handleTestUpstream = async () => {
    setTestingUpstream(true)
    setUpstreamTest('pending')
    try {
      const values = await upstreamForm.validateFields(['base_url', 'api_key'])
      const res = await systemConfigApi.testUpstream({
        base_url: values.base_url,
        api_key: credentialValue(values.api_key, config.upstream.api_key),
      })
      // Edits made while the request was in flight still require a fresh test.
      if (values.base_url !== upstreamForm.getFieldValue('base_url') ||
          values.api_key !== upstreamForm.getFieldValue('api_key')) return
      if (res.data.ok) {
        setUpstreamTest('verified')
        Modal.success({
          title: t('systemConfig.testSuccess'),
          content: t('systemConfig.testSuccessDetail', { count: res.data.model_count ?? '-' }),
          icon: <CheckCircleOutlined />,
        })
      } else if ([404, 405, 501].includes(res.data.status)) {
        setUpstreamTest('unverified')
      } else {
        Modal.error({
          title: t('systemConfig.testFailed'),
          content: `HTTP ${res.data.status}: ${res.data.error}`,
          icon: <CloseCircleOutlined />,
        })
      }
    } catch (err: any) {
      if (err.errorFields) return
      Modal.error({
        title: t('systemConfig.testFailed'),
        content: err.response?.data?.error?.message || err.message || t('common.failed'),
        icon: <CloseCircleOutlined />,
      })
    } finally {
      setTestingUpstream(false)
    }
  }

  const handleRestart = () => {
    Modal.confirm({
      title: t('systemConfig.restartConfirmTitle'),
      icon: <ExclamationCircleOutlined />,
      content: t('systemConfig.restartConfirmContent'),
      okText: t('systemConfig.restartNow'),
      cancelText: t('common.cancel'),
      okButtonProps: { danger: true },
      onOk: async () => {
        try {
          await systemConfigApi.restart()
          message.success(t('systemConfig.restartingMessage'))
        } catch {
          message.error(t('common.failed'))
        }
      },
    })
  }

  const handleLogoUpload = async (file: File) => {
    try {
      await brandingApi.uploadLogo(file)
      message.success(t('systemConfig.logoUploadSuccess'))
      invalidateBrandingLogo()
      loadLogo()
    } catch {
      message.error(t('common.failed'))
    }
    return false
  }

  const handleLogoDelete = () => {
    Modal.confirm({
      title: t('systemConfig.logoDeleteConfirm'),
      icon: <ExclamationCircleOutlined />,
      okText: t('common.confirm'),
      cancelText: t('common.cancel'),
      onOk: async () => {
        try {
          await brandingApi.deleteLogo()
          message.success(t('systemConfig.logoDeleteSuccess'))
          invalidateBrandingLogo()
          setLogoPreview(null)
        } catch {
          message.error(t('common.failed'))
        }
      },
    })
  }

  const handleThemeSave = async () => {
    setThemeSaving(true)
    try {
      await brandingApi.setTheme({ colorPrimary: themeColor })
      applyPrimary(themeColor)
      message.success(t('systemConfig.colorSaveSuccess'))
    } catch {
      message.error(t('common.failed'))
    } finally {
      setThemeSaving(false)
    }
  }

  const handleThemeReset = async () => {
    try {
      await brandingApi.setTheme({ colorPrimary: DEFAULT_PRIMARY })
      applyPrimary(DEFAULT_PRIMARY)
      setThemeColor(DEFAULT_PRIMARY)
      message.success(t('systemConfig.colorResetSuccess'))
    } catch {
      message.error(t('common.failed'))
    }
  }

  const handleTitleSave = async () => {
    setTitleSaving(true)
    try {
      await brandingApi.setTheme({ siteTitle })
      applySiteTitle(siteTitle || DEFAULT_TITLE)
      setSavedTitle(siteTitle)
      message.success(t('systemConfig.titleSaveSuccess'))
    } catch {
      message.error(t('common.failed'))
    } finally {
      setTitleSaving(false)
    }
  }

  const handleFaviconUpload = async (file: File) => {
    try {
      await brandingApi.uploadFavicon(file)
      message.success(t('systemConfig.faviconUploadSuccess'))
      applyFavicon(`/branding/favicon?v=${Date.now()}`)
      loadFavicon()
    } catch {
      message.error(t('common.failed'))
    }
    return false
  }

  const handleFaviconDelete = () => {
    Modal.confirm({
      title: t('systemConfig.faviconDeleteConfirm'),
      icon: <ExclamationCircleOutlined />,
      okText: t('common.confirm'),
      cancelText: t('common.cancel'),
      onOk: async () => {
        try {
          await brandingApi.deleteFavicon()
          message.success(t('systemConfig.faviconDeleteSuccess'))
          applyFavicon('/favicon.png')
          setFaviconPreview(null)
        } catch {
          message.error(t('common.failed'))
        }
      },
    })
  }

  if (loading) return <Spin size="large" style={{ display: 'block', margin: '100px auto' }} />

  const items = [
    {
      key: 'upstream',
      label: t('systemConfig.upstreamTab'),
      children: (
        <Card>
          <Form
            form={upstreamForm}
            onFinish={(v) => canSaveUpstream && handleSave('upstream', v)}
            onValuesChange={(changed) => {
              if ('base_url' in changed) upstreamForm.setFieldValue('api_key', '')
              setUpstreamTest('pending')
              upstreamDirty.onValuesChange()
            }}
            layout="vertical"
            style={{ maxWidth: 500 }}
          >
            <Form.Item name="base_url" label={t('systemConfig.baseUrl')} rules={[{ required: true }]}>
              <Input />
            </Form.Item>
            <Form.Item
              name="api_key"
              label={t('systemConfig.apiKey')}
              rules={[{ required: !canReuseKey, whitespace: true, message: t('systemConfig.enterKey') }]}
            >
              <Input.Password autoComplete="new-password" placeholder={t(canReuseKey ? 'systemConfig.keepSecret' : 'systemConfig.enterKey')} />
            </Form.Item>
            <Form.Item name="timeout_secs" label={t('systemConfig.timeoutSecs')} rules={[{ required: true }]}>
              <InputNumber min={1} max={600} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item>
              <Space>
                <Button onClick={handleTestUpstream} loading={testingUpstream}>{t('systemConfig.testConnection')}</Button>
                <Button type="primary" htmlType="submit" disabled={!canSaveUpstream}>{t('common.save')}</Button>
              </Space>
              {upstreamTest === 'unverified' && (
                <Alert type="warning" showIcon style={{ marginTop: 12 }} message={t('systemConfig.unverified')}
                  description={t('systemConfig.unverifiedDetail')} />
              )}
              {upstreamTest === 'pending' && (
                <div style={{ marginTop: 8, color: 'rgba(0,0,0,0.45)', fontSize: 13 }}>{t('systemConfig.testBeforeSave')}</div>
              )}
            </Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'security',
      label: t('systemConfig.securityTab'),
      children: (
        <Card>
          <Form form={securityForm} layout="vertical" onFinish={v => handleSave('security', v)}
            onValuesChange={securityDirty.onValuesChange} style={{ maxWidth: 820 }}>
            <Form.Item name="anti_distillation_enabled" valuePropName="checked"
              label={t('models.guard')} extra={t('systemConfig.guardHint')}>
              <Switch />
            </Form.Item>
            <Form.Item name="review"><ReviewSettings defaults={config?.review_defaults} /></Form.Item>
            <Form.Item><Button type="primary" htmlType="submit" disabled={!securityDirty.dirty}>{t('common.save')}</Button></Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'auth',
      label: t('systemConfig.authTab'),
      children: (
        <Card>
          <Form form={authForm} onFinish={(v) => handleSave('auth', v)} onValuesChange={authDirty.onValuesChange} layout="vertical" style={{ maxWidth: 500 }}>
            <Form.Item name="jwt_secret" label={t('systemConfig.jwtSecret')} rules={[{ required: config?.auth.jwt_secret !== SECRET_MASK, whitespace: true }]}>
              <Input.Password autoComplete="new-password" placeholder={config?.auth.jwt_secret === SECRET_MASK ? t('systemConfig.keepSecret') : undefined} />
            </Form.Item>
            <Form.Item name="jwt_expire_hours" label={t('systemConfig.jwtExpireHours')} rules={[{ required: true }]}>
              <InputNumber min={1} max={8760} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item><Button type="primary" htmlType="submit" disabled={!authDirty.dirty}>{t('common.save')}</Button></Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'password',
      label: t('systemConfig.changePasswordTab'),
      children: (
        <Card>
          <Form form={passwordForm} onFinish={handleChangePassword} onValuesChange={passwordDirty.onValuesChange} layout="vertical" style={{ maxWidth: 500 }}>
            <Form.Item name="old_password" label={t('systemConfig.oldPassword')} rules={[{ required: true }]}>
              <Input.Password />
            </Form.Item>
            <Form.Item name="new_password" label={t('systemConfig.newPassword')} rules={[{ required: true, min: 8, message: t('systemConfig.passwordMinLength') }]}>
              <Input.Password />
            </Form.Item>
            <Form.Item
              name="confirm_password"
              label={t('systemConfig.confirmPassword')}
              dependencies={['new_password']}
              rules={[
                { required: true },
                ({ getFieldValue }) => ({
                  validator(_, value) {
                    if (!value || getFieldValue('new_password') === value) return Promise.resolve()
                    return Promise.reject(new Error(t('systemConfig.passwordMismatch')))
                  },
                }),
              ]}
            >
              <Input.Password />
            </Form.Item>
            <Form.Item><Button type="primary" htmlType="submit" disabled={!passwordDirty.dirty}>{t('systemConfig.changePassword')}</Button></Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'sso',
      label: t('systemConfig.ssoTab'),
      children: (
        <Card>
          <Form form={ssoForm} onFinish={(v) => handleSave('sso', v)} onValuesChange={ssoDirty.onValuesChange} layout="vertical" style={{ maxWidth: 500 }}>
            <Form.Item name="enabled" label={t('systemConfig.ssoEnabled')} valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item name="header_name" label={t('systemConfig.ssoHeaderName')} rules={[{ required: true }]}>
              <Input />
            </Form.Item>
            <Form.Item name="login_url" label={t('systemConfig.ssoLoginUrl')}>
              <Input />
            </Form.Item>
            <Form.Item name="logout_url" label={t('systemConfig.ssoLogoutUrl')}>
              <Input />
            </Form.Item>
            <Form.Item name="logout_method" label={t('systemConfig.ssoLogoutMethod')}>
              <Select options={[
                { value: 'get', label: 'GET' },
                { value: 'post', label: 'POST' },
              ]} />
            </Form.Item>
            <Form.Item name="logout_redirect" label={t('systemConfig.ssoLogoutRedirect')} tooltip={t('systemConfig.ssoLogoutRedirectTip')} valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item name="logout_return_url" label={t('systemConfig.ssoLogoutReturnUrl')} tooltip={t('systemConfig.ssoLogoutReturnUrlTip')} hidden={ssoLogoutRedirect !== false}>
              <Input placeholder="/login" />
            </Form.Item>
            <Form.Item name="logout_button" label={t('systemConfig.ssoLogoutButton')} valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item><Button type="primary" htmlType="submit" disabled={!ssoDirty.dirty}>{t('common.save')}</Button></Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'sso_exchange',
      label: t('systemConfig.ssoExchangeTab'),
      children: (
        <Card>
          <Alert type="info" showIcon message={t('about.opsSsoExchangeDesc')} style={{ marginBottom: 16 }} />
          <Form form={ssoExchangeForm} onFinish={(v) => handleSave('sso_exchange', v)} onValuesChange={ssoExchangeDirty.onValuesChange} layout="vertical" style={{ maxWidth: 500 }}>
            <Form.Item name="enabled" label={t('systemConfig.ssoExchangeEnabled')} valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item name="exchange_url" label={t('systemConfig.ssoExchangeUrl')}>
              <Input placeholder="https://customer-sso.example.com/userinfo" />
            </Form.Item>
            <Form.Item name="forward_headers" label={t('systemConfig.ssoExchangeForwardHeaders')} tooltip={t('systemConfig.ssoExchangeForwardHeadersHint')}>
              <Select mode="tags" tokenSeparators={[',']} placeholder="Authorization" />
            </Form.Item>
            <Form.Item name="timeout_secs" label={t('systemConfig.ssoExchangeTimeout')}>
              <InputNumber min={1} max={60} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item name="default_email_domain" label={t('systemConfig.ssoExchangeEmailDomain')}>
              <Input placeholder="customer-sso.local" />
            </Form.Item>
            <Form.Item><Button type="primary" htmlType="submit" disabled={!ssoExchangeDirty.dirty}>{t('common.save')}</Button></Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'observability',
      label: t('systemConfig.observabilityTab'),
      children: (
        <Card>
          <Form form={obsForm} onFinish={(v) => handleSave('observability', v)} onValuesChange={obsDirty.onValuesChange} layout="vertical" style={{ maxWidth: 500 }}>
            <Form.Item name="request_logging_enabled" label={t('systemConfig.requestLogging')} valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item name="debug_mode" label={t('systemConfig.debugMode')} valuePropName="checked">
              <Switch />
            </Form.Item>
            <Form.Item name="first_message_max_chars" label={t('systemConfig.firstMsgMaxChars')} rules={[{ required: true }]}>
              <InputNumber min={0} max={10000} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item name="error_detail_max_chars" label={t('systemConfig.errorDetailMaxChars')} rules={[{ required: true }]}>
              <InputNumber min={0} max={10000} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item name="logging_level" label={t('systemConfig.logLevel')} rules={[{ required: true }]}>
              <Select options={[
                { label: 'trace', value: 'trace' },
                { label: 'debug', value: 'debug' },
                { label: 'info', value: 'info' },
                { label: 'warn', value: 'warn' },
                { label: 'error', value: 'error' },
              ]} />
            </Form.Item>
            <Form.Item name="logging_format" label={t('systemConfig.logFormat')} rules={[{ required: true }]}>
              <Select options={[
                { label: 'pretty', value: 'pretty' },
                { label: 'json', value: 'json' },
              ]} />
            </Form.Item>
            <Form.Item name="logging_retention_days" label={t('systemConfig.logRetentionDays')} rules={[{ required: true }]}>
              <InputNumber min={1} max={365} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item><Button type="primary" htmlType="submit" disabled={!obsDirty.dirty}>{t('common.save')}</Button></Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'storage',
      label: t('systemConfig.storageTab'),
      children: (
        <Card>
          <Form form={storageForm} onFinish={(v) => handleSave('storage', v)} onValuesChange={storageDirty.onValuesChange} layout="vertical" style={{ maxWidth: 500 }}>
            <Form.Item name="request_logs_days" label={t('systemConfig.requestLogsDays')} rules={[{ required: true }]}>
              <InputNumber min={1} max={365} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item name="audit_log_days" label={t('systemConfig.auditLogDays')} rules={[{ required: true }]}>
              <InputNumber min={1} max={365} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item name="cleanup_hour" label={t('systemConfig.cleanupHour')} rules={[{ required: true }]}>
              <InputNumber min={0} max={23} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item><Button type="primary" htmlType="submit" disabled={!storageDirty.dirty}>{t('common.save')}</Button></Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'quota',
      label: t('billing.quotaTab'),
      children: quotaLoading ? <Spin /> : (
        <Card>
          <p style={{ color: 'rgba(0,0,0,0.45)' }}>{t('billing.quotaDescription')}</p>
          <Form form={quotaForm} onFinish={handleQuotaSave} onValuesChange={quotaDirty.onValuesChange} layout="vertical" style={{ maxWidth: 400 }}>
            <Form.Item name="display_currency" label={t('billing.displayCurrency')} tooltip={t('billing.displayCurrencyTip')} rules={[{ required: true }]}>
              <Select
                onChange={(next: string) => {
                  // Re-convert the visible limit so the amount keeps its real value
                  // across a currency switch. `prev` comes from a ref (see above) —
                  // the form store is already updated to `next` by this point.
                  const prev = limitCurrencyRef.current
                  const amount = quotaForm.getFieldValue('default_monthly_microcents')
                  const rate = quotaForm.getFieldValue('usd_to_cny_rate')
                  if (prev !== next && typeof amount === 'number') {
                    const usd = displayToUsdDollars(amount, prev, rate)
                    quotaForm.setFieldValue('default_monthly_microcents', usdToDisplayDollars(usd, next, rate))
                  }
                  limitCurrencyRef.current = next
                }}
                options={[
                  { value: 'USD', label: t('billing.currencyUSD') },
                  { value: 'CNY', label: t('billing.currencyCNY') },
                ]}
              />
            </Form.Item>
            <Form.Item name="default_monthly_microcents" label={t('billing.globalDefaultLimit')} rules={[{ required: true }]}>
              <InputNumber min={0} step={0.01} style={{ width: '100%' }} prefix={currencySymbol(quotaDisplayCurrency)} />
            </Form.Item>
            <Form.Item name="reset_day_of_month" label={t('billing.resetDay')} rules={[{ required: true }]}>
              <InputNumber min={1} max={28} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item
              name="usd_to_cny_rate"
              label={t('billing.usdToCnyRate')}
              tooltip={t('billing.usdToCnyRateTip')}
              rules={[{ required: true, type: 'number', min: 0.0001, message: t('billing.usdToCnyRateTip') }]}
            >
              <InputNumber min={0.0001} step={0.1} style={{ width: '100%' }} />
            </Form.Item>
            <Form.Item>
              <Button type="primary" htmlType="submit" disabled={!quotaDirty.dirty}>{t('common.save')}</Button>
            </Form.Item>
          </Form>
        </Card>
      ),
    },
    {
      key: 'branding',
      label: t('systemConfig.brandingTab'),
      children: (
        <Card>
          <div style={{ maxWidth: 780 }}>
            {/* Logo */}
            <SettingRow title={t('systemConfig.logoTitle')} desc={t('systemConfig.brandingDesc')}>
              {logoLoading ? (
                <Spin size="small" />
              ) : (
                <div style={{ display: 'flex', alignItems: 'flex-start', gap: 12, flexWrap: 'wrap' }}>
                  {/* Fixed 260px cell matching the input/color-picker column so all action buttons align */}
                  <div style={{ display: 'flex', alignItems: 'center', gap: 12, width: 260 }}>
                    <div style={previewBoxStyle}>
                      <img
                        src={logoPreview || defaultLogo}
                        alt="Logo"
                        style={{ maxHeight: 40, maxWidth: 120, display: 'block' }}
                      />
                    </div>
                    {!logoPreview && <Tag style={{ marginInlineEnd: 0 }}>{t('systemConfig.usingDefault')}</Tag>}
                  </div>
                  {/* Fixed 32px group so buttons sit on the title line */}
                  <div style={{ display: 'flex', alignItems: 'center', gap: 12, height: 32 }}>
                    <Upload accept="image/png,image/jpeg,image/webp" showUploadList={false} beforeUpload={handleLogoUpload}>
                      <Button icon={<UploadOutlined />}>
                        {logoPreview ? t('systemConfig.logoChange') : t('systemConfig.logoUpload')}
                      </Button>
                    </Upload>
                    {logoPreview && (
                      <Button className="tokreef-remove-btn" type="text" icon={<DeleteOutlined />} onClick={handleLogoDelete}>
                        {t('systemConfig.logoDelete')}
                      </Button>
                    )}
                  </div>
                </div>
              )}
            </SettingRow>

            {/* Favicon */}
            <SettingRow title={t('systemConfig.favicon')} desc={t('systemConfig.faviconHint')}>
              {faviconLoading ? (
                <Spin size="small" />
              ) : (
                <div style={{ display: 'flex', alignItems: 'flex-start', gap: 12, flexWrap: 'wrap' }}>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 12, width: 260 }}>
                    <div style={{ ...previewBoxStyle, minWidth: 64, padding: 8 }}>
                      <img
                        src={faviconPreview || '/favicon.png'}
                        alt="Favicon"
                        style={{ width: 32, height: 32, objectFit: 'contain', display: 'block' }}
                      />
                    </div>
                    {!faviconPreview && <Tag style={{ marginInlineEnd: 0 }}>{t('systemConfig.usingDefault')}</Tag>}
                  </div>
                  <div style={{ display: 'flex', alignItems: 'center', gap: 12, height: 32 }}>
                    <Upload accept="image/png,image/jpeg,image/webp" showUploadList={false} beforeUpload={handleFaviconUpload}>
                      <Button icon={<UploadOutlined />}>
                        {faviconPreview ? t('systemConfig.logoChange') : t('systemConfig.logoUpload')}
                      </Button>
                    </Upload>
                    {faviconPreview && (
                      <Button className="tokreef-remove-btn" type="text" icon={<DeleteOutlined />} onClick={handleFaviconDelete}>
                        {t('systemConfig.logoDelete')}
                      </Button>
                    )}
                  </div>
                </div>
              )}
            </SettingRow>

            {/* Site title */}
            <SettingRow title={t('systemConfig.siteName')} desc={t('systemConfig.siteTitleHint')}>
              <Space size={12} wrap>
                <Input
                  value={siteTitle}
                  onChange={(e) => setSiteTitle(e.target.value)}
                  placeholder={DEFAULT_TITLE}
                  style={{ width: 260 }}
                  maxLength={60}
                />
                <Button
                  type="primary"
                  disabled={siteTitle === savedTitle}
                  loading={titleSaving}
                  onClick={handleTitleSave}
                >
                  {t('common.save')}
                </Button>
              </Space>
            </SettingRow>

            {/* Primary color */}
            <SettingRow last title={t('systemConfig.primaryColor')} desc={t('systemConfig.primaryColorHint')}>
              <Space size={12} wrap>
                <ColorPicker
                  value={themeColor}
                  onChange={(c) => setThemeColor(c.toHexString())}
                  showText
                  format="hex"
                  style={{ width: 260, justifyContent: 'flex-start' }}
                />
                <Button
                  type="primary"
                  disabled={themeColor.toLowerCase() === appliedPrimary.toLowerCase()}
                  loading={themeSaving}
                  onClick={handleThemeSave}
                >
                  {t('common.save')}
                </Button>
                <Button type="text" style={{ color: 'rgba(0,0,0,0.45)' }} onClick={handleThemeReset}>
                  {t('systemConfig.colorReset')}
                </Button>
              </Space>
            </SettingRow>
          </div>
        </Card>
      ),
    },
    {
      key: 'system',
      label: t('systemConfig.systemInfoTab'),
      children: config ? (
        <Card>
          <Descriptions column={1} bordered size="small">
            <Descriptions.Item label={t('systemConfig.proxyAddr')}>{config.server.proxy_addr}</Descriptions.Item>
            <Descriptions.Item label={t('systemConfig.adminAddr')}>{config.server.admin_addr}</Descriptions.Item>
            <Descriptions.Item label={t('systemConfig.timezone')}>{config.server.timezone}</Descriptions.Item>
            <Descriptions.Item label={t('systemConfig.dbPath')}>{config.database.path}</Descriptions.Item>
            <Descriptions.Item label={t('systemConfig.maxReadConns')}>{config.database.max_read_connections}</Descriptions.Item>
          </Descriptions>
        </Card>
      ) : null,
    },
  ]

  return (
    <>
      <Title level={4}>{t('systemConfig.title')}</Title>
      {restartRequired ? (
        <Alert
          type="warning"
          message={t('systemConfig.restartWarning')}
          showIcon
          action={
            <Button size="small" danger onClick={handleRestart}>
              {t('systemConfig.restartNow')}
            </Button>
          }
          style={{ marginBottom: 16 }}
        />
      ) : (
        <Alert
          type="info"
          message={t('systemConfig.restartInfo')}
          showIcon
          style={{ marginBottom: 16 }}
        />
      )}
      <Tabs items={items} />
    </>
  )
}

export default SystemConfigPage

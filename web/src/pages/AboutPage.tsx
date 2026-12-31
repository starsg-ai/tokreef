import { version } from '../../package.json'
import { adminRole } from '../permissions'
import React, { useEffect, useState } from 'react'
import { Card, Typography, Anchor, Collapse, Tag } from 'antd'
import { useTranslation } from 'react-i18next'
import { modelApi } from '../api'
import { useBrandingLogo } from '../hooks/useBrandingLogo'

const { Title, Text, Paragraph } = Typography

const boxStyle: React.CSSProperties = {
  border: '1px solid var(--tokreef-primary)',
  borderRadius: 8,
  padding: '10px 16px',
  textAlign: 'center' as const,
  color: 'rgba(0,0,0,0.85)',
  fontSize: 13,
  background: 'rgba(var(--tokreef-primary-rgb),0.04)',
}

const arrowDown = (
  <div style={{ textAlign: 'center', padding: '4px 0', color: 'var(--tokreef-primary)', fontSize: 18 }}>▼</div>
)

const ArchitectureDiagram: React.FC<{ t: (key: string) => string }> = ({ t }) => (
  <div style={{ padding: '24px 0' }}>
    <div style={{ display: 'flex', gap: 24, justifyContent: 'center', marginBottom: 0 }}>
      <div style={{ ...boxStyle, flex: 1, maxWidth: 260, borderColor: '#d9d9d9', background: '#fafafa' }}>
        <div style={{ fontWeight: 600, marginBottom: 4 }}>{t('about.archUser')}</div>
        <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>{t('about.archUserDesc')}</div>
      </div>
      <div style={{ ...boxStyle, flex: 1, maxWidth: 260, borderColor: '#d9d9d9', background: '#fafafa' }}>
        <div style={{ fontWeight: 600, marginBottom: 4 }}>{t('about.archAdmin')}</div>
        <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>{t('about.archAdminDesc')}</div>
      </div>
    </div>
    <div style={{ display: 'flex', gap: 24, justifyContent: 'center' }}>
      <div style={{ flex: 1, maxWidth: 260, textAlign: 'center', padding: '4px 0', color: 'var(--tokreef-primary)', fontSize: 18 }}>▼</div>
      <div style={{ flex: 1, maxWidth: 260, textAlign: 'center', padding: '4px 0', color: 'var(--tokreef-primary)', fontSize: 18 }}>▼</div>
    </div>
    <div style={{
      border: '2px solid rgba(var(--tokreef-primary-rgb),0.4)',
      borderRadius: 12,
      padding: 24,
      background: 'rgba(var(--tokreef-primary-rgb),0.02)',
      position: 'relative',
    }}>
      <div style={{ textAlign: 'center', marginBottom: 20 }}>
        <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 16 }}>TokReef</Text>
      </div>
      <div style={{ display: 'flex', gap: 24, justifyContent: 'center', marginBottom: 16 }}>
        <div style={{ ...boxStyle, flex: 1, maxWidth: 260 }}>
          <div style={{ fontWeight: 600, marginBottom: 4 }}>Proxy :8080</div>
          <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>/v1/chat/completions</div>
          <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>/v1/embeddings</div>
        </div>
        <div style={{ ...boxStyle, flex: 1, maxWidth: 260 }}>
          <div style={{ fontWeight: 600, marginBottom: 4 }}>Admin UI :8081</div>
          <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>React + Ant Design</div>
          <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>(rust-embed)</div>
        </div>
      </div>
      {arrowDown}
      <div style={{ ...boxStyle, margin: '0 auto 16px', maxWidth: 560 }}>
        <div style={{ fontWeight: 600, marginBottom: 4 }}>Rust / Axum {t('about.coreEngine')}</div>
        <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>{t('about.coreFeatures')}</div>
      </div>
      {arrowDown}
      <div style={{ ...boxStyle, margin: '0 auto', maxWidth: 240 }}>
        <div style={{ fontWeight: 600 }}>SQLite (WAL)</div>
        <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>/data/tokreef.db</div>
      </div>
    </div>
    {arrowDown}
    <div style={{ ...boxStyle, margin: '0 auto', maxWidth: 240, borderColor: '#d9d9d9', background: '#fafafa' }}>
      <div style={{ fontWeight: 600 }}>{t('about.upstream')}</div>
      <div style={{ fontSize: 12, color: 'rgba(0,0,0,0.45)' }}>OpenAI / Azure / etc.</div>
    </div>
  </div>
)

const obsItems = (t: (key: string) => string) => [
  { title: t('about.obsLayer1'), desc: t('about.obsLayer1Desc') },
  { title: t('about.obsLayer2'), desc: t('about.obsLayer2Desc') },
  { title: t('about.obsLayer3'), desc: t('about.obsLayer3Desc') },
  { title: t('about.obsLayer4'), desc: t('about.obsLayer4Desc') },
  { title: t('about.obsFrontend'), desc: t('about.obsFrontendDesc') },
]

const AboutPage: React.FC<{ isAdmin?: boolean }> = ({ isAdmin = false }) => {
  const { t } = useTranslation()
  const brandingLogo = useBrandingLogo()
  const [enabledModels, setEnabledModels] = useState<string[]>([])

  useEffect(() => {
    const token = adminRole()
    if (!token) return
    modelApi.list().then(res => {
      const models = (res.data.models || []).filter((m: any) => m.is_enabled).map((m: any) => m.model_name)
      setEnabledModels(models)
    }).catch(() => {})
  }, [])

  const anchorItems = [
    { key: 'intro', href: '#intro', title: '1. ' + t('about.tocIntro') },
    { key: 'arch', href: '#arch', title: '2. ' + t('about.tocArch') },
    {
      key: 'quick-start', href: '#quick-start', title: '3. ' + t('about.tocQuickStart'),
      children: [
        { key: 'get-key', href: '#get-key', title: '3.1 ' + t('about.tocGetKey') },
        { key: 'config-tool', href: '#config-tool', title: '3.2 ' + t('about.tocConfigTool') },
        { key: 'endpoints', href: '#endpoints', title: '3.3 ' + t('about.tocEndpoints') },
      ],
    },
    {
      key: 'login', href: '#login', title: '4. ' + t('about.tocLogin'),
      children: [
        { key: 'login-apikey', href: '#login-apikey', title: '4.1 ' + t('about.tocApiKeyLogin') },
        { key: 'login-sso', href: '#login-sso', title: '4.2 ' + t('about.tocSsoLogin') },
        { key: 'login-admin', href: '#login-admin', title: '4.3 ' + t('about.tocAdminLogin') },
        { key: 'login-exchange', href: '#login-exchange', title: '4.4 ' + t('about.tocSsoExchange') },
        { key: 'login-web-sso', href: '#login-web-sso', title: '4.5 ' + t('about.tocWebSso') },
        { key: 'login-callback', href: '#login-callback', title: '4.6 ' + t('about.tocAuthCallback') },
      ],
    },
    {
      key: 'ops', href: '#ops', title: '5. ' + t('about.tocOps'),
      children: [
        { key: 'ops-start', href: '#ops-start', title: t('about.tocGroupStart'),
          children: [
            { key: 'checklist', href: '#checklist', title: '5.1 ' + t('about.tocChecklist') },
            { key: 'admin-guide', href: '#admin-guide', title: '5.2 ' + t('about.tocAdminGuide') },
            { key: 'batch-import', href: '#batch-import', title: '5.3 ' + t('about.tocBatchImport') },
          ],
        },
        { key: 'ops-daily', href: '#ops-daily', title: t('about.tocGroupDaily'),
          children: [
            { key: 'billing-guide', href: '#billing-guide', title: '5.4 ' + t('about.tocBilling') },
            { key: 'security', href: '#security', title: '5.5 ' + t('about.tocSecurity') },
          ],
        },
        { key: 'ops-infra', href: '#ops-infra', title: t('about.tocGroupInfra'),
          children: [
            { key: 'sizing', href: '#sizing', title: '5.6 ' + t('about.tocSizing') },
            { key: 'deploy', href: '#deploy', title: '5.7 ' + t('about.tocDeploy') },
            { key: 'disk', href: '#disk', title: '5.8 ' + t('about.tocDisk') },
            { key: 'sso-ops', href: '#sso-ops', title: '5.9 ' + t('about.tocSso') },
            { key: 'auto-tasks', href: '#auto-tasks', title: '5.10 ' + t('about.tocAutoTasks') },
            { key: 'monitor', href: '#monitor', title: '5.11 ' + t('about.tocMonitor') },
            { key: 'troubleshoot', href: '#troubleshoot', title: '5.12 ' + t('about.tocTroubleshoot') },
            { key: 'upgrade', href: '#upgrade', title: '5.13 ' + t('about.tocUpgrade') },
            { key: 'branding', href: '#branding', title: '5.14 ' + t('about.tocBranding') },
            { key: 'quick-deploy', href: '#quick-deploy', title: '5.15 ' + t('about.tocQuickDeploy') },
            { key: 'sso-exchange-cfg', href: '#sso-exchange-cfg', title: '5.16 ' + t('about.tocSsoExchangeCfg') },
          ],
        },
      ],
    },
    { key: 'portal-guide', href: '#portal-guide', title: '6. ' + t('about.tocPortal') },
    { key: 'faq', href: '#faq', title: '7. ' + t('about.tocFaq') },
  ]

  return (
    <div style={{ display: 'flex', gap: 24 }}>
      {/* Left sidebar TOC */}
      <div style={{ width: 240, flexShrink: 0 }}>
        <div style={{ position: 'sticky', top: 24 }}>
          <Anchor
            items={anchorItems}
            offsetTop={80}
            style={{ fontSize: 13 }}
          />
        </div>
      </div>

      {/* Right content */}
      <div style={{ flex: 1, maxWidth: 900 }}>
        {/* Section 1: Introduction */}
        <Card id="intro" style={{ marginBottom: 24 }}>
          <Title level={4} style={{ marginTop: 0 }}>1. {t('about.introTitle')}</Title>
          <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 15, marginBottom: 0 }}>
            {t('about.introDesc')}
          </Paragraph>
        </Card>

        {/* Section 2: Architecture */}
        <Card id="arch" style={{ marginBottom: 24 }}>
          <Title level={4} style={{ marginTop: 0 }}>2. {t('about.archTitle')}</Title>
          <ArchitectureDiagram t={t} />
        </Card>

        {/* Section 3: Quick Start */}
        <Card id="quick-start" style={{ marginBottom: 24 }}>
          <Title level={4} style={{ marginTop: 0 }}>3. {t('about.tocQuickStart')}</Title>
          <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
            {t('about.userGuideDesc')}
          </Paragraph>

          {/* 3.1 Get Key */}
          <div id="get-key" style={{ marginBottom: 24 }}>
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.userGuideStep1')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 0' }}>
              {t('about.userGuideStep1Desc')}
            </Paragraph>
          </div>

          {/* 3.2 Configure Tools */}
          <div id="config-tool" style={{ marginBottom: 24 }}>
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.userGuideStep2')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.userGuideStep2Desc')}
            </Paragraph>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(3, 1fr)', gap: 12, marginBottom: 8 }}>
              <div style={{ padding: '10px 14px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <div style={{ color: 'rgba(0,0,0,0.45)', fontSize: 11 }}>{t('about.userGuideBaseUrl')}</div>
                <div style={{ color: 'rgba(0,0,0,0.85)', fontSize: 13, fontFamily: 'monospace', marginTop: 2 }}>http://&lt;IP&gt;:8080/v1</div>
              </div>
              <div style={{ padding: '10px 14px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <div style={{ color: 'rgba(0,0,0,0.45)', fontSize: 11 }}>{t('about.userGuideApiKey')}</div>
                <div style={{ color: 'rgba(0,0,0,0.85)', fontSize: 13, fontFamily: 'monospace', marginTop: 2 }}>sk-tr-xxxxxx</div>
              </div>
              <div style={{ padding: '10px 14px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <div style={{ color: 'rgba(0,0,0,0.45)', fontSize: 11 }}>{t('about.userGuideModel')}</div>
                <div style={{ color: 'rgba(0,0,0,0.85)', fontSize: 13, fontFamily: 'monospace', marginTop: 2 }}>gpt-4o</div>
              </div>
            </div>
            <Paragraph style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, marginBottom: 8 }}>
              {t('about.userGuideModelDesc')}
            </Paragraph>

            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.userGuideStep3')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 0' }}>
              {t('about.userGuideStep3Desc')}
            </Paragraph>

            {/* Examples */}
            <div style={{ marginTop: 16 }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.userGuideExamples')}</Text>
              <div style={{ display: 'grid', gridTemplateColumns: '1fr', gap: 12, marginTop: 8 }}>
                <div style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'rgba(0,0,0,0.85)', fontSize: 12 }}>{t('about.userGuideExPython')}</Text>
                  <pre style={{ color: 'rgba(0,0,0,0.65)', fontSize: 12, margin: '8px 0 0', whiteSpace: 'pre-wrap', lineHeight: 1.6 }}>
                    {t('about.userGuideExPythonCode')}
                  </pre>
                </div>
                <div style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'rgba(0,0,0,0.85)', fontSize: 12 }}>{t('about.userGuideExCurl')}</Text>
                  <pre style={{ color: 'rgba(0,0,0,0.65)', fontSize: 12, margin: '8px 0 0', whiteSpace: 'pre-wrap', lineHeight: 1.6 }}>
                    {t('about.userGuideExCurlCode')}
                  </pre>
                </div>
                <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'rgba(0,0,0,0.85)', fontSize: 12 }}>{t('about.userGuideExIde')}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>
                    {t('about.userGuideExIdeDesc')}
                  </div>
                </div>
              </div>
            </div>
          </div>

          {/* 3.3 Endpoints */}
          <div id="endpoints">
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.userGuideEndpoints')}</Text>
            <div style={{ marginTop: 8 }}>
              {['userGuideEndpointChat', 'userGuideEndpointCompletion', 'userGuideEndpointEmbedding', 'userGuideEndpointModels'].map((key) => (
                <div key={key} style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13, fontFamily: 'monospace', padding: '4px 0' }}>
                  {t(`about.${key}`)}
                </div>
              ))}
            </div>
          </div>
        </Card>

        {/* Section 4: Login Methods */}
        <Card id="login" style={{ marginBottom: 24 }}>
          <Title level={4} style={{ marginTop: 0 }}>4. {t('about.loginMethodsTitle')}</Title>

          <div id="login-apikey" style={{ marginBottom: 24 }}>
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.loginApiKeyTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 0' }}>
              {t('about.loginApiKeyDesc')}
            </Paragraph>
          </div>

          <div id="login-sso" style={{ marginBottom: 24 }}>
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.loginSsoTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.loginSsoDesc')}
            </Paragraph>
            <div style={{
              padding: '12px 16px',
              borderRadius: 8,
              background: 'rgba(var(--tokreef-primary-rgb),0.04)',
              border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)',
              fontSize: 12,
              color: 'rgba(0,0,0,0.55)',
              lineHeight: 1.6,
            }}>
              {t('about.loginSsoFlow')}
            </div>
          </div>

          <div id="login-admin" style={{ marginBottom: 24 }}>
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.loginAdminTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 0' }}>
              {t('about.loginAdminDesc')}
            </Paragraph>
          </div>

          <div id="login-exchange" style={{ marginBottom: 24 }}>
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.ssoExAboutTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.ssoExAboutDesc')}
            </Paragraph>
            <div style={{
              padding: '12px 16px',
              borderRadius: 8,
              background: 'rgba(var(--tokreef-primary-rgb),0.04)',
              border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)',
              fontSize: 12,
              color: 'rgba(0,0,0,0.55)',
              lineHeight: 1.6,
              marginBottom: 8,
            }}>
              {t('about.ssoExAboutFlow')}
            </div>
            <div style={{
              padding: '12px 16px',
              borderRadius: 8,
              background: '#fafafa',
              border: '1px solid #e8e8e8',
              fontSize: 12,
              color: 'rgba(0,0,0,0.55)',
              lineHeight: 1.6,
            }}>
              {t('about.ssoExAboutContract')}
            </div>
          </div>

          <div id="login-web-sso" style={{ marginBottom: 24 }}>
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.loginWebSsoTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.loginWebSsoDesc')}
            </Paragraph>
            <div style={{
              padding: '12px 16px',
              borderRadius: 8,
              background: 'rgba(var(--tokreef-primary-rgb),0.04)',
              border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)',
              fontSize: 12,
              color: 'rgba(0,0,0,0.55)',
              lineHeight: 1.6,
            }}>
              {t('about.loginWebSsoFlow')}
            </div>
          </div>

          <div id="login-callback">
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.loginCallbackTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.loginCallbackDesc')}
            </Paragraph>
            <div style={{
              padding: '12px 16px',
              borderRadius: 8,
              background: 'rgba(var(--tokreef-primary-rgb),0.04)',
              border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)',
              fontSize: 12,
              color: 'rgba(0,0,0,0.55)',
              lineHeight: 1.6,
            }}>
              {t('about.loginCallbackFlow')}
            </div>
          </div>
        </Card>

        {/* Section 5: Admin Guide */}
        <Card id="ops" style={{ marginBottom: 24 }}>
          <Title level={4} style={{ marginTop: 0 }}>5. {t('about.opsTitle')}</Title>

          {/* Getting started */}
          <div id="ops-start" style={{ borderLeft: '3px solid var(--tokreef-primary)', paddingLeft: 12, marginBottom: 20 }}>
            <Text strong style={{ fontSize: 14, color: 'var(--tokreef-primary)' }}>{t('about.tocGroupStart')}</Text>
          </div>

          {/* 5.1 Getting Started Checklist */}
          <div id="checklist" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.1 {t('about.checklistTitle')}</Title>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.checklistDesc')}
            </Paragraph>
            {[
              { title: t('about.checklistStep1'), desc: t('about.checklistStep1Desc') },
              { title: t('about.checklistStep2'), desc: t('about.checklistStep2Desc') },
              { title: t('about.checklistStep3'), desc: t('about.checklistStep3Desc') },
              { title: t('about.checklistStep4'), desc: t('about.checklistStep4Desc') },
              { title: t('about.checklistStep5'), desc: t('about.checklistStep5Desc') },
              { title: t('about.checklistStep6'), desc: t('about.checklistStep6Desc') },
              { title: t('about.checklistStep7'), desc: t('about.checklistStep7Desc') },
            ].map((item, i) => (
              <div key={i} style={{ display: 'flex', gap: 12, marginBottom: 12 }}>
                <div style={{ width: 28, height: 28, borderRadius: '50%', background: 'var(--tokreef-primary)', color: '#fff', display: 'flex', alignItems: 'center', justifyContent: 'center', fontSize: 13, fontWeight: 600, flexShrink: 0 }}>{i + 1}</div>
                <div style={{ flex: 1 }}>
                  <Text strong style={{ fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 2, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              </div>
            ))}
          </div>

          {/* 5.2 Admin Console Guide */}
          <div id="admin-guide" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.2 {t('about.adminGuideTitle')}</Title>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.adminGuideDesc')}
            </Paragraph>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12 }}>
              {[
                { title: t('about.adminGuideDashboard'), desc: t('about.adminGuideDashboardDesc') },
                { title: t('about.adminGuideUserMgmt'), desc: t('about.adminGuideUserMgmtDesc') },
                { title: t('about.adminGuideModelMgmt'), desc: t('about.adminGuideModelMgmtDesc') },
                { title: t('about.adminGuideUsage'), desc: t('about.adminGuideUsageDesc') },
                { title: t('about.adminGuideStats'), desc: t('about.adminGuideStatsDesc') },
                { title: t('about.adminGuideRequestLogs'), desc: t('about.adminGuideRequestLogsDesc') },
                { title: t('about.adminGuideAuditLog'), desc: t('about.adminGuideAuditLogDesc') },
                { title: t('about.adminGuideSystemConfig'), desc: t('about.adminGuideSystemConfigDesc') },
              ].map((item, i) => (
                <div key={i} style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              ))}
            </div>
          </div>

          {/* 5.3 Batch Import */}
          <div id="batch-import" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.3 {t('about.batchImportTitle')}</Title>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.batchImportDesc')}
            </Paragraph>
            {[
              { title: t('about.batchImportStep1'), desc: t('about.batchImportStep1Desc') },
              { title: t('about.batchImportStep2'), desc: t('about.batchImportStep2Desc') },
              { title: t('about.batchImportStep3'), desc: t('about.batchImportStep3Desc') },
            ].map((item, i) => (
              <div key={i} style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8', marginBottom: 12 }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
              </div>
            ))}
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.batchImportCsvExample')}</Text>
            <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '8px 0 0' }}>
              {t('about.batchImportCsvCode')}
            </pre>
          </div>

          {/* Daily administration */}
          <div id="ops-daily" style={{ borderLeft: '3px solid var(--tokreef-primary)', paddingLeft: 12, marginBottom: 20 }}>
            <Text strong style={{ fontSize: 14, color: 'var(--tokreef-primary)' }}>{t('about.tocGroupDaily')}</Text>
          </div>

          {/* 5.4 Billing & Quota */}
          <div id="billing-guide" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.4 {t('about.billingTitle')}</Title>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.billingDesc')}
            </Paragraph>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr', gap: 12 }}>
              {[
                { title: t('about.billingFormula'), desc: t('about.billingFormulaDesc') },
                { title: t('about.billingQuota'), desc: t('about.billingQuotaDesc') },
                { title: t('about.billingOverQuota'), desc: t('about.billingOverQuotaDesc') },
                { title: t('about.billingExport'), desc: t('about.billingExportDesc') },
              ].map((item, i) => (
                <div key={i} style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              ))}
            </div>
          </div>

          {/* 5.5 Security Hardening */}
          <div id="security" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.5 {t('about.securityTitle')}</Title>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12 }}>
              {[
                { title: t('about.securityPort'), desc: t('about.securityPortDesc') },
                { title: t('about.securityPassword'), desc: t('about.securityPasswordDesc') },
                { title: t('about.securityKey'), desc: t('about.securityKeyDesc') },
                { title: t('about.securityAudit'), desc: t('about.securityAuditDesc') },
              ].map((item, i) => (
                <div key={i} style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              ))}
            </div>
          </div>

          {/* Deployment and operations */}
          <div id="ops-infra" style={{ borderLeft: '3px solid var(--tokreef-primary)', paddingLeft: 12, marginBottom: 20 }}>
            <Text strong style={{ fontSize: 14, color: 'var(--tokreef-primary)' }}>{t('about.tocGroupInfra')}</Text>
          </div>

          {/* 5.6 Sizing & Deployment */}
          <div id="sizing" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.6 {t('about.tocSizing')}</Title>
            <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8', marginBottom: 16 }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.opsDeploy')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.opsDeployDesc')}</div>
            </div>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.sizingDesc')}
            </Paragraph>
            <div style={{
              marginTop: 16,
              padding: '12px 16px',
              borderRadius: 8,
              background: 'rgba(var(--tokreef-primary-rgb),0.04)',
              border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)',
            }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.sizingSqlite')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>
                {t('about.sizingSqliteDesc')}
              </div>
            </div>
          </div>

          {/* 5.7 Deployment Guide */}
          <div id="deploy" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.7 {t('about.tocDeploy')}</Title>

            {/* Ports */}
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.deployPortsTitle')}</Text>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12, margin: '8px 0 16px' }}>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ fontSize: 13 }}>{t('about.deployProxyPort')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.deployProxyPortDesc')}</div>
              </div>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ fontSize: 13 }}>{t('about.deployAdminPort')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.deployAdminPortDesc')}</div>
              </div>
            </div>

            {/* Domain */}
            <div style={{ padding: '12px 16px', borderRadius: 8, background: 'rgba(var(--tokreef-primary-rgb),0.04)', border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)', marginBottom: 16 }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.deployDomainTitle')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.deployDomainDesc')}</div>
            </div>

            {/* Docker */}
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.deployDockerTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.deployDockerDesc')}
            </Paragraph>

            <Paragraph>{t('keys.mount')}</Paragraph>
            <Text strong style={{ fontSize: 12 }}>{t('about.deployDockerMinimal')}</Text>
            <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '4px 0 12px' }}>
{`export TOKREEF_UID="$(id -u)" TOKREEF_GID="$(id -g)"
mkdir -m 700 docker-data master-keys
docker compose build
docker run --rm --user "$TOKREEF_UID:$TOKREEF_GID" -e TOKREEF_KEY_DIR=/keys -v "$PWD/master-keys:/keys" tokreef-local:${version} /app/tokreef init-master-key
docker compose up -d`}
            </pre>
            <Paragraph>{t('about.deployDockerVolumeNote')}</Paragraph>

            {/* K8s */}
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.deployK8sTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.deployK8sDesc')}
            </Paragraph>
            <Typography.Text code>deploy/kubernetes.yaml</Typography.Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, marginBottom: 16 }}>
              {t('about.deployK8sNote')}
            </Paragraph>

            {/* Binary Deployment */}
            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 14 }}>{t('about.deployBinaryTitle')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, margin: '4px 0 8px' }}>
              {t('about.deployBinaryDesc')}
            </Paragraph>

            <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8', marginBottom: 12 }}>
              <Text strong style={{ fontSize: 12 }}>{t('about.deployBinaryDownload')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.deployBinaryDownloadDesc')}</div>
            </div>

            <Text strong style={{ fontSize: 12 }}>{t('about.deployBinarySteps')}</Text>
            <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '4px 0 12px' }}>
{`(cd web && npm ci && npm run build)
cargo build --release --locked
./target/release/tokreef`}
            </pre>

            <Text strong style={{ fontSize: 12 }}>{t('about.deployBinarySystemd')}</Text>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, margin: '4px 0 4px' }}>
              {t('about.deployBinarySystemdDesc')}
            </Paragraph>
            <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 11, lineHeight: 1.7, whiteSpace: 'pre-wrap', margin: '0 0 12px' }}>
{`[Unit]
Description=TokReef
After=network.target

[Service]
Type=simple
User=tokreef
Group=tokreef
UMask=0077
WorkingDirectory=/var/lib/tokreef
Environment=TOKREEF_KEY_DIR=/etc/tokreef/keys
Environment=MALLOC_ARENA_MAX=2
Environment=MALLOC_TRIM_THRESHOLD_=131072
ExecStart=/opt/tokreef/tokreef --config /var/lib/tokreef/config.toml
Restart=on-failure
RestartSec=5
TimeoutStopSec=60

[Install]
WantedBy=multi-user.target`}
            </pre>

            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12, marginBottom: 16 }}>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: 'rgba(var(--tokreef-primary-rgb),0.04)', border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 12 }}>{t('about.deployBinaryConfigNote')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.deployBinaryConfigNoteDesc')}</div>
              </div>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: 'rgba(var(--tokreef-primary-rgb),0.04)', border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 12 }}>{t('about.deployBinaryUpgrade')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.deployBinaryUpgradeDesc')}</div>
              </div>
            </div>

            {/* Initial Config */}
            <div style={{ padding: '12px 16px', borderRadius: 8, background: 'rgba(var(--tokreef-primary-rgb),0.04)', border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)' }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.deployInitTitle')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.deployInitDesc')}</div>
            </div>
          </div>

          {/* 5.8 Disk & Storage */}
          <div id="disk" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.8 {t('about.tocDisk')}</Title>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12 }}>
              {[
                { title: t('about.opsDisk'), desc: t('about.opsDiskDesc') },
                { title: t('about.opsStorage'), desc: t('about.opsStorageDesc') },
                { title: t('about.opsAutoTable'), desc: t('about.opsAutoTableDesc') },
                { title: t('about.opsBackup'), desc: t('about.opsBackupDesc') },
              ].map((item, i) => (
                <div key={i} style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              ))}
            </div>
          </div>

          {/* 5.9 SSO Integration */}
          <div id="sso-ops" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.9 {t('about.tocSso')}</Title>
            <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.opsSso')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.opsSsoDesc')}</div>
            </div>
          </div>

          {/* 5.10 Automated Tasks */}
          <div id="auto-tasks" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.10 {t('about.tocAutoTasks')}</Title>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12 }}>
              {[
                { title: t('about.opsQuotaReset'), desc: t('about.opsQuotaResetDesc') },
                { title: t('about.opsLogCleanup'), desc: t('about.opsLogCleanupDesc') },
                { title: t('about.opsConfig'), desc: t('about.opsConfigDesc') },
              ].map((item, i) => (
                <div key={i} style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              ))}
            </div>
          </div>

          {/* 5.11 Monitoring & Observability */}
          <div id="monitor" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.11 {t('about.tocMonitor')}</Title>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.obsDesc')}
            </Paragraph>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12 }}>
              {obsItems(t).map((item, i) => (
                <div key={i} style={{
                  padding: '12px 16px',
                  borderRadius: 8,
                  background: '#fafafa',
                  border: '1px solid #e8e8e8',
                  ...(i === obsItems(t).length - 1 && obsItems(t).length % 2 === 1 ? { gridColumn: '1 / -1' } : {}),
                }}>
                  <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              ))}
            </div>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12, marginTop: 12 }}>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.opsMonitor')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.opsMonitorDesc')}</div>
              </div>
            </div>
          </div>

          {/* 5.12 Troubleshooting */}
          <div id="troubleshoot" style={{ marginBottom: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.12 {t('about.troubleshootTitle')}</Title>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr', gap: 12 }}>
              {[
                { title: t('about.troubleshoot401'), desc: t('about.troubleshoot401Desc') },
                { title: t('about.troubleshoot429'), desc: t('about.troubleshoot429Desc') },
                { title: t('about.troubleshootUpstream'), desc: t('about.troubleshootUpstreamDesc') },
                { title: t('about.troubleshootTimeout'), desc: t('about.troubleshootTimeoutDesc') },
                { title: t('about.troubleshootConfig'), desc: t('about.troubleshootConfigDesc') },
              ].map((item, i) => (
                <div key={i} style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                  <Text strong style={{ color: '#d4380d', fontSize: 13 }}>{item.title}</Text>
                  <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
                </div>
              ))}
            </div>
          </div>

          {/* 5.13 Upgrade & Backup */}
          <div id="upgrade">
            <Title level={5} style={{ marginTop: 0 }}>5.13 {t('about.upgradeTitle')}</Title>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr', gap: 12 }}>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.upgradeStep')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.upgradeStepDesc')}</div>
              </div>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.backupStep')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.backupStepDesc')}</div>
                <pre style={{ padding: '8px 12px', borderRadius: 6, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '8px 0' }}>
                  {t('about.backupCode')}
                </pre>
                <div style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12 }}>{t('about.backupNote')}</div>
              </div>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.restoreStep')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.restoreStepDesc')}</div>
              </div>
            </div>
          </div>

          {/* 5.14 Branding */}
          <div id="branding">
            <Title level={5} style={{ marginTop: 0 }}>5.14 {t('about.brandingTitle')}</Title>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.brandingDesc')}
            </Paragraph>
            <div style={{ display: 'grid', gridTemplateColumns: '1fr', gap: 12 }}>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.brandingUpload')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.brandingUploadDesc')}</div>
              </div>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.brandingDefault')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.brandingDefaultDesc')}</div>
              </div>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.brandingScope')}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.brandingScopeDesc')}</div>
              </div>
            </div>
          </div>

          {/* 5.15 Quick Deploy (VM/Bare Metal) */}
          <div id="quick-deploy" style={{ marginTop: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.15 {t('about.quickDeployTitle')}</Title>
            <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
              {t('about.quickDeployDesc')}
            </Paragraph>

            {[
              { title: t('about.quickDeployStep1'), code: `(cd web && npm ci && npm run build)
cargo build --release --locked` },
              { title: t('about.quickDeployStep2'), code: `./target/release/tokreef` },
              { title: t('about.quickDeployStep3'), code: `curl -fsS http://127.0.0.1:8080/health
curl -fsS http://127.0.0.1:8081/health` },
            ].map((item, i) => (
              <div key={i} style={{ marginBottom: 16 }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '8px 0 0' }}>
                  {item.code}
                </pre>
              </div>
            ))}

            <div style={{ padding: '12px 16px', borderRadius: 8, background: 'rgba(var(--tokreef-primary-rgb),0.04)', border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)', marginBottom: 12 }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.quickDeployLogin')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{t('about.quickDeployLoginDesc')}</div>
            </div>

            <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.quickDeployPorts')}</Text>
            <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12, marginTop: 8 }}>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ fontSize: 13 }}>:8081</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4 }}>{t('about.quickDeployAdmin')}</div>
              </div>
              <div style={{ padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8' }}>
                <Text strong style={{ fontSize: 13 }}>:8080</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4 }}>{t('about.quickDeployProxy')}</div>
              </div>
            </div>
          </div>

          {/* 5.16 SSO Exchange config */}
          <div id="sso-exchange-cfg" style={{ marginTop: 24 }}>
            <Title level={5} style={{ marginTop: 0 }}>5.16 {t('about.tocSsoExchangeCfg')}</Title>
            <div style={{ padding: '12px 16px', borderRadius: 8, background: 'rgba(var(--tokreef-primary-rgb),0.04)', border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)' }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.opsSsoExchange')}</Text>
              <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.7, whiteSpace: 'pre-line' }}>{t('about.opsSsoExchangeDesc')}</div>
            </div>
          </div>
        </Card>

        {/* Section 6: Employee Portal Guide */}
        <Card id="portal-guide" style={{ marginBottom: 24 }}>
          <Title level={4} style={{ marginTop: 0 }}>6. {t('about.portalGuideTitle')}</Title>
          <Paragraph style={{ color: 'rgba(0,0,0,0.55)', fontSize: 13, marginBottom: 16 }}>
            {t('about.portalGuideDesc')}
          </Paragraph>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(2, 1fr)', gap: 12 }}>
            {[
              { title: t('about.portalGuideProfile'), desc: t('about.portalGuideProfileDesc') },
              { title: t('about.portalGuideQuota'), desc: t('about.portalGuideQuotaDesc') },
              { title: t('about.portalGuideUsageSummary'), desc: t('about.portalGuideUsageSummaryDesc') },
              { title: t('about.portalGuideTrend'), desc: t('about.portalGuideTrendDesc') },
              { title: t('about.portalGuideDetail'), desc: t('about.portalGuideDetailDesc') },
            ].map((item, i) => (
              <div key={i} style={{
                padding: '12px 16px', borderRadius: 8, background: '#fafafa', border: '1px solid #e8e8e8',
                ...(i === 4 ? { gridColumn: '1 / -1' } : {}),
              }}>
                <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{item.title}</Text>
                <div style={{ color: 'rgba(0,0,0,0.55)', fontSize: 12, marginTop: 4, lineHeight: 1.6 }}>{item.desc}</div>
              </div>
            ))}
          </div>
        </Card>

        {/* Section 7: FAQ */}
        <Card id="faq" style={{ marginBottom: 24 }}>
          <Title level={4} style={{ marginTop: 0 }}>7. {t('about.faqTitle')}</Title>

          {/* Available models display */}
          {enabledModels.length > 0 && (
            <div style={{ padding: '12px 16px', borderRadius: 8, background: 'rgba(var(--tokreef-primary-rgb),0.04)', border: '1px solid rgba(var(--tokreef-primary-rgb),0.2)', marginBottom: 20 }}>
              <Text strong style={{ color: 'var(--tokreef-primary)', fontSize: 13 }}>{t('about.faqAvailableModels')}</Text>
              <div style={{ marginTop: 8, display: 'flex', flexWrap: 'wrap', gap: 6 }}>
                {enabledModels.map(m => <Tag key={m} color="orange">{m}</Tag>)}
              </div>
            </div>
          )}

          {/* Admin-only FAQ */}
          {isAdmin && (
            <>
              <Text strong style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, textTransform: 'uppercase', letterSpacing: 1 }}>{t('about.faqGroupAdmin')}</Text>
              <Collapse
                bordered={false}
                style={{ background: 'transparent', marginBottom: 20, marginTop: 8 }}
                items={[
                  {
                    key: 'admin-password',
                    label: <Text strong>{t('about.faqAdminPasswordQ')}</Text>,
                    children: <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13, marginBottom: 0 }}>{t('about.faqAdminPasswordA')}</Paragraph>,
                  },
                  {
                    key: 'model-not-enabled',
                    label: <Text strong>{t('about.faqModelNotEnabledQ')}</Text>,
                    children: <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13, marginBottom: 0 }}>{t('about.faqModelNotEnabledA')}</Paragraph>,
                  },
                ]}
              />
            </>
          )}

          {/* Tool integration FAQ */}
          <Text strong style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, textTransform: 'uppercase', letterSpacing: 1 }}>{t('about.faqGroupTools')}</Text>
          <Collapse
            bordered={false}
            style={{ background: 'transparent', marginBottom: 20, marginTop: 8 }}
            items={[
              {
                key: 'claude-code',
                label: <Text strong>{t('about.faqClaudeCodeQ')}</Text>,
                children: (
                  <div>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13 }}>{t('about.faqClaudeCodeA')}</Paragraph>
                    <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: 0 }}>
                      {t('about.faqClaudeCodeCode')}
                    </pre>
                  </div>
                ),
              },
              {
                key: 'codex',
                label: <Text strong>{t('about.faqCodexQ')}</Text>,
                children: (
                  <div>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13 }}>{t('about.faqCodexA')}</Paragraph>
                    <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '0 0 8px' }}>
                      {t('about.faqCodexCode')}
                    </pre>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, marginBottom: 0 }}>{t('about.faqCodexNote')}</Paragraph>
                  </div>
                ),
              },
              {
                key: 'cursor',
                label: <Text strong>{t('about.faqCursorQ')}</Text>,
                children: (
                  <div>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13 }}>{t('about.faqCursorA')}</Paragraph>
                    <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: 0 }}>
                      {t('about.faqCursorCode')}
                    </pre>
                  </div>
                ),
              },
              {
                key: 'vscode',
                label: <Text strong>{t('about.faqVscodeQ')}</Text>,
                children: (
                  <div>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13 }}>{t('about.faqVscodeA')}</Paragraph>
                    <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '0 0 8px' }}>
                      {t('about.faqVscodeCode')}
                    </pre>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, marginBottom: 0 }}>{t('about.faqVscodeNote')}</Paragraph>
                  </div>
                ),
              },
              {
                key: 'openclaw',
                label: <Text strong>{t('about.faqOpenClawQ')}</Text>,
                children: (
                  <div>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13 }}>{t('about.faqOpenClawA')}</Paragraph>
                    <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: '0 0 8px' }}>
                      {t('about.faqOpenClawCode')}
                    </pre>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, marginBottom: 0 }}>{t('about.faqOpenClawNote')}</Paragraph>
                  </div>
                ),
              },
            ]}
          />

          {/* General FAQ */}
          <Text strong style={{ color: 'rgba(0,0,0,0.45)', fontSize: 12, textTransform: 'uppercase', letterSpacing: 1 }}>{t('about.faqGroupGeneral')}</Text>
          <Collapse
            bordered={false}
            style={{ background: 'transparent', marginTop: 8 }}
            items={[
              {
                key: 'sk-lost',
                label: <Text strong>{t('about.faqSkLostQ')}</Text>,
                children: <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13, marginBottom: 0 }}>{t('about.faqSkLostA')}</Paragraph>,
              },
              {
                key: 'model-list',
                label: <Text strong>{t('about.faqModelListQ')}</Text>,
                children: (
                  <div>
                    <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13 }}>{t('about.faqModelListA')}</Paragraph>
                    <pre style={{ padding: '12px 16px', borderRadius: 8, background: '#f5f5f5', border: '1px solid #e8e8e8', fontSize: 12, lineHeight: 1.8, whiteSpace: 'pre-wrap', margin: 0 }}>
                      {t('about.faqModelListCode')}
                    </pre>
                  </div>
                ),
              },
              {
                key: 'quota',
                label: <Text strong>{t('about.faqQuotaQ')}</Text>,
                children: <Paragraph style={{ color: 'rgba(0,0,0,0.65)', fontSize: 13, marginBottom: 0 }}>{t('about.faqQuotaA')}</Paragraph>,
              },
            ]}
          />
        </Card>

        {/* Copyright */}
        <Card>
          <div style={{ textAlign: 'center', padding: '16px 0' }}>
            <img src={brandingLogo} alt="Logo" style={{ width: 56, borderRadius: 12, marginBottom: 12 }} />
            <div style={{ color: 'rgba(0,0,0,0.85)', fontSize: 15, fontWeight: 600 }}>TokReef v{version}</div>
            <div style={{ color: 'rgba(0,0,0,0.35)', fontSize: 12, marginTop: 8 }}>
              Copyright © 2026 Starsg · <a href="/legal/license">Apache-2.0</a> · <a href="/legal/third-party">{t('legal.thirdParty')}</a>
            </div>
          </div>
        </Card>
      </div>
    </div>
  )
}

export default AboutPage

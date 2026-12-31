import React, { useEffect, useState } from 'react'
import ReactDOM from 'react-dom/client'
import { BrowserRouter } from 'react-router-dom'
import { ConfigProvider, Spin } from 'antd'
import { useTranslation } from 'react-i18next'
import zhCN from 'antd/locale/zh_CN'
import enUS from 'antd/locale/en_US'

import './i18n'
import './styles/global.css'
import { buildAppTheme } from './theme'
import { loadBrandingTheme, usePrimary } from './hooks/useBrandingTheme'
import { loadBrandingLogo } from './hooks/useBrandingLogo'
import App from './App'

const Root: React.FC = () => {
  const { i18n } = useTranslation()
  const antdLocale = i18n.language?.startsWith('en') ? enUS : zhCN
  const [ready, setReady] = useState(false)
  const primary = usePrimary()

  // Load the branding theme before rendering the app so the first paint
  // already uses the configured color (no flash from the default color).
  useEffect(() => {
    // Wait for theme (color/title) and logo before first paint so nothing flashes the default.
    // The favicon is injected server-side into index.html, so no JS is needed for it here.
    Promise.all([loadBrandingTheme(), loadBrandingLogo()]).finally(() => setReady(true))
  }, [])

  if (!ready) {
    return (
      <div style={{ minHeight: '100vh', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
        <Spin size="large" />
      </div>
    )
  }

  return (
    <ConfigProvider locale={antdLocale} theme={buildAppTheme(primary)}>
      <App />
    </ConfigProvider>
  )
}

ReactDOM.createRoot(document.getElementById('root')!).render(
  <React.StrictMode>
    <BrowserRouter>
      <Root />
    </BrowserRouter>
  </React.StrictMode>,
)

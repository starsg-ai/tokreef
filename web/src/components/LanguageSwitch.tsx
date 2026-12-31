import React from 'react'
import { Space, Button } from 'antd'
import { useTranslation } from 'react-i18next'

const LanguageSwitch: React.FC = () => {
  const { i18n } = useTranslation()
  const isZh = !i18n.language?.startsWith('en')

  const switchLang = (lang: string) => {
    i18n.changeLanguage(lang)
    localStorage.setItem('tokreef_lang', lang)
  }

  return (
    <Space size={0}>
      <Button
        size="small"
        type={isZh ? 'primary' : 'text'}
        style={{
          borderRadius: '4px 0 0 4px',
          fontSize: 12,
          padding: '0 8px',
          height: 28,
          ...(isZh ? {} : { color: 'rgba(0,0,0,0.45)' }),
        }}
        onClick={() => switchLang('zh')}
      >
        中
      </Button>
      <Button
        size="small"
        type={!isZh ? 'primary' : 'text'}
        style={{
          borderRadius: '0 4px 4px 0',
          fontSize: 12,
          padding: '0 8px',
          height: 28,
          ...(!isZh ? {} : { color: 'rgba(0,0,0,0.45)' }),
        }}
        onClick={() => switchLang('en')}
      >
        EN
      </Button>
    </Space>
  )
}

export default LanguageSwitch

import { version } from '../../package.json'
import React from 'react'
import { Card, Typography } from 'antd'
import { useTranslation } from 'react-i18next'
import { RocketOutlined } from '@ant-design/icons'

const { Title, Paragraph } = Typography

const ReleaseNotesPage: React.FC = () => {
  const { t } = useTranslation()
  return <Card>
    <Title level={4}><RocketOutlined /> TokReef v{version}</Title>
    <Paragraph>{t('budget.access')}</Paragraph>
    <Paragraph>{t('billing.quotaDescription')}</Paragraph>
    <Paragraph>{t('orgQuota.subtitle')}</Paragraph>
    <Typography.Title level={5}>{t('legal.title')}</Typography.Title>
    <Paragraph>Copyright © 2026 Starsg · <a href="/legal/license">Apache-2.0</a></Paragraph>
    <Paragraph>
      <a href="/legal/notice">NOTICE</a> · <a href="/legal/third-party">{t('legal.thirdParty')}</a>
      {' · '}<a href="/legal/rust">{t('legal.rust')}</a> · <a href="/legal/web">{t('legal.web')}</a>
      {' · '}<a href="/legal/trademarks">{t('legal.brands')}</a>
    </Paragraph>
  </Card>
}

export default ReleaseNotesPage

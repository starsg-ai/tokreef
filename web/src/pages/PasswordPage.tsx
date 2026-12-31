import { Button, Card, Form, Input, message } from 'antd'
import { useTranslation } from 'react-i18next'
import { systemConfigApi } from '../api'

export default function PasswordPage() {
  const { t } = useTranslation()
  const [form] = Form.useForm()
  return <Card title={t('systemConfig.changePassword')}>
    <Form form={form} layout="vertical" onFinish={async values => {
      try { await systemConfigApi.changePassword(values); form.resetFields(); window.location.replace('/login') }
      catch (err: any) { message.error(err.response?.data?.error?.message || t('common.failed')) }
    }}>
      <Form.Item name="old_password" label={t('systemConfig.oldPassword')} rules={[{ required: true }]}><Input.Password autoComplete="current-password" /></Form.Item>
      <Form.Item name="new_password" label={t('systemConfig.newPassword')} rules={[{ required: true, min: 8 }]}><Input.Password autoComplete="new-password" /></Form.Item>
      <Button type="primary" htmlType="submit">{t('systemConfig.changePassword')}</Button>
    </Form>
  </Card>
}

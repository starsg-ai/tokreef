import axios from 'axios'
import { Input, Modal } from 'antd'
import i18n from '../i18n'

export function requestProof(method: string, path: string, csrf: string) {
  return new Promise<string>((resolve, reject) => {
    let password = ''
    Modal.confirm({
      title: i18n.t('security.confirm'),
      content: <Input.Password autoComplete="current-password" aria-label={i18n.t('keys.password')}
        onChange={event => { password = event.target.value }} />,
      onCancel: () => { password = ''; reject(new axios.CanceledError('Cancelled')) },
      onOk: async () => {
        try {
          const { data } = await axios.post('/admin/v1/auth/confirm', { method, path, password },
            { headers: { 'X-TokReef-CSRF': csrf }, timeout: 15000 })
          resolve(data.proof)
        } catch {
          reject(new Error(i18n.t('security.denied')))
        } finally { password = '' }
      },
    })
  })
}

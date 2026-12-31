import { useEffect, useRef, useState } from 'react'
import { Input, Modal, Typography, message } from 'antd'
import { useTranslation } from 'react-i18next'

type Prompt = {
  title: string
  submit: (proof: string) => Promise<string | void>
  employee?: boolean
}

// Keep credentials local to a mounted dialog. A late response must not reopen
// the dialog after a navigation, cancellation, or a change of employee.
export function useKeyDelivery(scope?: string) {
  const { t } = useTranslation()
  const [prompt, setPrompt] = useState<Prompt>()
  const [proof, setProof] = useState('')
  const [key, setKey] = useState('')
  const [busy, setBusy] = useState(false)
  const generation = useRef(0)

  const close = () => {
    generation.current++
    setPrompt(undefined)
    setKey('')
    setProof('')
    setBusy(false)
  }
  useEffect(() => {
    close()
    return () => { generation.current++ }
  }, [scope])
  useEffect(() => {
    if (!key) return
    const timer = window.setTimeout(close, 60000)
    window.addEventListener('pagehide', close)
    return () => {
      window.clearTimeout(timer)
      window.removeEventListener('pagehide', close)
    }
  }, [key])
  const request = (next: Prompt) => {
    close()
    setPrompt(next)
  }
  const submit = async () => {
    if (!prompt || busy) return
    const current = generation.current
    setBusy(true)
    const value = proof
    setProof('')
    try {
      const result = await prompt.submit(value)
      if (current !== generation.current) return
      if (result) {
        setKey(result)
        setBusy(false)
      } else close()
    } catch (error: any) {
      if (current !== generation.current) return
      close()
      message.error(error.response?.data?.error?.message || t('keys.failed'))
    }
  }
  const dialog = (
    <Modal title={key ? t('portal.secretKey') : prompt?.title} open={!!prompt}
      confirmLoading={busy} onCancel={close} onOk={key ? close : submit}
      okButtonProps={{ disabled: !key && !prompt?.employee && !proof }}
      destroyOnHidden maskClosable={!busy}>
      {key ? <>
        <p>{t('keys.dismiss')}</p>
        <Typography.Paragraph code copyable style={{ overflowWrap: 'anywhere' }}>{key}</Typography.Paragraph>
      </> : <>
        <p>{prompt?.employee ? t('keys.employeeProof') : t('keys.adminProof')}</p>
        <Input.Password aria-label={prompt?.employee ? t('portal.secretKey') : t('keys.password')}
          autoComplete="off" disabled={busy} value={proof} onChange={e => setProof(e.target.value)}
          onPressEnter={() => { if (proof || prompt?.employee) void submit() }} />
      </>}
    </Modal>
  )
  return { request, dialog, close }
}

import { useState } from 'react'
import { Alert, Button, Card, Collapse, Input, InputNumber, Radio, Select, Space, Switch, Tabs, Typography, message } from 'antd'
import { useTranslation } from 'react-i18next'
import api from '../api/client'

type Template = Record<string, string>
type Endpoint = {
  protocol: 'jev' | 'decision' | 'openai'
  model: string
  base_url: string
  api_key?: string
  reuse_upstream: boolean
  timeout_ms: number
  block_threshold: number
  allow_threshold: number
  allow_only: boolean
  max_bytes: number
  input_cents_per_million?: number | null
  output_cents_per_million?: number | null
  templates: Record<string, Template>
}
type Config = {
  redaction: 'privacy_first' | 'review_first'
  enforcement: 'observe' | 'enforce'
  max_inflight: number
  queue_capacity: number
  mode: 'rules' | 'hybrid' | 'full'
  primary: Endpoint
  fallback?: Endpoint | null
  media?: Endpoint | null
  language: string
  concurrency: number
  max_calls: number
  total_ms: number
  incremental: boolean
}
type Props = { value?: Config; onChange?: (v: Config) => void; defaults: Record<string, Template> }
const mask = '••••••••'

export default function ReviewSettings({ value, onChange, defaults }: Props) {
  const { t } = useTranslation()
  const [profile, setProfile] = useState('general')
  const [sample, setSample] = useState('')
  const [result, setResult] = useState('')
  const [busy, setBusy] = useState(false)
  if (!value || !defaults) return null
  const cfg = value
  const label = (key: string) => t('review.' + key)
  const patch = (changes: Partial<Config>) => {
    setResult('')
    onChange?.({ ...cfg, ...changes })
  }
  const test = async (text: string) => {
    setBusy(true)
    setResult('')
    try {
      const { data } = await api.post('/system-config/review-test', { review: cfg, profile, sample: text }, { timeout: 65000 })
      setResult(data.ok ? label('connected') : [label(data.verdict), data.reviewer, data.duration_ms + ' ms'].join(' · '))
    } catch { message.error(label('failed')) } finally { setBusy(false) }
  }
  const editor = (key: 'primary' | 'fallback' | 'media') => {
    const e = cfg[key]
    const active = key === 'primary' ? null : <Switch aria-label={label(key)} checked={!!e} onChange={on =>
      patch({ [key]: on ? { ...cfg.primary, protocol: 'decision', model: '', base_url: '', api_key: '', reuse_upstream: false,
        templates: {}, timeout_ms: 3000, input_cents_per_million: null, output_cents_per_million: null } : null })} />
    if (!e) return active
    const change = (v: Partial<Endpoint>) => patch({ [key]: { ...e, ...v } })
    const name = profile + '.' + cfg.language
    const template = e.templates[name] || defaults[name]
    return <Space direction="vertical" style={{ width: '100%' }} size={12}>
      {active}
      <Space wrap>
        <Select aria-label={label('protocol')} style={{ width: 185 }} value={e.protocol} disabled={key === 'media'}
          options={[{ label: 'Jev SystemOne', value: 'jev' }, { label: 'Google Decisions', value: 'decision' }, { label: 'OpenAI Compatible', value: 'openai' }]}
          onChange={protocol => change({ protocol, api_key: '', allow_only: false, timeout_ms: 3000 })} />
        <Input aria-label={label('model')} value={e.model} placeholder={label('model')} onChange={ev => change({ model: ev.target.value })} />
      </Space>
      <Space><Switch checked={e.reuse_upstream} onChange={on => change({ reuse_upstream: on, base_url: '', api_key: '' })} />{label('reuse')}</Space>
      {!e.reuse_upstream && <>
        <Input placeholder="https://…" aria-label={label('address')} value={e.base_url} onChange={ev => change({ base_url: ev.target.value, api_key: '' })} />
        <Input.Password autoComplete="new-password" aria-label="API Key" value={e.api_key === mask ? '' : e.api_key || ''}
          placeholder={e.api_key === mask ? t('systemConfig.keepSecret') : 'API Key'} onChange={ev => change({ api_key: ev.target.value })} />
      </>}
      <Space wrap>
        {(['timeout_ms', 'max_bytes', 'input_cents_per_million', 'output_cents_per_million'] as const).map(k =>
          <label key={k}>{label(k)} <InputNumber min={0} precision={0} value={e[k]} onChange={v => change({ [k]: v })} /></label>)}
      </Space>
      {e.protocol !== 'openai' && <Space wrap>
        <label>{label('only')} <Switch checked={e.allow_only} onChange={v => change({ allow_only: v })} /></label>
        {(['allow_threshold', 'block_threshold'] as const).map(k => <label key={k}>{label(k)} <InputNumber min={0.001} max={1} step={0.01}
          disabled={k === 'block_threshold' && e.allow_only} value={e[k]} onChange={v => change({ [k]: v })} /></label>)}
      </Space>}
      <Collapse items={[{ key: 'templates', label: label('templates') + ' · ' + label(profile) + ' · ' + cfg.language, children:
        <Space direction="vertical" style={{ width: '100%' }}>
          {['instructions', 'allow', 'block', 'unclear'].map(k => <label key={k}>{label(k)}
            <Input.TextArea rows={3} value={template[k]} onChange={ev => change({ templates: { ...e.templates, [name]: { ...template, [k]: ev.target.value } } })} />
          </label>)}
          <Button onClick={() => { const next = { ...e.templates }; delete next[name]; change({ templates: next }) }}>{label('reset')}</Button>
        </Space> }]} />
    </Space>
  }
  return <Space direction="vertical" size={16} style={{ width: '100%' }}>
    <Space direction="vertical">
      <Typography.Text strong>{label('execution')}</Typography.Text>
      <Typography.Text type="secondary">{label('reviewLimit')}</Typography.Text>
      <Radio.Group name="review-enforcement" value={cfg.enforcement} onChange={ev => patch({ enforcement: ev.target.value })}
        options={['observe','enforce'].map(mode => ({ value: mode, label: label(mode) }))} />
      <Typography.Text type="secondary">{label(cfg.enforcement === 'observe' ? 'observeHint' : 'enforceHint')}</Typography.Text>
    </Space>
    <Typography.Text strong>{label('detection')}</Typography.Text>
    <Radio.Group name="review-detection" value={cfg.mode} onChange={ev => patch({ mode: ev.target.value })}
      options={['rules','hybrid','full'].map(mode => ({ value: mode, label: label(mode) }))} />
    {cfg.mode !== 'rules' && <>
      <Space direction="vertical">
        <Typography.Text strong>{label('redaction')}</Typography.Text>
        <Radio.Group name="review-redaction" value={cfg.redaction ?? 'privacy_first'}
          onChange={ev => patch({ redaction: ev.target.value })}
          options={['privacy_first','review_first'].map(key => ({ value:key, label:label(key) }))} />
        <Alert showIcon type={cfg.redaction === 'review_first' ? 'warning' : 'info'}
          message={label(cfg.redaction === 'review_first' ? 'reviewRisk' : 'privacyHint')} />
      </Space>
      <Alert showIcon type="warning" message={label('notice')} description={cfg.media ? label('images') : label('text')} />
      <Space wrap>
        <label>{label('language')} <Select value={cfg.language} options={[{value:'zh',label:'中文'},{value:'en',label:'English'}]} onChange={language => patch({ language })} /></label>
        <Select aria-label={label('templates')} value={profile} options={['general','gemini'].map(p => ({value:p,label:label(p)}))} onChange={v => {setProfile(v); setResult('')}} />
        <label>{label('incremental')} <Switch checked={cfg.incremental} onChange={incremental => patch({ incremental })} /></label>
      </Space>
      <Space wrap>
        {(['total_ms','max_inflight','queue_capacity','concurrency','max_calls'] as const).map(k =>
          <label key={k}>{label(k)} <InputNumber aria-label={label(k)} precision={0}
            min={k === 'queue_capacity' ? 0 : k === 'total_ms' ? 100 : 1}
            max={{ total_ms: 60000, max_inflight: 512, queue_capacity: 4096, concurrency: 2, max_calls: 64 }[k]}
            value={cfg[k]} onChange={v => v !== null && patch({[k]:v})} /></label>)}
      </Space>
      <Typography.Text type="secondary">{label('budgetHint')}</Typography.Text>
      <Card size="small"><Tabs items={(['primary','fallback','media'] as const).map(key => ({ key, label:label(key), children:editor(key) }))} /></Card>
      <Typography.Text type="secondary">{label('credentialHint')}</Typography.Text>
      <Input.TextArea rows={2} placeholder={label('sample')} value={sample} onChange={e => { setSample(e.target.value); setResult('') }} />
      <Space wrap>
        <Button loading={busy} onClick={() => test('')}>{label('probe')}</Button>
        <Button loading={busy} disabled={!sample.trim()} onClick={() => test(sample)}>{label('test')}</Button>
        <Typography.Text role="status">{result}</Typography.Text>
      </Space>
    </>}
  </Space>
}

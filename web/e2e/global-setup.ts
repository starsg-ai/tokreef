import { spawn } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { createServer } from 'node:net'
import { once } from 'node:events'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import type { FullConfig } from '@playwright/test'

const here = path.dirname(fileURLToPath(import.meta.url))
const bin = path.resolve(here, '../../target/debug/tokreef')
const authFile = path.join(here, '.auth/admin.json')

export default async function globalSetup(config: FullConfig) {
  if (!fs.existsSync(bin)) throw new Error('Run cargo build before the browser tests')
  const origin = config.projects[0].use.baseURL!
  const base = origin + '/admin/v1'
  const listener = createServer()
  listener.listen(0, '127.0.0.1')
  await once(listener, 'listening')
  const address = listener.address()
  if (!address || typeof address === 'string') throw Error('Missing proxy port')
  const proxy = '127.0.0.1:' + address.port
  listener.close()
  await once(listener, 'close')
  process.env.TOKREEF_TEST_PROXY = 'http://' + proxy
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'tokreef-e2e-'))
  const password = randomBytes(16).toString('hex')
  fs.writeFileSync(path.join(dir, 'config.toml'), `
[server]
admin_addr = "${new URL(origin).host}"
proxy_addr = "${proxy}"
[database]
path = "data/test.db"
[auth]
jwt_secret = "${randomBytes(32).toString('hex')}"
init_admin_password = "${password}"
[observability.logging]
dir = ""
`)
  fs.chmodSync(path.join(dir, 'config.toml'), 0o600)
  const caller = randomBytes(32).toString('hex')
  process.env.TOKREEF_TEST_CALLER = caller
  process.env.TOKREEF_TEST_PASSWORD = password
  const child = spawn(bin, ['--config', 'config.toml'], { cwd: dir, env: { ...process.env, TOKREEF_MODEL_ORIGINS: "http://127.0.0.1:*", TOKREEF_SSO_ORIGINS: "http://127.0.0.1:*", TOKREEF_KEY_DIR: path.join(dir, 'keys'), TOKREEF_KEY_VERSION: '1', TOKREEF_SSO_CALLER_SHA256: createHash('sha256').update(caller).digest('hex') }, stdio: ['ignore', 'ignore', 'inherit'] })
  const cleanup = async () => {
    if (child.exitCode === null && !child.signalCode && child.pid) {
      const stopped = new Promise(resolve => child.once('exit', resolve))
      child.kill()
      await stopped
    }
    fs.rmSync(dir, { recursive: true, force: true })
    fs.rmSync(authFile, { force: true })
  }
  try {
    let login
    for (let i = 0; i < 60; i++) {
      if (child.exitCode !== null || child.signalCode) throw new Error('Test server exited early')
      const response = await fetch(base + '/auth/login', {
        method: 'POST', headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({ username: 'admin', password }),
      }).catch(() => null)
      if (response?.ok) {
        login = await response.json()
        break
      }
      await new Promise(r => setTimeout(r, 500))
    }
    if (!login?.token) throw new Error('Test server login failed')
    process.env.TOKREEF_TEST_TOKEN = login.token
    for (const [name, display] of [['qwen3.5-plus', '通义千问3.5-Plus'], ['kimi-k2.5', 'Kimi-K2.5']]) {
      const response = await fetch(base + '/models', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + login.token },
        body: JSON.stringify({
          model_name: name, display_name: display,
          input_price_per_million_tokens_cents: 100, output_price_per_million_tokens_cents: 300,
        }),
      })
      if (!response.ok) throw new Error('Failed to seed test model ' + name)
      const { model } = await response.json()
      const enabled = await fetch(base + '/models/' + model.id + '/enable', {
        method: 'POST', headers: { Authorization: 'Bearer ' + login.token },
      })
      if (!enabled.ok) throw new Error('Failed to enable test model ' + name)
    }
    fs.mkdirSync(path.dirname(authFile), { recursive: true })
    fs.writeFileSync(authFile, JSON.stringify({
      cookies: [],
      origins: [{ origin, localStorage: [
        { name: 'tokreef_config_reviewed', value: '1' },
      ] }],
    }), { mode: 0o600 })
    return cleanup
  } catch (error) {
    await cleanup()
    throw error
  }
}

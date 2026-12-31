import { proof, test, expect } from './session'
import { createServer } from 'node:http'
import { once } from 'node:events'

test.use({ trace: 'off', screenshot: 'off' })

test('credential delivery, proxy, user and manager sessions obey revocation', async ({ page, request }) => {
  const password = process.env.TOKREEF_TEST_PASSWORD!
  const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
  const base = '/admin/v1/users'
  const employee = { employee_id: 'KeyLifecycle', name: 'Lifecycle', email: 'example-key@example.com' }
  const created = await request.post(base, { headers, data: { ...employee, password } })
  expect(created.status()).toBe(200)
  expect(created.headers()['cache-control']).toBe('no-store')
  const { id, secret_key: old } = await created.json()
  expect(/^sk-tr-[0-9a-f]{64}$/.test(old)).toBe(true)
  const path = base + '/' + id
  const detail = await (await request.get(path, { headers })).json()
  expect(detail.secret_key).toBeUndefined()
  expect(detail.sk_prefix).toBe(old.slice(0, 12))
  const signIn = (api_key: string) => request.post('/user/login', { data: { employee_id: employee.employee_id, api_key } })
  const bearer = (key: string) => ({ headers: { Authorization: 'Bearer ' + key } })
  const session = bearer((await (await signIn(old)).json()).token)
  const proxy = process.env.TOKREEF_TEST_PROXY + '/v1/me/usage'
  expect((await request.get(proxy, bearer(old))).status()).toBe(200)
  expect((await (await request.get('/user/v1/me', session)).json()).user.secret_key).toBeUndefined()
  const reveal = '/user/v1/me/api-key/reveal'
  expect((await request.post(reveal, { ...session, data: {} })).status()).toBe(403)
  const own = await request.post(reveal, { ...session, data: { api_key: old } })
  expect((await own.json()).secret_key === old).toBe(true)
  const rotate = path + '/rotate-key'
  expect((await request.post(rotate, { headers, data: { auth_version: 1, password: 'invalid' } })).status()).toBe(403)
  await page.goto('/')
  await page.getByRole('menuitem', { name: '用户管理' }).click()
  await page.getByRole('row').filter({ hasText: employee.employee_id }).getByRole('button', { name: /详\s*情/ }).click()
  await page.getByRole('button', { name: '轮换密钥' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.locator('input[type=password]').fill(password)
  const response = page.waitForResponse(r => r.url().endsWith(rotate))
  await dialog.locator('.ant-btn-primary').click()
  const rotated = await (await response).json()
  expect(rotated.auth_version).toBe(2)
  const next = rotated.secret_key
  expect(/^sk-tr-[0-9a-f]{64}$/.test(next)).toBe(true)
  expect(next !== old).toBe(true)
  await expect(dialog.locator('code')).toBeVisible()
  await dialog.locator('.ant-btn-primary').click()
  await expect(dialog).toBeHidden()
  expect((await page.content()).includes(next)).toBe(false)
  expect((await request.get(proxy, bearer(old))).status()).toBe(401)
  expect((await request.get(proxy, bearer(next))).status()).toBe(200)
  const chat = process.env.TOKREEF_TEST_PROXY + '/v1/chat/completions'
  const data = { model: 'absent-test-model', messages: [{ role: 'user', content: 'test' }] }
  expect((await request.post(chat, { ...bearer(old), data })).status()).toBe(401)
  expect((await request.post(chat, { ...bearer(next), data })).status()).toBe(404)
  for (const url of ['/user/v1/me', '/user/v1/manager/nodes']) {
    expect((await request.get(url, session)).status()).toBe(401)
  }
  expect((await signIn(old)).status()).toBe(401)
  const renewed = bearer((await (await signIn(next)).json()).token)
  expect((await request.post(path + '/revoke-key', { headers, data: { auth_version: 1, password } })).status()).toBe(409)
  expect((await request.delete(path, { headers, data: { auth_version: 2, password } })).status()).toBe(200)
  expect((await request.post(path + '/activate', { headers, data: { auth_version: 3, password } })).status()).toBe(200)
  expect((await request.get(proxy, bearer(next))).status()).toBe(401)
  expect((await request.get('/user/v1/me', renewed)).status()).toBe(401)
})

test('SSO web login does not auto-issue a revoked key', async ({ request }) => {
  const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
  let received: import('node:http').IncomingHttpHeaders = {}
  const sso = createServer((req, response) => {
    received = req.headers
    response.setHeader('Content-Type', 'application/json')
    response.end(JSON.stringify({ employee_id: 'TestSSO', name: 'Test SSO', email: 'ssokey@example.com', auth_time: Math.floor(Date.now()/1000) }))
  })
  sso.listen(0, '127.0.0.1')
  await once(sso, 'listening')
  try {
    const addr = sso.address()
    if (!addr || typeof addr === 'string') throw Error('Missing test port')
    const config = '/admin/v1/system-config'
    const exchange = { enabled: true, exchange_url: 'http://127.0.0.1:' + addr.port, forward_headers: ['Authorization', 'Cookie', 'X-TokReef-Proof', 'X-TokReef-CSRF', 'X-TokReef-Service-Token'] }
    expect((await request.put(config, { headers: await proof(request,config), data: { sso_exchange: exchange } })).ok()).toBe(true)
    const service = { headers: { Authorization: 'Bearer test', 'x-tokreef-service-token': process.env.TOKREEF_TEST_CALLER! } }
    expect((await request.post('/sso/exchange')).status()).toBe(403)
    const result = await (await request.post('/sso/exchange', { headers: {
      ...service.headers,
      Cookie: 'tokreef_session=demo; auth=example; tokreef_handoff=demo',
      'X-TokReef-Proof': 'sample',
      'X-TokReef-CSRF': 'sample',
    } })).json()
    expect(/^sk-tr-[0-9a-f]{64}$/.test(result.api_key)).toBe(true)
    expect(received.cookie).toBe('auth=example')
    expect(received.authorization).toBe('Bearer test')
    for (const key of ['x-tokreef-proof', 'x-tokreef-csrf', 'x-tokreef-service-token']) {
      expect(received[key] === undefined).toBe(true)
    }
    const web = await (await request.get('/sso/web-login', service)).json()
    expect(web.user.secret_key).toBeUndefined()
    const employee = { headers: { Authorization: 'Bearer ' + web.token } }
    const reveal = await request.post('/user/v1/me/api-key/reveal', { ...employee, data: {} })
    expect((await reveal.json()).secret_key === result.api_key).toBe(true)
    const revoked = await request.post('/admin/v1/users/' + result.user.id + '/revoke-key', {
      headers, data: { password: process.env.TOKREEF_TEST_PASSWORD, auth_version: 1 },
    })
    expect(revoked.status()).toBe(200)
    expect((await request.get('/user/v1/me', employee)).status()).toBe(401)
    expect((await request.post('/sso/exchange', service)).status()).toBe(403)
    expect((await request.get('/sso/web-login', service)).status()).toBe(200)
  } finally {
    await request.put('/admin/v1/system-config', { headers: await proof(request,'/admin/v1/system-config'), data: { sso_exchange: { enabled: false } } })
    sso.close()
  }
})

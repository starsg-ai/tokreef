import { test, expect, proof } from './session'
import { randomUUID } from 'node:crypto'

test.use({ trace: 'off', screenshot: 'off' })

test('browser sessions isolate logout and reject cross-site or unconfirmed writes', async ({ page, request, baseURL }) => {
  const origin = baseURL!
  const browser = page.request
  const session = await (await browser.get('/session/current')).json()
  expect(session.admin.role).toBe('super_admin')
  expect(session.token).toBeUndefined()
  const cookie = (await page.context().cookies()).find(c => c.name === 'tokreef_session')
  expect(cookie?.httpOnly).toBeTruthy()
  await page.goto('/')
  await expect(page.getByRole('menuitem', { name: '用户管理' })).toBeVisible()
  expect(await page.evaluate(() => localStorage.getItem('tokreef_token'))).toBeNull()
  const headers = { Origin: origin, 'X-TokReef-CSRF': session.csrf }
  expect((await browser.put('/admin/v1/system-config', { headers, data: {} })).status()).toBe(403)
  expect((await browser.post('/session/logout', { headers: { Origin: origin } })).status()).toBe(403)
  expect((await browser.post('/session/logout', { headers: { ...headers, Origin: 'https://other.example' } })).status()).toBe(403)
  expect((await browser.post('/session/logout', { headers })).status()).toBe(204)
  expect((await browser.get('/session/current')).status()).toBe(401)
  expect((await request.get('/admin/v1/users', { headers: { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN } })).status()).toBe(200)
  expect((await request.get('/metrics')).status()).toBe(404)
  expect((await request.get('/health')).status()).toBe(200)
  const cross = await request.get('/admin/v1/users', { headers: { Origin: 'https://other.example' } })
  expect(cross.headers()['access-control-allow-origin']).toBeUndefined()
})

test('two concurrent handoff exchanges create only one session', async ({ request, baseURL }) => {
  const data = { username: 'admin', password: process.env.TOKREEF_TEST_PASSWORD }
  const login = await request.post('/admin/v1/auth/login', { data, headers: { Origin: baseURL!, 'X-TokReef-Session': 'handoff' } })
  expect(await login.json()).toEqual({ ok: true })
  expect(login.headers()['set-cookie']).toContain('tokreef_handoff=')
  const exchange = () => request.get('/admin/v1/auth/session', { headers: { 'X-TokReef-Session': 'browser' } })
  const results = await Promise.all([exchange(), exchange()])
  expect(results.map(r => r.status()).sort()).toEqual([200, 401])
})

test('account version revokes old sessions on password change and reactivation', async ({ request }) => {
  const credentials = { username: 'review-' + randomUUID(), password: randomUUID() }
  const path = '/admin/v1/auditors'
  const create = await request.post(path, { headers: await proof(request, path, 'POST'), data: { ...credentials, display_name: 'Reviewer' } })
  const id = (await create.json()).id
  const login = async () => {
    const response = await request.post('/admin/v1/auth/login', { data: credentials })
    expect(response.status()).toBe(200)
    return { Authorization: 'Bearer ' + (await response.json()).token }
  }
  const previous = await login()
  const password = randomUUID()
  const change = await request.post('/admin/v1/auth/change-password', { headers: previous, data: { old_password: credentials.password, new_password: password } })
  expect(change.status()).toBe(200)
  expect((await request.get('/admin/v1/users', { headers: previous })).status()).toBe(401)
  credentials.password = password
  const headers = await login()
  const target = path + '/' + id
  for (const is_active of [false, true]) {
    expect((await request.patch(target, { headers: await proof(request, target, 'PATCH'), data: { is_active } })).status()).toBe(200)
    expect((await request.get('/admin/v1/users', { headers })).status()).toBe(401)
  }
  expect((await request.get('/admin/v1/users', { headers: await login() })).status()).toBe(200)
})

test('brand image is re-encoded, bad replacements preserve the previous logo', async ({ request }) => {
  const path = '/admin/v1/branding/logo'
  const png = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=', 'base64')
  const upload = async (name: string, buffer: Buffer) => request.post(path, {
    headers: await proof(request, path, 'POST'), multipart: { file: { name, mimeType: 'image/png', buffer } },
  })
  expect((await upload('logo.png', png)).status()).toBe(200)
  const original = await (await request.get('/branding/logo')).body()
  expect((await upload('logo.jpg', png)).status()).toBe(400)
  expect((await upload('logo.png', Buffer.from('not an image'))).status()).toBe(400)
  expect((await (await request.get('/branding/logo')).body()).equals(original)).toBeTruthy()
  await request.delete(path, { headers: await proof(request, path, 'DELETE') })
})

test('failed login attempts are bounded and use an independent error code', async ({ request }) => {
  const data = { username: randomUUID(), password: randomUUID() }
  for (let i = 0; i < 5; i++) expect((await request.post('/admin/v1/auth/login', { data })).status()).toBe(401)
  const response = await request.post('/admin/v1/auth/login', { data })
  expect(response.status()).toBe(429)
  expect(response.headers()['retry-after']).toBeTruthy()
  expect((await response.json()).error.code).toBe('rate_limited')
})

test('license and bundled third-party notices can be read without a session', async ({ request }) => {
  const expected = [
    ['license', 'Apache License'],
    ['notice', 'Copyright 2026 Starsg'],
    ['third-party', 'Third-party notices'],
    ['rust', 'libsqlite3-sys 0.40.0'],
    ['web', '@ant-design/icons'],
    ['trademarks', 'Starsg'],
  ]
  for (const [path, text] of expected) {
    const res = await request.get('/legal/' + path)
    expect(res.status()).toBe(200)
    expect(res.headers()['content-type']).toContain('text/plain')
    expect(await res.text()).toContain(text)
  }
})

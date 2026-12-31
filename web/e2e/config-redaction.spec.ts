import { proof, test, expect } from './session'
import { createServer } from 'node:http'
import { once } from 'node:events'
import { randomUUID } from 'node:crypto'

test('上游密钥只写，原地址可以复用，更改地址须重新输入', async ({ page, request }) => {
  const key = randomUUID()
  const seen: boolean[] = []
  const upstream = createServer((req, res) => {
    seen.push(req.headers.authorization === 'Bearer ' + key)
    res.setHeader('Content-Type', 'application/json')
    res.end(JSON.stringify({ data: [] }))
  })
  upstream.listen(0, '127.0.0.1')
  await once(upstream, 'listening')
  try {
    const addr = upstream.address()
    if (!addr || typeof addr === 'string') throw new Error('Missing test port')
    const url = 'http://127.0.0.1:' + addr.port
    const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
    const configPath = '/admin/v1/system-config'
    const initial = await request.put(configPath, {
      headers: await proof(request,configPath), data: { upstream: { base_url: url, api_key: key } },
    })
    expect(initial.ok()).toBe(true)
    expect((await initial.json()).config.upstream.api_key).toBe('••••••••')
    await page.goto('/')
    await page.getByRole('menuitem', { name: '系统配置' }).click()
    const input = page.locator('#api_key')
    await expect(input).toHaveValue('')
    await expect(input).toHaveAttribute('placeholder', /已配置/)
    const connect = page.getByRole('button', { name: '测试连接' })
    await page.locator('#timeout_secs').fill('42')
    await connect.click()
    await expect(page.getByRole('dialog', { name: /连接成功/ })).toBeVisible()
    expect(seen).toEqual([true])
    await page.locator('.ant-modal-confirm button').first().click()
    const saved = page.waitForResponse(r => r.url().endsWith(configPath) && r.request().method() === 'PUT')
    await page.getByRole('tabpanel').getByRole('button', { name: /保\s*存/ }).click()
    const confirmation = page.getByRole('dialog').filter({ has: page.locator('input[type=password]') })
    await confirmation.locator('input[type=password]').fill(process.env.TOKREEF_TEST_PASSWORD!)
    await confirmation.locator('.ant-btn-primary').click()
    expect((await (await saved).json()).config.upstream).toMatchObject({ api_key: '••••••••', timeout_secs: 42 })
    await input.fill('unsaved-key')
    await page.locator('#base_url').fill(url + '/different')
    await expect(input).toHaveValue('')
    await connect.click()
    await expect(page.getByText('请输入该上游地址对应的 API 密钥', { exact: true })).toBeVisible()
    expect(seen).toEqual([true])
    await page.getByRole('tab', { name: '会话管理' }).click()
    await expect(page.locator('#jwt_secret')).toHaveValue('')
    await expect(page.locator('#jwt_secret')).toHaveAttribute('placeholder', /已配置/)
  } finally {
    upstream.close()
  }
})

test('连接测试仅请求标准模型列表并允许保存', async ({ page }) => {
  const paths: string[] = []
  const upstream = createServer((req, res) => {
    paths.push(req.url!)
    res.setHeader('Content-Type', 'application/json')
    res.statusCode = req.url === '/v1/models' ? 200 : 404
    res.end(JSON.stringify(req.url === '/v1/models' ? { data: [{ id: 'a' }, { id: 'b' }] } : {}))
  })
  upstream.listen(0, '127.0.0.1')
  await once(upstream, 'listening')
  try {
    const addr = upstream.address()
    if (!addr || typeof addr === 'string') throw new Error('Missing test port')
    await page.goto('/')
    await page.getByRole('menuitem', { name: '系统配置' }).click()
    await page.locator('#base_url').fill('http://127.0.0.1:' + addr.port)
    await page.locator('#api_key').fill(randomUUID())
    await page.getByRole('button', { name: '测试连接' }).click()
    const result = page.getByRole('dialog', { name: /连接成功/ })
    await expect(result).toContainText('共有 2 个模型')
    await expect(result).toContainText('手动添加模型和价格')
    expect(paths).toEqual(['/v1/models'])
    await result.getByRole('button').first().click()
    await expect(page.getByRole('tabpanel').getByRole('button', { name: /保\s*存/ })).toBeEnabled()
  } finally {
    upstream.close()
  }
})

test('仅模型列表接口不支持时允许警告后保存，重试失败清除许可', async ({ page }) => {
  let status = 404
  const upstream = createServer((req, res) => {
    if (status === 0) return req.socket.destroy()
    res.writeHead(status, { 'Content-Type': 'application/json' })
    res.end('{}')
  })
  upstream.listen(0, '127.0.0.1')
  await once(upstream, 'listening')
  try {
    const addr = upstream.address()
    if (!addr || typeof addr === 'string') throw new Error('Missing test port')
    const url = 'http://127.0.0.1:' + addr.port
    await page.goto('/')
    await page.getByRole('menuitem', { name: '系统配置' }).click()
    await page.locator('#base_url').fill(url)
    await page.locator('#api_key').fill(randomUUID())
    const testConnection = page.getByRole('button', { name: '测试连接' })
    const save = page.getByRole('tabpanel').getByRole('button', { name: /保\s*存/ })
    const warning = page.getByText('未验证上游连接')
    await expect(save).toBeDisabled()
    for (status of [404, 401, 403, 429, 500, 200, 0, 405, 501]) {
      const result = page.waitForResponse(r => r.url().endsWith('/system/test-upstream'))
      await testConnection.click()
      await result
      if ([404, 405, 501].includes(status)) {
        await expect(warning).toBeVisible()
        await expect(save).toBeEnabled()
      } else {
        const error = page.getByRole('dialog', { name: /连接失败/ })
        await expect(error).toBeVisible()
        await expect(warning).toBeHidden()
        await expect(save).toBeDisabled()
        await error.getByRole('button').first().click()
        await expect(error).toBeHidden()
      }
    }
    await page.locator('#api_key').fill(randomUUID())
    await expect(save).toBeDisabled()
    await expect(warning).toBeHidden()
    await testConnection.click()
    await expect(warning).toBeVisible()
    await save.click()
    const confirmation = page.getByRole('dialog').filter({ has: page.locator('input[type=password]') })
    await confirmation.locator('input[type=password]').fill(process.env.TOKREEF_TEST_PASSWORD!)
    const saved = page.waitForResponse(r => r.url().endsWith('/system-config') && r.request().method() === 'PUT')
    await confirmation.locator('.ant-btn-primary').click()
    expect((await (await saved).json()).config.upstream.base_url).toBe(url)
  } finally {
    upstream.close()
  }
})

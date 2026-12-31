import { proof, test, expect, type APIRequestContext } from './session'
import { randomUUID } from 'node:crypto'
import { fileURLToPath } from 'node:url'
test.use({ trace: 'off', screenshot: 'off' })

const base = '/admin/v1'
const usd = 100_000_000
function admin(request: APIRequestContext) {
  return async (path: string, data?: object, method = data ? 'POST' : 'GET') => {
    const res = await request.fetch(base + path, {
      method, data, headers: path.startsWith('/auditors') ? await proof(request, base + path, method) : { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN },
    })
    expect(res.status(), path).toBe(200)
    return res.json()
  }
}

test('组织预算、成员授权与模型预设', async ({ page, request }) => {
  const api = admin(request)
  await page.goto('/')
  await page.getByRole('menuitem', { name: '组织成员管理' }).click()
  await expect(page.getByRole('tab', { name: '组织树' })).toBeVisible()
  const modal = page.getByRole('dialog')
  await page.getByRole('button', { name: '新建节点' }).click()
  await modal.locator('#code').fill('M100')
  await modal.locator('#name').fill('测试根节点')
  await modal.locator('.ant-modal-footer .ant-btn-primary').click()
  await expect(page.getByText('M100', { exact: true })).toBeVisible()
  await page.getByRole('button', { name: '导入数据' }).click()
  for (const [i, name] of ['org', 'members'].entries()) {
    const download = page.waitForEvent('download')
    await modal.getByRole('button', { name: /模\s*板/ }).nth(i).click()
    expect((await download).suggestedFilename()).toBe(name + '.csv')
    const imported = page.waitForResponse(r => r.url().endsWith('/import/' + (i ? 'members' : 'orgs')))
    await modal.locator('input[type=file]').nth(i).setInputFiles(
      fileURLToPath(new URL('./fixtures/' + name + '.csv', import.meta.url)))
    expect(await (await imported).json()).toMatchObject({ ok: 3, failed: 0 })
  }
  await modal.locator('.ant-modal-footer button').click()
  const nodes = (await api('/org/nodes/flat')).nodes
  const root = nodes.find((n: any) => n.code === 'E200').id
  const team = nodes.find((n: any) => n.code === 'E211').id
  const user = (await api('/users?search=90001')).users[0].id

  await test.step('覆盖基础额度，并从成员列表发放额度', async () => {
    const department = nodes.find((n: any) => n.code === 'E210').id
    await api('/grants', { owner_type: 'org_node', owner_id: root, amount_microcents: 100 * usd })
    await api('/grants', { owner_type: 'org_node', source_org_node_id: root, owner_id: department, amount_microcents: 100 * usd })
    for (const amount of [60, 80]) {
      await api('/grants', { owner_type: 'org_node', owner_id: team, source_org_node_id: department, amount_microcents: amount * usd })
    }
    const grants = (await api('/grants?owner_type=org_node&owner_id=' + team)).grants
    expect(grants).toHaveLength(1)
    expect(grants[0].amount_microcents).toBe(80 * usd)
    await page.getByRole('tab', { name: '成员列表' }).click()
    const row = page.getByRole('row').filter({ hasText: '90001' })
    await expect(row.getByRole('button', { name: '加油包' })).toBeVisible()
    await row.getByRole('button', { name: '配额度' }).click()
    await modal.locator('#amount_usd').fill('50')
    const grant = page.waitForResponse(r => r.url().endsWith('/grants') && r.request().method() === 'POST')
    await modal.locator('.ant-modal-footer .ant-btn-primary').click()
    expect(await (await grant).json()).toMatchObject({ owner_id: user, amount_microcents: 50 * usd })
  })

  await test.step('发放和作废加油包', async () => {
    const topup = await api('/grants', {
      source_org_node_id: team, owner_type: 'user', owner_id: user, amount_microcents: 10 * usd,
      category: 'topup', valid_to: '2099-01-01T00:00:00',
    })
    expect(topup.status).toBe('active')
    await api('/grants/' + topup.id + '/void', {})
    const list = (await api('/grants?owner_type=user&owner_id=' + user)).grants
    expect(list.find((g: any) => g.id === topup.id).status).toBe('frozen')
  })

  await test.step('模型清单和预设', async () => {
    const models = '/model-access/users/' + user
    await api(models + '/models', { model: 'qwen3.5-plus' })
    const preset = await api('/model-access/presets', { name: 'Example' })
    await api('/model-access/presets/' + preset.id + '/items', { model: 'kimi-k2.5' })
    await api(models + '/apply-preset', { preset_id: preset.id })
    expect((await api(models + '/models')).models).toContain('kimi-k2.5')
  })

  expect((await api('/quotas/users/' + user)).remaining_microcents).toBe(50 * usd)
})

test('审计员能查账，不能管理组织、发放额度或更改配置', async ({ page, request }) => {
  const api = admin(request)
  const credentials = { username: 'audit-test', password: randomUUID() }
  const account = await api('/auditors', { ...credentials, display_name: 'Auditor' })
  const login = await api('/auth/login', credentials)
  const headers = { Authorization: 'Bearer ' + login.token }
  expect((await request.get(base + '/users', { headers })).status()).toBe(200)
  expect((await request.get(base + '/org/nodes', { headers })).status()).toBe(403)
  expect((await request.post(base + '/grants', { headers, data: {
    owner_type: 'user', owner_id: 'test', category: 'topup', amount_microcents: usd,
  } })).status()).toBe(403)
  await page.goto('/')
  await page.request.post(base + '/auth/login', {
    headers: { Origin: new URL(page.url()).origin, 'X-TokReef-Session': 'browser' }, data: credentials,
  })
  await page.reload()
  await expect(page.getByRole('menuitem', { name: '用量明细' })).toBeVisible()
  await expect(page.getByRole('menuitem', { name: /组织成员管理|系统配置|审计账户/ })).toHaveCount(0)
  await api('/auditors/' + account.id, { is_active: false }, 'PATCH')
  expect((await request.get(base + '/users', { headers })).status()).toBe(401)
})

test.describe('Quick setup', () => {
  test('confirm a monthly budget and model snapshot in English, inspect the balance in Chinese', async ({ page, request }) => {
    await page.goto('/')
    await page.evaluate(() => localStorage.setItem('tokreef_lang', 'en'))
    await page.reload()
    await page.getByRole('menuitem', { name: /Users$/ }).click()
    await page.getByRole('button', { name: 'Create User' }).click()
    const dialog = page.getByRole('dialog').first()
    await dialog.locator('#employee_id').fill('QuickSetup')
    await dialog.locator('#name').fill('Quick Setup')
    await dialog.locator('#email').fill('quick@example.com')
    await expect(dialog.getByText(/\$500.00/)).toBeVisible()
    await dialog.locator('.ant-modal-footer .ant-btn-primary').click()
    await expect(dialog.getByText(/Choose models and confirm/)).toBeVisible()
    await dialog.getByRole('checkbox', { name: /Confirm budget/ }).check()
    await dialog.locator('.ant-modal-footer .ant-btn-primary').click()
    const proof = page.getByRole('dialog').filter({ has: page.locator('input[type=password]') })
    await proof.locator('input[type=password]').fill(process.env.TOKREEF_TEST_PASSWORD!)
    const response = page.waitForResponse(r => r.url().endsWith('/admin/v1/users') && r.request().method() === 'POST')
    await proof.locator('.ant-btn-primary').click()
    const { id } = await (await response).json()
    const api = admin(request)
    expect((await api('/quotas/users/' + id)).remaining_microcents).toBe(500 * usd)
    expect((await api('/model-access/users/' + id + '/models')).models).toHaveLength(2)
    await page.evaluate(() => localStorage.setItem('tokreef_lang', 'zh'))
    await page.goto('/')
    await page.getByRole('menuitem', { name: '用户管理' }).click()
    await page.getByRole('row').filter({ hasText: 'QuickSetup' }).getByRole('button', { name: /详\s*情/ }).click()
    await expect(page.getByText('个人直发').first()).toBeVisible()
    await expect(page.getByText('可用余额')).toBeVisible()
  })
})

test('批量开通前预览人数和预算，重复导入不会叠加', async ({ page, request }) => {
  const api = admin(request)
  await page.goto('/')
  await page.getByRole('menuitem', { name: '用户管理' }).click()
  await page.getByRole('button', { name: '批量导入' }).click()
  const file = { name: 'team.csv', mimeType: 'text/csv',
    buffer: Buffer.from('employee_id,name,email\nBatchA,"Member, A",a@example.com\nBatchB,Member B,b@example.com\n') }
  for (const success of [2, 0]) {
    await page.locator('input[type=file]').setInputFiles(file)
    const dialog = page.getByRole('dialog')
    await expect(dialog.getByText(/最多 2 人.*1000.00/)).toBeVisible()
    await dialog.getByRole('checkbox', { name: /确认发放/ }).check()
    const imported = page.waitForResponse(r => r.url().endsWith('/users/import'))
    await dialog.getByRole('button', { name: '确认导入' }).click()
    expect((await (await imported).json()).success).toBe(success)
    await expect(dialog).toBeHidden()
  }
  const id = (await api('/users?search=BatchA')).users[0].id
  expect((await api('/quotas/users/' + id)).amount_microcents).toBe(500 * usd)
})

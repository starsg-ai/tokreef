import { test, expect } from './session'

test('手动添加的模型可修改输入输出价和清空缓存价格', async ({ page, request }) => {
  const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
  const name = 'cache-price-test'
  const stored = async () => {
    const { models } = await (await request.get('/admin/v1/models', { headers })).json()
    const model = models.find((m: any) => m.model_name === name)
    expect(model.currency).toBe('USD')
    return [
      model.input_price_per_million_tokens_cents,
      model.output_price_per_million_tokens_cents,
      model.cache_read_price_per_million_cents,
      model.cache_creation_5m_price_per_million_cents,
      model.cache_creation_1h_price_per_million_cents,
    ]
  }
  await page.goto('/')
  await page.getByRole('menuitem', { name: '模型管理' }).click()
  await page.getByRole('button', { name: /新增模型|创建模型|添加模型/ }).click()
  const create = page.getByRole('dialog')
  await create.locator('#model_name').fill(name)
  await create.locator('#input_price_dollars').fill('3')
  await create.locator('#output_price_dollars').fill('15')
  await create.locator('#cache_1h_dollars').fill('6')
  await create.locator('.ant-modal-footer .ant-btn-primary').click()
  const row = page.getByRole('row').filter({ hasText: name })
  await expect(row).toBeVisible()
  expect(await stored()).toEqual([300, 1500, null, null, 600])

  await row.getByRole('button', { name: /编\s*辑/ }).click()
  const edit = page.getByRole('dialog')
  await expect(edit.locator('#input_price_dollars')).toHaveValue('3.00')
  await expect(edit.locator('#output_price_dollars')).toHaveValue('15.00')
  await edit.locator('#input_price_dollars').fill('0')
  await edit.locator('#output_price_dollars').fill('12.34')
  await expect(edit.locator('#cache_1h_dollars')).toHaveValue('6.00')
  await expect(edit.locator('#cache_read_dollars')).toHaveValue('')
  await edit.locator('#cache_read_dollars').fill('0')
  await edit.locator('#cache_1h_dollars').fill('')
  await edit.locator('.ant-modal-footer .ant-btn-primary').click()
  await expect(edit).toBeHidden()
  expect(await stored()).toEqual([0, 1234, 0, null, null])
})

test('新建人民币模型，公开页按原币种显示价格', async ({ page, request }) => {
  const name = 'cny-price-test'
  await page.goto('/models')
  await page.getByRole('button', { name: '新增模型' }).click()
  const create = page.getByRole('dialog')
  await expect(create.getByRole('radio', { name: /USD/ })).toBeChecked()
  await create.getByRole('radio', { name: /CNY/ }).check()
  await expect(create.getByText('¥', { exact: true })).toHaveCount(5)
  await create.locator('#model_name').fill(name)
  await create.locator('#input_price_dollars').fill('1.25')
  await create.locator('#output_price_dollars').fill('0')
  await create.locator('#cache_read_dollars').fill('0.10')
  const saved = page.waitForResponse(r => r.request().method() === 'POST' && r.url().endsWith('/admin/v1/models'))
  await create.locator('.ant-modal-footer .ant-btn-primary').click()
  const { model } = await (await saved).json()
  expect(model).toMatchObject({ currency: 'CNY', cache_read_price_per_million_cents: 10 })
  const row = page.getByRole('row').filter({ hasText: name })
  await expect(row).toContainText('¥1.25')
  const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
  expect((await request.post('/admin/v1/models/' + model.id + '/enable', { headers })).ok()).toBeTruthy()
  try {
    await page.context().clearCookies()
    await page.goto('/models')
    await expect(page.getByRole('heading', { name: '可用模型' })).toBeVisible()
    await expect(row).toContainText('¥1.25')
    await expect(row).toContainText('¥0.00')
    await expect(page.getByRole('row').filter({ hasText: 'qwen3.5-plus' })).toContainText('$1.00')
  } finally {
    expect((await request.post('/admin/v1/models/' + model.id + '/disable', { headers })).ok()).toBeTruthy()
  }
})

test('停用且未使用的模型可纠正币种，清空旧价并重新填写', async ({ page, request }) => {
  const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
  const name = 'currency-correction'
  const created = await request.post('/admin/v1/models', { headers, data: {
    model_name: name, currency: 'CNY', input_price_per_million_tokens_cents: 100,
    output_price_per_million_tokens_cents: 200, cache_prices: {
      cache_read_price_per_million_cents: 10, cache_creation_5m_price_per_million_cents: 20,
      cache_creation_1h_price_per_million_cents: 30,
    },
  } })
  const path = '/admin/v1/models/' + (await created.json()).model.id
  await page.goto('/models')
  const row = page.getByRole('row').filter({ hasText: name })
  await row.getByRole('button', { name: /编\s*辑/ }).click()
  const edit = page.getByRole('dialog')
  await expect(edit.getByRole('radio', { name: /CNY/ })).toBeChecked()
  await edit.getByRole('radio', { name: /USD/ }).check()
  for (const field of ['input_price', 'output_price', 'cache_read', 'cache_5m', 'cache_1h']) {
    await expect(edit.locator('#' + field + '_dollars')).toHaveValue('')
  }
  const submit = edit.locator('.ant-modal-footer .ant-btn-primary')
  await submit.click()
  await expect(edit.locator('.ant-form-item-has-error')).toHaveCount(2)
  await edit.locator('#input_price_dollars').fill('1')
  await edit.locator('#output_price_dollars').fill('2')
  await edit.locator('#cache_5m_dollars').fill('0')
  const saved = page.waitForResponse(r => r.url().endsWith(path) && r.request().method() === 'PATCH')
  await submit.click()
  expect((await (await saved).json()).model).toMatchObject({
    currency: 'USD', input_price_per_million_tokens_cents: 100, output_price_per_million_tokens_cents: 200,
    cache_read_price_per_million_cents: null, cache_creation_5m_price_per_million_cents: 0,
    cache_creation_1h_price_per_million_cents: null, is_enabled: false,
  })
  await expect(row).toContainText('$1.00')
  await page.getByRole('row').filter({ hasText: 'qwen3.5-plus' }).getByRole('button', { name: /编\s*辑/ }).click()
  await expect(edit.getByRole('radio', { name: /CNY/ })).toBeDisabled()
})

test('编辑旧页面上的名称不会覆盖刚更新的缓存价格', async ({ page, request }) => {
  const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
  const name = 'cache-price-concurrent'
  const created = await request.post('/admin/v1/models', { headers, data: {
    model_name: name, input_price_per_million_tokens_cents: 100, output_price_per_million_tokens_cents: 200,
    cache_prices: { cache_creation_1h_price_per_million_cents: 200 },
  } })
  expect(created.ok()).toBeTruthy()
  const path = '/admin/v1/models/' + (await created.json()).model.id
  await page.goto('/')
  await page.getByRole('menuitem', { name: '模型管理' }).click()
  await page.getByRole('row').filter({ hasText: name }).getByRole('button', { name: /编\s*辑/ }).click()
  const edit = page.getByRole('dialog')
  await expect(edit.locator('#cache_1h_dollars')).toHaveValue('2.00')
  const other = await request.patch(path, { headers, data: {
    input_price_per_million_tokens_cents: 500,
    cache_prices: { cache_creation_1h_price_per_million_cents: 400 }, upstream_model_id: 'vendor/new',
  } })
  expect(other.ok()).toBeTruthy()
  await edit.locator('#display_name').fill('Renamed')
  const change = page.waitForRequest(r => r.method() === 'PATCH' && r.url().endsWith(path))
  await edit.locator('.ant-modal-footer .ant-btn-primary').click()
  expect((await change).postDataJSON()).toEqual({ display_name: 'Renamed' })
  await expect(edit).toBeHidden()
  const { models } = await (await request.get('/admin/v1/models', { headers })).json()
  expect(models.find((m: any) => m.model_name === name)).toMatchObject({
    input_price_per_million_tokens_cents: 500,
    display_name: 'Renamed', upstream_model_id: 'vendor/new', cache_creation_1h_price_per_million_cents: 400,
  })
})

for (const lang of ['en', 'zh']) {
  test('legacy model prices are editable in the original currency · ' + lang, async ({ page }) => {
    const en = lang === 'en'
    await page.addInitScript(language => localStorage.setItem('tokreef_lang', language), lang)
    const model = {
      id: 'mixed', model_name: 'mixed', currency: 'CNY',
      input_price_per_million_tokens_cents: 50, output_price_per_million_tokens_cents: 200,
      cache_read_price_per_million_cents: 0, cache_creation_5m_price_per_million_cents: 125,
      cache_creation_1h_price_per_million_cents: 200,
    }
    await page.route('**/admin/v1/models', route => route.fulfill({ json: { models: [model] } }))
    await page.route('**/admin/v1/models/mixed', route => route.fulfill({ json: { model } }))
    await page.goto('/')
    await page.getByRole('menuitem', { name: en ? 'Models' : '模型管理' }).click()
    await page.getByRole('row').filter({ hasText: 'mixed' }).getByRole('button', { name: en ? 'Edit' : /编\s*辑/ }).click()
    const edit = page.getByRole('dialog')
    await expect(edit.getByText('¥', { exact: true })).toHaveCount(5)
    await expect(edit.locator('#cache_read_dollars')).toBeEnabled()
    await expect(edit.locator('#cache_5m_dollars')).toBeEnabled()
    await edit.locator('#input_price_dollars').fill('1.25')
    await edit.locator('#cache_1h_dollars').fill('3')
    const patch = page.waitForRequest(r => r.method() === 'PATCH' && r.url().endsWith('/models/mixed'))
    await edit.locator('.ant-modal-footer .ant-btn-primary').click()
    expect((await patch).postDataJSON()).toEqual({
      expected_currency: 'CNY',
      input_price_per_million_tokens_cents: 125,
      cache_prices: { cache_creation_1h_price_per_million_cents: 300 },
    })
  })
}

import { test, expect } from './session'

test.use({ trace: 'off', screenshot: 'off' })
for (const lang of ['zh', 'en']) {
  test('unresolved calls require evidence and reauthentication · ' + lang, async ({ page }) => {
    const en = lang === 'en'
    await page.addInitScript(language => localStorage.setItem('tokreef_lang', language), lang)
    const url = '/admin/v1/settlement-intents'
    const item = {
      user_id: 'test-employee', request_id: 'case-uuid', model_name: 'sample', operation: 'chat',
      state: 'review', reason: 'expired', route_ref: 'test-route', gmt_create: 1800000000000,
    }
    let closed = false
    await page.route('**' + url + '**', async route => {
      const request = route.request()
      if (request.method() === 'POST') {
        expect(request.headers()['x-tokreef-proof']).toBeTruthy()
        expect(request.postDataJSON()).toEqual({ reference: 'CASE-42' })
        closed = true
        await route.fulfill({ json: { state: 'closed' } })
        return
      }
      await route.fulfill({ json: { records: closed ? [] : [item], total: closed ? 0 : 1 } })
    })
    await page.goto('/usage')
    await page.getByRole('button', { name: en ? 'Unresolved calls' : '未完成调用' }).click()
    await expect(page.getByText(en ? 'Lease expired' : '处理实例失联')).toBeVisible()
    await page.getByRole('button', { name: en ? 'Confirm unbilled' : '确认未收费' }).click()
    const submit = page.locator('.ant-modal .ant-modal-footer .ant-btn-primary')
    await expect(submit).toBeDisabled()
    await page.getByLabel(en ? 'Billing case ID' : '核对工单编号').fill('CASE-42')
    await submit.click()
    const proof = page.locator('.ant-modal-confirm')
    await proof.locator('input[type=password]').fill(process.env.TOKREEF_TEST_PASSWORD!)
    await proof.locator('.ant-btn-primary').click()
    await expect.poll(() => closed).toBe(true)
    await expect(page.getByText('test-employee')).toHaveCount(0)
  })
}

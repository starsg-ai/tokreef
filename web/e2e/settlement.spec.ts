import { test, expect } from './session'

for (const lang of ['en', 'zh']) {
  test('usage reconciliation and review filter · ' + lang, async ({ page }) => {
    await page.addInitScript(language => localStorage.setItem('tokreef_lang', language), lang)
    const en = lang === 'en'
    const review = en ? 'Needs review' : '待核对'
    const records = [
      { id: 'a', model_name: 'A', settlement_status: 'review', settlement_reason: 'no_grant', due_usd_microcents: 100, debited_usd_microcents: 0 },
      { id: 'b', model_name: 'B', settlement_status: 'historical' },
      { id: 'c', model_name: 'C', settlement_status: 'settled', due_usd_microcents: 70, debited_usd_microcents: 70, overage_usd_microcents: 10 },
    ]
    await page.route(/\/admin\/v1\/usage(?:\?|$)/, route => {
      const filter = new URL(route.request().url()).searchParams.get('settlement_status')
      const data = records.filter(r => !filter || r.settlement_status === filter)
      return route.fulfill({ json: { records: data, total: data.length } })
    })
    await page.goto('/usage')
    await expect(page.getByText(en ? 'Historical · unverified' : '历史未核验')).toBeVisible()
    await expect(page.getByText('0.00000010')).toBeVisible()
    await page.getByRole('combobox', { name: en ? 'Settlement' : '结算状态' }).click()
    await page.locator('.ant-select-item-option-content').filter({ hasText: review }).first().click()
    await page.getByRole('button', { name: en ? 'Query' : /查\s*询/ }).click()
    await expect(page.locator('tr[data-row-key]')).toHaveCount(1)
    await expect(page.getByText(en ? 'No eligible grant' : '无有效额度')).toBeVisible()
    await expect(page.getByText('0.00000100')).toBeVisible()
  })
}

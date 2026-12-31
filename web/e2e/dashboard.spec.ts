import { test, expect } from './session'
import type { Page } from '@playwright/test'

async function dashboard(page: Page, counts: number[], models: number[], lang = 'zh') {
  await page.addInitScript(language => localStorage.setItem('tokreef_lang', language), lang)
  await page.route('**/admin/v1/stats/trends**', route => route.fulfill({
    json: { data_points: counts.flatMap((requests, i) => requests < 0 ? [] : [{
      timestamp: new Date(Date.UTC(2026, 0, i + 1)).toISOString().slice(0, 10), requests,
    }]) },
  }))
  await page.route('**/admin/v1/stats/models**', route => route.fulfill({
    json: { models: models.map((total_requests, i) => ({
      model_name: i < 4 ? ['Atlas Pro', 'Orion', 'Atlas Mini', 'Nova'][i] : '长模型名称'.repeat(12) + i,
      total_requests,
    })) },
  }))
  await page.goto('/')
}

test('daily values and model shares stay accessible at each dashboard width', async ({ page }) => {
  await dashboard(page, [3, 7, -1, 5, 11, 15, 10, 14], [43, 32, 19, 6])
  const slider = page.getByRole('slider', { name: '请求趋势' })
  await expect(slider).toBeVisible()
  await expect(slider.locator('path[fill="none"]')).toHaveCount(2)
  await slider.focus()
  await slider.press('Home')
  await expect(slider).toHaveAttribute('aria-valuetext', '2026-01-01 · 3')
  await slider.press('ArrowRight')
  await slider.press('ArrowRight')
  await expect(slider).toHaveAttribute('aria-valuetext', '2026-01-04 · 5')
  await slider.press('End')
  await expect(page.locator('.tokreef-trend-value')).toHaveText('2026-01-08 · 14')
  const legend = page.getByRole('group', { name: '模型使用分布' })
  const model = legend.getByRole('button', { name: /Atlas Mini/ })
  await model.focus()
  await model.press('Enter')
  await expect(model).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('.tokreef-ring-center')).toContainText('19%')
  await model.press('Escape')
  await expect(page.locator('.tokreef-ring-center')).toContainText('100')
  for (const width of [1440, 768, 375]) {
    await page.setViewportSize({ width, height: 950 })
    await expect.poll(async () => page.locator('.tokreef-distribution, .tokreef-trend').evaluateAll(charts =>
      charts.every(c => c.getBoundingClientRect().right <= window.innerWidth && c.scrollWidth <= c.clientWidth + 1)
    )).toBe(true)
  }
})

test('one day, zeros, tiny shares, many models and long names', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 920 })
  await dashboard(page, [0], [9999999, 1, ...Array(18).fill(0)], 'en')
  await expect(page.getByRole('slider')).toHaveAttribute('aria-valuetext', '2026-01-01 · 0')
  const legend = page.locator('.tokreef-legend button')
  await expect(legend).toHaveCount(20)
  await expect(legend.nth(1)).toContainText('<0.1%')
  await legend.last().click()
  await expect(legend.last()).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('.tokreef-ring-center')).toContainText('0%')
  await expect(page.locator('.tokreef-chart-table').last().locator('tbody tr')).toHaveCount(20)
  await expect(page.locator('.tokreef-ring svg')).not.toHaveAttribute('viewBox', /NaN/)
})

test('empty dashboard uses translated placeholders', async ({ page }) => {
  await dashboard(page, [], [], 'en')
  await expect(page.getByText('No request data')).toBeVisible()
  await expect(page.getByText('No model requests')).toBeVisible()
})

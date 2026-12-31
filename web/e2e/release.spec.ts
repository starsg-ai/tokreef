import { test, expect } from './session'
import { readFileSync } from 'node:fs'

const { version } = JSON.parse(readFileSync(new URL('../package.json', import.meta.url), 'utf8'))

for (const lang of ['en', 'zh']) {
  test('manual matches distribution and deployment defaults · ' + lang, async ({ page }) => {
    await page.addInitScript(value => localStorage.setItem('tokreef_lang', value), lang)
    await page.goto('/manual')
    await expect(page).toHaveTitle('TokReef')
    await expect(page.locator('aside').getByText('TokReef', {exact:true})).toBeVisible()
    await expect(page.getByText('TokReef v' + version, { exact: true })).toBeAttached()
    const manual = page.locator('body')
    for (const text of ['tokreef-local:' + version, 'TOKREEF_SSO_CALLER_SHA256', 'X-TokReef-Service-Token',
      'TOKREEF_METRICS_TOKEN_SHA256', 'migrate', 'doctor', 'deploy/kubernetes.yaml',
      '127.0.0.1:8080/health', '127.0.0.1:8081/health', '/app/tokreef init-master-key',
      'WorkingDirectory=/var/lib/tokreef', 'TOKREEF_KEY_DIR=/etc/tokreef/keys']) {
      await expect(manual).toContainText(text)
    }
    await expect(manual).toContainText(lang === 'zh' ? '最多单列 256 个模型' : 'Up to 256 models')
    await expect(manual).toContainText('__other__')
    await expect(manual).toContainText('tokreef_review_round_seconds')
    await expect(manual).not.toContainText(/:8082|All rights reserved|about\.quickDeploy/)
    await expect(page.locator('a[href="/legal/third-party"]').first()).toHaveText(lang === 'zh' ? '第三方声明' : 'Third-party notices')
  })
}

test('TokReef wordmark and login page use the same product name on desktop and mobile', async ({ browser, baseURL }) => {
  const page = await browser.newPage({ baseURL, storageState: { cookies: [], origins: [] } })
  try {
    await page.goto('/login')
    await expect(page).toHaveTitle('TokReef')
    await expect(page.getByRole('heading', { name: 'TokReef', exact: true })).toBeVisible()
    await page.setViewportSize({ width: 390, height: 844 })
    await expect(page.locator('.login-mobile-brand')).toHaveText('TokReef')
    await expect(page.locator('.login-mobile-brand')).toBeVisible()
  } finally {
    await page.close()
  }
})

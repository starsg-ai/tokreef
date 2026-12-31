import { test, expect, proof } from './session'

for (const lang of ['en', 'zh']) {
  test('prompt protection defaults and per-model overrides · ' + lang, async ({ page, request }) => {
    const en = lang === 'en'
    const name = 'guard-' + lang
    const config = '/admin/v1/system-config'
    const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
    await page.addInitScript(language => localStorage.setItem('tokreef_lang', language), lang)
    await page.goto('/')
    await page.getByRole('menuitem', { name: en ? 'System Config' : '系统配置' }).click()
    await page.getByRole('tab', { name: en ? 'Security' : '安全防护' }).click()
    const toggle = page.locator('#anti_distillation_enabled')
    await expect(toggle).toBeChecked()
    await toggle.click()
    const saved = page.waitForResponse(r => r.url().endsWith(config) && r.request().method() === 'PUT')
    await page.getByRole('tabpanel').getByRole('button', { name: en ? 'Save' : /保\s*存/ }).click()
    const confirm = page.getByRole('dialog').filter({ has: page.locator('input[type=password]') })
    await confirm.locator('input[type=password]').fill(process.env.TOKREEF_TEST_PASSWORD!)
    await confirm.locator('.ant-btn-primary').click()
    try {
      expect((await (await saved).json()).config.security.anti_distillation_enabled).toBe(false)
      await page.getByRole('menuitem', { name: en ? 'Models' : '模型管理' }).click()
      await page.getByRole('button', { name: en ? 'Create Model' : '新增模型' }).click()
      const dialog = page.getByRole('dialog')
      await dialog.locator('#model_name').fill(name)
      await dialog.locator('#input_price_dollars').fill('1')
      await dialog.locator('#output_price_dollars').fill('3')
      await expect(dialog.getByRole('radio', { name: en ? /Inherit/ : /跟随全局/ })).toBeChecked()
      await dialog.getByText(en ? 'Force on' : '强制开启').click()
      await dialog.locator('.ant-modal-footer .ant-btn-primary').click()
      const row = page.getByRole('row').filter({ hasText: name })
      await expect(row).toContainText(en ? 'Enabled · Override' : '已启用 · 独立')
      await row.getByRole('button', { name: en ? 'Edit' : /编\s*辑/ }).click()
      await dialog.getByText(en ? /Inherit/ : /跟随全局/).click()
      await dialog.locator('.ant-modal-footer .ant-btn-primary').click()
      await expect(row).toContainText(en ? 'Disabled · Global' : '已停用 · 全局')
      const result = await (await request.get('/admin/v1/models', { headers })).json()
      expect(result.models.find((m: any) => m.model_name === name).prompt_guard_policy).toBe('inherit')
    } finally {
      const restored = await request.put(config, {
        headers: await proof(request, config), data: { security: { anti_distillation_enabled: true } },
      })
      expect(restored.ok()).toBeTruthy()
    }
  })
}

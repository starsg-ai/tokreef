import { test as base, expect } from '@playwright/test'

export const test = base.extend({
  page: async ({ page, baseURL }, use) => {
    const response = await page.request.post('/admin/v1/auth/login', {
      headers: { Origin: baseURL!, 'X-TokReef-Session': 'browser' },
      data: { username: 'admin', password: process.env.TOKREEF_TEST_PASSWORD },
    })
    expect(response.ok()).toBeTruthy()
    expect((await response.json()).token).toBeUndefined()
    await use(page)
  },
})
export { expect }
export type { APIRequestContext } from '@playwright/test'

export async function proof(request: import('@playwright/test').APIRequestContext, path: string, method = 'PUT') {
  const headers = { Authorization: 'Bearer ' + process.env.TOKREEF_TEST_TOKEN }
  const res = await request.post('/admin/v1/auth/confirm', { headers, data: { method, path, password: process.env.TOKREEF_TEST_PASSWORD } })
  expect(res.status()).toBe(200)
  return { ...headers, 'X-TokReef-Proof': (await res.json()).proof }
}

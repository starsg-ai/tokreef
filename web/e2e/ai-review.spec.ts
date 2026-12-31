import { test, expect, proof } from './session'
import { createServer } from 'node:http'
import { once } from 'node:events'

for (const lang of ['zh','en']) {
  test('AI reviewer setup, redaction, preview and daily totals · ' + lang, async ({ page, request }) => {
    const en = lang === 'en'
    let calls = 0
    let sent = ''
    const server = createServer(async (req,res) => {
      calls++
      sent = ''
      for await (const chunk of req) sent += chunk.toString()
      res.setHeader('Content-Type','application/json')
      if (req.url === '/v1/chat/completions') {
        res.end(JSON.stringify({ choices: [{ message: { content: '{"decision":"allow"}' } }], usage: {prompt_tokens:10,completion_tokens:1} }))
        return
      }
      res.end(JSON.stringify({ answers: { distillation: { type:'choice', choice:'allow', probabilities:{allow:0.95,block:0.01,unclear:0.04} } }, usage:{input_tokens:10,output_tokens:1} }))
    })
    server.listen(0,'127.0.0.1')
    await once(server,'listening')
    const path='/admin/v1/system-config'
    const headers={Authorization:'Bearer '+process.env.TOKREEF_TEST_TOKEN}
    const original=(await (await request.get(path,{headers})).json()).config.review
    const confirm=async () => {
      const dialog=page.getByRole('dialog').filter({has:page.locator('input[type=password]')})
      await dialog.locator('input[type=password]').fill(process.env.TOKREEF_TEST_PASSWORD!)
      await dialog.locator('.ant-btn-primary').click()
    }
    try {
      const addr=server.address()
      if (!addr || typeof addr==='string') throw Error('No local port')
      await page.addInitScript(l=>localStorage.setItem('tokreef_lang',l),lang)
      await page.goto('/')
      await page.getByRole('menuitem',{name:en?'System Config':'系统配置'}).click()
      await page.getByRole('tab',{name:en?'Security':'安全防护'}).click()
      await expect(page.getByText(en ? /as a security boundary/ : /不能作为严格的安全边界/)).toBeVisible()
      await expect(page.getByRole('radio',{name:en?'Observe':'观察模式'})).toBeChecked()
      await expect(page.getByText(en ? /Observe is the default/ : /未指定执行策略时默认观察/)).toBeVisible()
      await page.getByRole('radio',{name:en?'Enforce':'拦截模式'}).check()
      await page.getByText(en?'Hybrid':'混合审核',{exact:true}).click()
      const privacy = page.getByRole('radio', {name: en ? 'Privacy first' : '隐私优先'})
      const review = page.getByRole('radio', {name: en ? 'Review first' : '审核优先'})
      await expect(privacy).toBeChecked()
      await review.check()
      await expect(page.getByText(en ? /long passphrases and short passwords embedded in longer sentences/ : /长口令及长句中的短密码/)).toBeVisible()
      await expect(page.getByLabel(en?'Concurrent review calls':'审核服务并发上限')).toHaveValue('32')
      await page.getByLabel(en?'Queued review calls':'审核排队上限').fill('72')
      await page.getByPlaceholder(en?'Model':'模型',{exact:true}).fill('local-review')
      await page.getByPlaceholder('https://…').fill('http://127.0.0.1:'+addr.port)
      await page.getByPlaceholder('API Key',{exact:true}).fill('mock-value')
      const save=page.waitForResponse(r=>r.url().endsWith(path)&&r.request().method()==='PUT')
      await page.getByRole('button',{name:en?'Save':/保\s*存/}).click()
      await confirm()
      const saved=await save
      expect(saved.ok()).toBeTruthy()
      const cfg=await saved.json()
      expect(cfg.config.review.primary.api_key).toBe('••••••••')
      expect(cfg.config.review).toMatchObject({mode:'hybrid',enforcement:'enforce',redaction:'review_first',max_inflight:32,queue_capacity:72,total_ms:10000,max_calls:64})
      expect(cfg.config.review.primary).toMatchObject({protocol:'openai',timeout_ms:3000,max_bytes:131072})
      await page.getByPlaceholder(en?'Enter a non-sensitive sample':'输入不含敏感信息的试判样本').fill('hello')
      await page.getByRole('button',{name:en?'Review sample':'试判样本'}).click()
      await confirm()
      await expect(page.getByText(/openai:local-review/)).toBeVisible()
      await expect(page.getByText(en ? /TokReef session credentials/ : /TokReef 会话凭据/)).toBeVisible()
      await page.reload()
      await page.getByRole('tab',{name:en?'Security':'安全防护'}).click()
      await expect(review).toBeChecked()
      const before = calls
      const sessionSample = 'a1b2'.repeat(16)
      const sample = [
        'def login(user: str, password: str = None)',
        'password: "these six ordinary words describe my request"',
        'DB_PASSWORD="synthetic example only"',
        'X-TokReef-Proof: ' + sessionSample,
        'X-TokReef-CSRF: ' + sessionSample,
        'tokreef_session=' + sessionSample + '; tokreef_handoff=' + sessionSample,
        'keep this sentence',
      ]
      await page.getByPlaceholder(en?'Enter a non-sensitive sample':'输入不含敏感信息的试判样本').fill(sample.join('\n'))
      await page.getByRole('button',{name:en?'Review sample':'试判样本'}).click()
      await confirm()
      await expect(page.getByRole('status').filter({hasText:'openai:local-review'})).toBeVisible()
      expect(calls).toBe(before + 1)
      expect(sent).toContain('def login(user: str, password: str = None)')
      expect(sent).toContain('these six ordinary words describe my request')
      expect(sent).toContain('[REDACTED]')
      expect(sent).not.toContain('synthetic example only')
      expect(sent).not.toContain(sessionSample)
      expect(sent).toContain('keep this sentence')
      await privacy.check()
      const privateResponse = page.waitForResponse(r => r.url().endsWith('/review-test'))
      await page.getByRole('button',{name:en?'Review sample':'试判样本'}).click()
      await confirm()
      expect((await privateResponse).ok()).toBeTruthy()
      expect(sent).not.toContain('these six ordinary words')
      expect(sent).not.toContain('synthetic example only')
      expect(sent).not.toContain(sessionSample)
      expect(sent).toContain('keep this sentence')
      await page.goto('/')
      await page.getByRole('button',{name:en?/Load \(today/:/查询（默认今天/}).click()
      await expect(page.getByRole('row').filter({hasText:'openai:local-review'}).first()).toContainText('[preview]')
    } finally {
      const reset=await request.put(path,{headers:await proof(request,path),data:{review:original}})
      server.close()
      expect(reset.ok()).toBeTruthy()
    }
  })
}

for (const lang of ['zh', 'en']) {
  test('observation counts exclude skips, errors and preview · ' + lang, async ({ page }) => {
    const en = lang === 'en'
    await page.addInitScript(l => localStorage.setItem('tokreef_lang', l), lang)
    const totals = {
      requests: 6, allowed: 4, blocked: 1, failures: 1, observed_requests: 4, would_block: 1, skipped_requests: 2,
      calls: 6, input_tokens: 100, output_tokens: 10, duration_ms: 1000, cost_usd_microcents: 123,
    }
    await page.route('**/admin/v1/review-stats*', route => route.fulfill({json: {rows: [
      { day: '2026-12-28', model: 'sample', reviewer: 'jev:review', totals },
      { day: '2026-12-28', model: '[preview]', reviewer: 'jev:review', totals: {...totals, would_block: 3} },
      { day: '2026-12-28', model: 'empty', reviewer: 'local', totals: {...totals, observed_requests: 0, would_block: 0, skipped_requests: 0} },
    ]}}))
    await page.goto('/')
    await page.getByRole('button',{name:en?/Load \(today/:/查询（默认今天/}).click()
    await expect(page.getByText(en?'Would block 1':'本应拦截 1',{exact:true})).toBeVisible()
    await expect(page.getByText(en?'Would-block rate 25.00%':'本应拦截率 25.00%',{exact:true})).toBeVisible()
    await expect(page.getByText(en?'Skipped reviews 2':'跳过审核 2',{exact:true})).toBeVisible()
    await expect(page.getByRole('row').filter({hasText:'sample'})).toContainText('25.00%')
    await expect(page.getByRole('row').filter({hasText:'empty'})).toContainText('—')
  })
}

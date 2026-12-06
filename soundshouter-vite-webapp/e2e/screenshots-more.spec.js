// Screenshots: bosses, searchable categories, "Meine Uploads", ticker event (only with E2E_SCREENSHOTS=<dir>).
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET, toneWav } from './fixtures.js'

const dir = process.env.E2E_SCREENSHOTS
const prefix = process.env.E2E_SCREENSHOTS_PREFIX ?? ''
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')
const shot = (target, name, opts = {}) => target.screenshot({ path: `${dir}/${prefix}${name}.png`, caret: 'hide', ...opts })

test('bosses, combobox, my uploads, ticker', async ({ browser, request }) => {
  test.setTimeout(120_000)
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 })
  await context.addInitScript(() => localStorage.setItem('soundshouter.nick', 'Anna'))
  const page = await context.newPage()

  // bosses
  await page.goto('/#keller')
  const canvas = page.getByTestId('keller-host').locator('ml-game canvas')
  await expect(canvas).toBeVisible()
  for (const [kind, wait] of [['router', 1200], ['drucker', 2400], ['captcha', 1500], ['update', 1500]]) {
    await page.evaluate(k => {
      const g = document.querySelector('ml-game').game, S = g.state()
      S.p.hp = S.p.max = 6; S.p.inv = 99; S.shots.length = 0
      S.p.x = 160; S.p.y = 200
      const b = g.spawnBoss(k)
      if (k === 'update') g.damage(b, b.max * 0.4)
    }, kind)
    await page.waitForTimeout(wait)
    await shot(canvas, `boss-${kind}`)
  }

  // upload with the searchable choice
  await page.goto('/#upload')
  await page.reload()
  await page.locator('#upload-files').setInputFiles([
    { name: 'fanfare.wav', mimeType: 'audio/wav', buffer: toneWav(1.5) },
    { name: 'tusch.wav', mimeType: 'audio/wav', buffer: toneWav(1) },
  ])
  await expect(page.locator('li[data-file] canvas')).toHaveCount(2)
  const sub = page.locator('#sub-1')
  await sub.click(); await sub.fill('o')
  await page.waitForTimeout(200)
  await shot(page, 'combo-upload-desktop', { clip: { x: 0, y: 150, width: 1440, height: 750 } })
  await sub.fill('starw'); await sub.press('Enter')
  const cat2 = page.locator('#cat-2')
  await cat2.click(); await cat2.fill('Spr')
  await page.waitForTimeout(200)
  await shot(page, 'combo-new-entry', { clip: { x: 0, y: 150, width: 1440, height: 750 } })
  await cat2.press('Escape')
  await page.getByRole('button', { name: 'Kategorie für alle übernehmen' }).first().click()
  await page.getByRole('button', { name: /Sounds hochladen/ }).click()
  await expect(page.getByText('+2 HOCHGELADEN')).toBeVisible()

  // approve one, reject one → "Meine Uploads"
  const list = await (await request.get('/api/v1/admin/uploads', { headers: { 'X-Admin-Secret': ADMIN_SECRET } })).json()
  const f = list.find(u => u.name === 'fanfare'), t = list.find(u => u.name === 'tusch')
  await request.post(`/api/v1/admin/uploads/${f.id}/approve`, { headers: { 'X-Admin-Secret': ADMIN_SECRET } })
  await request.delete(`/api/v1/admin/uploads/${t.id}`, { headers: { 'X-Admin-Secret': ADMIN_SECRET } })
  await page.reload()
  const mine = page.getByRole('heading', { name: /Meine Uploads/ })
  await mine.scrollIntoViewIfNeeded()
  await expect(page.locator('[data-my-upload="fanfare"] [data-testid=my-upload-status]')).toHaveText('FREIGEGEBEN')
  await page.locator('#upload-files').setInputFiles([{ name: 'neu.wav', mimeType: 'audio/wav', buffer: toneWav(1) }])
  await page.locator('#cat-1').fill('Games')
  await page.getByRole('button', { name: /Hochladen/ }).click()
  await expect(page.locator('[data-my-upload="neu"]')).toBeVisible()
  await page.locator('section[aria-labelledby=my-uploads-title]').scrollIntoViewIfNeeded()
  await shot(page.locator('section[aria-labelledby=my-uploads-title]'), 'my-uploads')

  // mobile combobox
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/#upload'); await page.reload()
  await page.locator('#upload-files').setInputFiles([{ name: 'handy.wav', mimeType: 'audio/wav', buffer: toneWav(1) }])
  await expect(page.locator('li[data-file] canvas')).toHaveCount(1)
  await page.locator('#cat-1').click(); await page.locator('#cat-1').fill('e')
  await page.waitForTimeout(400)
  await shot(page, 'combo-mobile')

  // ticker: an event running alone over the hidden loop
  await page.setViewportSize({ width: 1440, height: 900 })
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  await new Promise(r => setTimeout(r, 1100))
  await request.post('/api/v1/play/1', { headers: { 'X-Nick': 'Ben' } })
  await expect(page.locator('[data-testid=ticker] [data-run]')).toHaveCount(1)
  await page.waitForTimeout(9000)
  await shot(page, 'ticker-event', { clip: { x: 0, y: 0, width: 1440, height: 120 } })
  await context.close()
})

// Screenshots: jump'n'run hearts and game over, footer link (only with E2E_SCREENSHOTS=<dir>).
import { test, expect } from '@playwright/test'

const dir = process.env.E2E_SCREENSHOTS
const prefix = process.env.E2E_SCREENSHOTS_PREFIX ?? ''
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')
const shot = (target, name, opts = {}) => target.screenshot({ path: `${dir}/${prefix}${name}.png`, caret: 'hide', ...opts })

test('hearts, game over, footer link', async ({ browser }) => {
  const context = await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 })
  await context.addInitScript(() => localStorage.setItem('soundshouter.nick', 'Pechvogel'))
  const page = await context.newPage()
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  await page.mouse.move(0, 400)
  await shot(page, 'footer-link', { clip: { x: 0, y: 820, width: 1440, height: 80 } })
  for (let i = 0; i < 5; i++) await page.getByRole('button', { name: /Soundshouter-Logo/ }).click()
  const canvas = page.getByRole('dialog', { name: 'Treffpunkt' }).locator('ml-game canvas')
  await expect(canvas).toBeVisible()
  await canvas.click()
  await page.evaluate(() => { const g = document.querySelector('ml-game').game; g.drink(); g.fall() })
  await page.waitForTimeout(1500)
  await shot(canvas, 'treff-hearts')
  await page.evaluate(() => document.querySelector('ml-game').game.fall())
  await page.waitForTimeout(1000)
  await page.evaluate(() => document.querySelector('ml-game').game.fall())
  await page.waitForTimeout(600)
  await shot(page.getByRole('dialog', { name: 'Treffpunkt' }), 'treff-gameover')
  await context.close()
})

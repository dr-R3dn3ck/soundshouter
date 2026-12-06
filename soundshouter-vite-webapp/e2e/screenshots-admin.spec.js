// Screenshots: admin manages approved sounds (only with E2E_SCREENSHOTS=<dir>).
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET } from './fixtures.js'

const dir = process.env.E2E_SCREENSHOTS
const prefix = process.env.E2E_SCREENSHOTS_PREFIX ?? ''
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')
const shot = (target, name, opts = {}) => target.screenshot({ path: `${dir}/${prefix}${name}.png`, caret: 'hide', ...opts })

test('admin sounds', async ({ browser, request }) => {
  const page = await (await browser.newContext({ viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2 })).newPage()
  await page.goto('/#admin')
  await page.locator('#admin-secret').fill(ADMIN_SECRET)
  await page.getByRole('button', { name: /Anmelden/ }).click()
  await page.getByRole('tab', { name: 'Freigegebene Sounds' }).click()
  await page.locator('[data-admin-sound=yoda]').getByRole('button', { name: 'Zurückziehen' }).click()
  await expect(page.locator('[data-admin-sound=yoda]')).toContainText('ZURÜCKGEZOGEN')
  await page.mouse.move(0, 0)
  await shot(page, 'admin-sounds')
  await page.locator('[data-admin-sound=intro]').getByRole('button', { name: 'Bearbeiten' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.locator('canvas')).toBeVisible()
  await dialog.locator('input[id^=start-edit-]').fill('0.4'); await dialog.locator('input[id^=start-edit-]').press('Tab')
  await dialog.locator('input[id^=end-edit-]').fill('1.4'); await dialog.locator('input[id^=end-edit-]').press('Tab')
  await shot(dialog, 'admin-trim')
  await page.keyboard.press('Escape')
  await page.getByRole('button', { name: 'Abbrechen' }).click()
  await page.getByRole('checkbox', { name: 'coin auswählen' }).check()
  await page.getByRole('checkbox', { name: 'shotgun auswählen' }).check()
  await page.locator('#bulk-category').fill('Gam')
  await page.waitForTimeout(200)
  await page.evaluate(() => window.scrollTo(0, 0))
  await shot(page, 'admin-bulk')
  await page.locator('#bulk-category').press('Escape')
  await page.getByRole('tab', { name: 'Kategorien' }).click()
  await expect(page.locator('[data-admin-category=Movies]')).toBeVisible()
  await shot(page, 'admin-categories')
})


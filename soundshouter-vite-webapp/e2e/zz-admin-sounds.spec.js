// Admin manages approved sounds: withdraw (disappears live elsewhere), restore, trim. Runs last.
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET } from './fixtures.js'

test('admin withdraws a sound (gone live in another browser), restores it and trims another to 1 s', async ({ browser }) => {
  const admin = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage()
  const other = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage()
  const errors = []
  for (const p of [admin, other]) p.on('pageerror', e => errors.push(e.message))
  await other.goto('/')
  await expect(other.locator('tbody tr').filter({ hasText: 'yoda' })).toHaveCount(1)

  await admin.goto('/#admin')
  await admin.locator('#admin-secret').fill(ADMIN_SECRET)
  await admin.getByRole('button', { name: /Anmelden/ }).click()
  await admin.getByRole('tab', { name: 'Freigegebene Sounds' }).click()
  await admin.locator('#admin-sound-search').fill('yoda')
  const yoda = admin.locator('[data-admin-sound=yoda]')
  await expect(yoda).toHaveCount(1)
  await yoda.getByRole('button', { name: 'Zurückziehen' }).click()
  await expect(yoda).toContainText('ZURÜCKGEZOGEN')

  // the other browser loses it without reloading
  await expect(other.locator('tbody tr').filter({ hasText: 'yoda' })).toHaveCount(0)
  await yoda.getByRole('button', { name: 'Wiederherstellen' }).click()
  await expect(other.locator('tbody tr').filter({ hasText: 'yoda' })).toHaveCount(1)

  // trim "intro" (2 s) to 1 s
  await admin.locator('#admin-sound-search').fill('intro')
  const intro = admin.locator('[data-admin-sound=intro]')
  await expect(intro).toContainText('2.00 s')
  await intro.getByRole('button', { name: 'Bearbeiten' }).click()
  const dialog = admin.getByRole('dialog')
  await expect(dialog.locator('canvas')).toBeVisible()
  // the fields are found by prefix (their ids contain the internal sound id)
  const start = dialog.locator('input[id^=start-edit-]'), end = dialog.locator('input[id^=end-edit-]')
  await start.fill('0.5'); await start.press('Tab')
  await end.fill('1.5'); await end.press('Tab')
  await dialog.getByRole('button', { name: 'Speichern' }).click()
  await expect(intro).toContainText('1.00 s')
  await expect(intro).toContainText('ZUGESCHNITTEN')

  // still playable
  await other.reload()
  const row = other.locator('tbody tr').filter({ hasText: 'intro' })
  const played = other.waitForResponse(r => r.url().includes('/api/v1/play/') && r.request().method() === 'POST')
  await row.getByRole('button', { name: /SHOUT/ }).click()
  expect((await played).status()).toBe(200)
  expect(errors).toEqual([])
})

test('admin moves a sound to another category; another browser sees it there live', async ({ browser }) => {
  const admin = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage()
  const other = await (await browser.newContext({ viewport: { width: 1280, height: 900 } })).newPage()
  await other.goto('/')
  const coin = other.locator('tbody tr').filter({ hasText: 'coin' })
  await expect(coin.locator('.ml-tag').first()).toHaveText('Games')

  await admin.goto('/#admin')
  await admin.locator('#admin-secret').fill(ADMIN_SECRET)
  await admin.getByRole('button', { name: /Anmelden/ }).click()
  await admin.getByRole('tab', { name: 'Freigegebene Sounds' }).click()
  await admin.locator('#admin-sound-search').fill('coin')
  await admin.getByRole('checkbox', { name: 'coin auswählen' }).check()
  const bar = admin.getByTestId('bulk-bar')
  await bar.locator('#bulk-category').fill('Movies')
  await bar.locator('#bulk-category').press('Escape')
  await bar.getByRole('button', { name: 'Für Auswahl setzen' }).click()
  await expect(admin.getByText('1 Sounds jetzt in „Movies“.')).toBeVisible()

  await expect(coin.locator('.ml-tag').first()).toHaveText('Movies') // live, no reload

  // the categories tab lists the categories
  await admin.getByRole('tab', { name: 'Kategorien' }).click()
  await expect(admin.locator('[data-admin-category=Movies]')).toBeVisible()
})

// Screenshots of favourites, upload and admin (only with E2E_SCREENSHOTS=<dir>).
// Run alone: it uploads files, which the regular upload test does not expect.
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET, ALL_NAMES, toneWav } from './fixtures.js'

const dir = process.env.E2E_SCREENSHOTS
const prefix = process.env.E2E_SCREENSHOTS_PREFIX ?? ''
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')
const shot = (page, name, opts = {}) =>
  page.screenshot({ path: `${dir}/${prefix}${name}.png`, animations: 'disabled', caret: 'hide', ...opts })

async function favourite(page, names) {
  await page.goto('/')
  await expect(page.locator('tbody tr')).toHaveCount(ALL_NAMES.length)
  for (const n of names) await page.getByRole('button', { name: `Favorit: ${n}`, exact: true }).click()
}

test('favourites desktop and mobile', async ({ page }) => {
  await page.setViewportSize({ width: 1440, height: 900 })
  await favourite(page, ['vader', 'coin', 'shotgun'])
  await page.mouse.move(0, 0)
  await page.evaluate(() => window.scrollTo(0, 0))
  await shot(page, 'feat-favorites-desktop')
  await page.locator('aside#logo-sidebar li').first().click()
  await shot(page, 'feat-favorites-filtered')
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/')
  await expect(page.locator('tbody tr')).toHaveCount(ALL_NAMES.length)
  await shot(page, 'feat-favorites-mobile')
})

async function fillUpload(page) {
  await page.goto('/#upload')
  await page.reload()
  await page.locator('#upload-files').setInputFiles([
    { name: 'laser_shot.wav', mimeType: 'audio/wav', buffer: toneWav(3) },
    { name: 'airhorn.wav', mimeType: 'audio/wav', buffer: toneWav(2) },
  ])
  await expect(page.locator('li[data-file] canvas')).toHaveCount(2)
  await page.locator('#name-1').fill('Laser')
  await page.locator('#start-1').fill('0.5'); await page.locator('#start-1').press('Tab')
  await page.locator('#end-1').fill('1.6'); await page.locator('#end-1').press('Tab')
  await page.locator('#upload-category').fill('Sci-Fi')
}

test('upload and admin', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await fillUpload(page)
  await shot(page, 'feat-upload-mobile')
  await page.locator('li[data-file]').first().scrollIntoViewIfNeeded()
  await shot(page, 'feat-upload-mobile-trim')

  await page.setViewportSize({ width: 1440, height: 900 })
  await fillUpload(page)
  await shot(page, 'feat-upload-desktop', { fullPage: true })
  await page.getByRole('button', { name: /2 Sounds hochladen/ }).click()
  await expect(page.getByText('HOCHGELADEN · WARTET AUF FREIGABE')).toHaveCount(2)
  await page.evaluate(() => window.scrollTo(0, document.body.scrollHeight))
  await shot(page, 'feat-upload-done')

  await page.goto('/#admin')
  await shot(page, 'feat-admin-login')
  await page.locator('#admin-secret').fill(ADMIN_SECRET)
  await page.getByRole('button', { name: /Anmelden/ }).click()
  await expect(page.locator('li[data-upload]')).toHaveCount(2)
  await page.locator('li[data-upload="Laser"]').getByRole('button', { name: 'Anhören' }).click()
  await expect(page.locator('li[data-upload="Laser"] audio')).toBeVisible()
  await page.evaluate(() => window.scrollTo(0, 0))
  await shot(page, 'feat-admin-list')
  await page.setViewportSize({ width: 390, height: 844 })
  await page.evaluate(() => window.scrollTo(0, 0))
  await shot(page, 'feat-admin-mobile')
})

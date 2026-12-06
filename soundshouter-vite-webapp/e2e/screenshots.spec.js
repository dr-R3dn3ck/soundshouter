// Visual snapshots for manual before/after comparison (e.g. design or CSS updates).
// Only runs with E2E_SCREENSHOTS=<dir>; optional E2E_SCREENSHOTS_PREFIX (e.g. "before-").
import { test, expect } from '@playwright/test'
import { ALL_NAMES } from './fixtures.js'

const dir = process.env.E2E_SCREENSHOTS
const prefix = process.env.E2E_SCREENSHOTS_PREFIX ?? ''
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')

const shot = (page, name, opts = {}) =>
  page.screenshot({ path: `${dir}/${prefix}${name}.png`, animations: 'disabled', caret: 'hide', ...opts })

async function open(page, viewport) {
  await page.setViewportSize(viewport)
  await page.goto('/')
  await expect(page.locator('tbody tr')).toHaveCount(ALL_NAMES.length)
}

test('screenshot desktop', async ({ page }) => {
  await open(page, { width: 1440, height: 900 })
  await shot(page, 'desktop')
  await shot(page, 'desktop-full', { fullPage: true })
  await page.locator('aside#logo-sidebar li').filter({ hasText: 'Movies' }).click()
  await expect(page.locator('footer ul[aria-label="Unterkategorien"] li')).toHaveCount(1)
  await shot(page, 'desktop-filtered')
  const collapse = page.getByRole('button', { name: 'Kategorien einklappen' })
  if (await collapse.count()) { // new layout: icon rail
    await collapse.click()
    await shot(page, 'desktop-rail')
  }
})

for (const [name, viewport] of [['mobile-360', { width: 360, height: 740 }], ['mobile', { width: 390, height: 844 }]]) {
  test(`screenshot ${name} filtered`, async ({ page }) => {
    await open(page, viewport)
    await shot(page, name)
    const chip = page.getByRole('list', { name: 'Kategorien' }).getByRole('button', { name: 'Movies' })
    if (await chip.count()) await chip.click() // new layout: chips; old layout has no category UI on phones
    await shot(page, `${name}-filtered`)
  })
}

test('screenshot mobile menu', async ({ page }) => {
  await open(page, { width: 390, height: 844 })
  await page.getByRole('button', { name: 'Open main menu' }).click()
  await expect(page.locator('#navbar-search input')).toBeVisible()
  await shot(page, 'mobile-menu')
})

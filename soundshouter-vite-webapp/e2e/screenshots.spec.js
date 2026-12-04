// Visual snapshots for manual before/after comparison (e.g. CSS framework updates).
// Only runs with E2E_SCREENSHOTS=<dir>; the images are written to that directory.
import { test, expect } from '@playwright/test'
import { ALL_NAMES } from './fixtures.js'

const dir = process.env.E2E_SCREENSHOTS
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')

const shots = [
  { name: 'desktop', viewport: { width: 1280, height: 900 } },
  { name: 'mobile', viewport: { width: 390, height: 844 } },
]

for (const s of shots) {
  test(`screenshot ${s.name}`, async ({ page }) => {
    await page.setViewportSize(s.viewport)
    await page.goto('/')
    await expect(page.locator('tbody tr')).toHaveCount(ALL_NAMES.length)
    await page.screenshot({ path: `${dir}/${s.name}.png`, animations: 'disabled' })
    await page.screenshot({ path: `${dir}/${s.name}-full.png`, fullPage: true, animations: 'disabled' })
    if (s.name === 'mobile') {
      await page.getByRole('button', { name: 'Open main menu' }).click()
      await page.screenshot({ path: `${dir}/${s.name}-menu.png`, animations: 'disabled' })
    }
    if (s.name === 'desktop') {
      await page.locator('aside#logo-sidebar li').filter({ hasText: 'Movies' }).click()
      await page.locator('input:visible').first().fill('a')
      await page.screenshot({ path: `${dir}/${s.name}-filtered.png`, animations: 'disabled' })
    }
  })
}

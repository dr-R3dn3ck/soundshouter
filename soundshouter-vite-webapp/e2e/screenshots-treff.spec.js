// Screenshots of the easter egg "Treffpunkt" (only with E2E_SCREENSHOTS=<dir>).
import { test, expect } from '@playwright/test'

const dir = process.env.E2E_SCREENSHOTS
const prefix = process.env.E2E_SCREENSHOTS_PREFIX ?? ''
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')
const shot = (target, name, opts = {}) =>
  target.screenshot({ path: `${dir}/${prefix}${name}.png`, caret: 'hide', ...opts })

async function open(browser, name, viewport) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 2 })
  await context.addInitScript(n => localStorage.setItem('soundshouter.treff.name', n), name)
  const page = await context.newPage()
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  return { context, page }
}

async function openEgg(page) {
  const egg = page.getByRole('button', { name: /Soundshouter-Logo/ })
  for (let i = 0; i < 5; i++) await egg.click()
  await expect(page.getByRole('dialog', { name: 'Treffpunkt' }).locator('ml-game canvas')).toBeVisible()
}

/** waits until a speaker block (and if possible a beer mug) is on screen */
async function waitForExtras(page) {
  await page.waitForFunction(() => {
    const el = document.querySelector('ml-game'), L = el && el.game && el.game.level
    if (!L) return false
    const camX = ((Date.now() / 1000) % 21600) * 100
    const c0 = Math.floor(camX / 18) + 3, c1 = c0 + 20
    let speaker = false, mug = false
    for (let c = c0; c <= c1; c++) if (L.solid(c, 9) === 's') speaker = true
    for (let i = Math.floor(c0 / 16); i <= Math.floor(c1 / 16); i++) {
      L.chunk(i).mugs.forEach(m => { if (!m.taken && m.x / 18 > c0 && m.x / 18 < c1) mug = true })
    }
    window.__mugWaits = (window.__mugWaits || 0) + 1
    return speaker && (mug || window.__mugWaits > 400)
  }, null, { timeout: 40_000, polling: 50 })
}

test('easter egg: logo, overlay with two players, sound hint and Malzrausch', async ({ browser }) => {
  test.setTimeout(90_000)
  const a = await open(browser, 'Anna', { width: 1440, height: 900 })
  const b = await open(browser, 'Ben', { width: 390, height: 844 })

  // logo after three presses: glows in malz
  const egg = a.page.getByRole('button', { name: /Soundshouter-Logo/ })
  for (let i = 0; i < 3; i++) await egg.click()
  await shot(a.page.locator('nav'), 'treff-logo-warm', { clip: undefined })
  await egg.click(); await egg.click()
  const dialogA = a.page.getByRole('dialog', { name: 'Treffpunkt' })
  await expect(dialogA.locator('ml-game canvas')).toBeVisible()

  await openEgg(b.page)
  const dialogB = b.page.getByRole('dialog', { name: 'Treffpunkt' })
  await expect(dialogA.getByTestId('treff-players')).toHaveText('Dabei: 2', { timeout: 10_000 })

  // sound from a speaker block (triggered directly), Ben gets the hint
  expect(await a.page.evaluate(() => document.querySelector('ml-game').triggerSound())).toBe(true)
  await expect(dialogB.getByTestId('treff-last-sound')).toContainText('Anna ♪')

  await waitForExtras(a.page)
  await a.page.waitForTimeout(300)
  await shot(a.page, 'treff-overlay-desktop')
  await shot(b.page, 'treff-overlay-mobile')

  // both in Malzrausch: glowing, mug in the HUD, PROST when they meet
  await a.page.evaluate(() => document.querySelector('ml-game').game.drink())
  await b.page.evaluate(() => document.querySelector('ml-game').game.drink())
  await a.page.waitForTimeout(900)
  await shot(dialogA.locator('ml-game'), 'treff-malzrausch')

  await a.context.close()
  await b.context.close()
})

// Easter egg "Treffpunkt": two browsers (separate contexts, so no BroadcastChannel
// shortcut) meet through the WebSocket relay of the real server.
import { test, expect } from '@playwright/test'

const KONAMI = ['ArrowUp', 'ArrowUp', 'ArrowDown', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'ArrowLeft', 'ArrowRight', 'b', 'a']

async function player(browser, name) {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 } })
  await context.addInitScript(n => {
    if (!localStorage.getItem('soundshouter.treff.name')) localStorage.setItem('soundshouter.treff.name', n)
  }, name)
  const page = await context.newPage()
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  return { context, page, errors }
}

test('two players open the easter egg and see each other via the relay', async ({ browser, request }) => {
  const a = await player(browser, 'Anna')
  const b = await player(browser, 'Ben')

  // the game script is not part of the normal page load
  const scripts = await a.page.evaluate(() => performance.getEntriesByType('resource').map(r => r.name))
  expect(scripts.some(s => /ml-games/.test(s))).toBe(false)

  // Anna: logo five times
  const egg = a.page.getByRole('button', { name: /Soundshouter-Logo/ })
  for (let i = 0; i < 5; i++) await egg.click()
  const dialogA = a.page.getByRole('dialog', { name: 'Treffpunkt' })
  await expect(dialogA).toBeVisible()
  await expect(dialogA.locator('ml-game canvas')).toBeVisible()
  await expect(dialogA.getByTestId('treff-players')).toHaveText('Dabei: 1')

  // Ben: Konami code
  await b.page.locator('body').click({ position: { x: 5, y: 300 } })
  for (const key of KONAMI) await b.page.keyboard.press(key)
  const dialogB = b.page.getByRole('dialog', { name: 'Treffpunkt' })
  await expect(dialogB).toBeVisible()

  await expect(dialogA.getByTestId('treff-players')).toHaveText('Dabei: 2', { timeout: 10_000 })
  await expect(dialogB.getByTestId('treff-players')).toHaveText('Dabei: 2', { timeout: 10_000 })

  // a speaker block (here triggered directly) plays a sound; Ben sees who and which
  const played = await a.page.evaluate(() => document.querySelector('ml-game').triggerSound())
  expect(played).toBe(true)
  await expect(dialogA.getByTestId('treff-last-sound')).toHaveText(/^DU ♪ \S+/)
  const name = (await dialogA.getByTestId('treff-last-sound').textContent()).replace('DU ♪ ', '')
  await expect(dialogB.getByTestId('treff-last-sound')).toHaveText(`Anna ♪ ${name}`, { timeout: 5_000 })

  // the room cooldown on the server stops the next game sound, normal SHOUTs still work
  const again = await request.post('/api/v1/treff/play/1?room=soundshouter')
  expect(again.status()).toBe(429)
  expect(Number(again.headers()['retry-after'])).toBeGreaterThan(0)
  expect((await request.post('/api/v1/play/1')).status()).toBe(200)

  // Ben switches game sounds off: speaker blocks stay silent for him
  await dialogB.getByRole('button', { name: /Sounds im Spiel/ }).click()
  await expect(dialogB.getByRole('button', { name: 'Sounds im Spiel: aus' })).toHaveAttribute('aria-pressed', 'false')
  expect(await b.page.evaluate(() => document.querySelector('ml-game').triggerSound())).toBe(false)

  // Esc closes; the other one is alone again
  await b.page.keyboard.press('Escape')
  await expect(dialogB).toBeHidden()
  await expect(dialogA.getByTestId('treff-players')).toHaveText('Dabei: 1', { timeout: 10_000 })
  await a.page.getByRole('button', { name: 'Spiel schließen (Esc)' }).click()
  await expect(dialogA).toBeHidden()

  expect(a.errors).toEqual([])
  expect(b.errors).toEqual([])
  await a.context.close()
  await b.context.close()
})

test('easter egg also opens after Kellerkind and in a tab with an outdated build', async ({ page }) => {
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  // Kellerkind first: loads the shared game module
  await page.goto('/#keller')
  await expect(page.getByTestId('keller-host').locator('ml-game canvas')).toBeVisible()
  const egg = page.getByRole('button', { name: /Soundshouter-Logo/ })
  for (let i = 0; i < 5; i++) await egg.click()
  const dialog = page.getByRole('dialog', { name: 'Treffpunkt' })
  await expect(dialog.locator('ml-game canvas')).toBeVisible()
  const pixels = () => dialog.locator('ml-game canvas').screenshot()
  const a = await pixels(); await page.waitForTimeout(300)
  expect(a.equals(await pixels())).toBe(false) // the game runs
  await page.keyboard.press('Escape')
  await expect(dialog).toBeHidden()

  // outdated build: the egg's file is gone on the server (404) → reload once, egg opens
  let blocked = 0
  await page.route('**/assets/TreffEgg-*.js', route => (blocked++ ? route.continue() : route.fulfill({ status: 404, body: '' })))
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  for (let i = 0; i < 5; i++) await page.getByRole('button', { name: /Soundshouter-Logo/ }).click()
  await expect(page.getByRole('dialog', { name: 'Treffpunkt' }).locator('ml-game canvas')).toBeVisible({ timeout: 10_000 })
  expect(blocked).toBeGreaterThanOrEqual(2)
  expect(errors).toEqual([])
})

test('three hearts: falling three times is game over and the run lands in the leaderboard', async ({ browser }) => {
  const context = await browser.newContext({ viewport: { width: 1280, height: 900 } })
  await context.addInitScript(() => localStorage.setItem('soundshouter.nick', 'Pechvogel'))
  const page = await context.newPage()
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  for (let i = 0; i < 5; i++) await page.getByRole('button', { name: /Soundshouter-Logo/ }).click()
  const dialog = page.getByRole('dialog', { name: 'Treffpunkt' })
  const canvas = dialog.locator('ml-game canvas')
  await expect(canvas).toBeVisible()
  await canvas.click() // play yourself (the autopilot never loses hearts)
  const state = () => page.evaluate(() => document.querySelector('ml-game').game.state())
  expect((await state()).lives).toBe(3)
  await page.waitForTimeout(2200) // plausibility: points need playing time
  await page.evaluate(() => document.querySelector('ml-game').dispatchEvent(
    new CustomEvent('ml-score', { detail: { points: 40, game: 'treff', auto: false } })))
  // Malzrausch: ghosts bounce off, so only the falls below cost hearts (falls always do)
  await page.evaluate(() => document.querySelector('ml-game').game.drink())
  for (let i = 0; i < 3; i++) {
    await page.evaluate(() => document.querySelector('ml-game').game.fall())
    await page.waitForTimeout(i < 2 ? 1000 : 300) // respawn in between
  }
  const s = await state()
  expect(s.lives).toBe(0)
  expect(s.over).toBe(true)
  // the 40 points from above plus whatever the player collected meanwhile
  await expect(dialog.getByTestId('treff-run-end')).toContainText(/Game Over: \d+ Punkte · Bestwert \d+ · Platz \d+/)
  const pts = Number((await dialog.getByTestId('treff-run-end').textContent()).match(/(\d+) Punkte/)[1])
  expect(pts).toBeGreaterThanOrEqual(40)
  await expect(dialog.locator('ol[aria-label="Top 5"]')).toContainText('Pechvogel')
  // again: space restarts with three hearts (after a short protection against accidental presses)
  await page.waitForTimeout(700)
  await canvas.press('Space')
  await expect.poll(async () => (await state()).lives).toBe(3)
  expect((await state()).over).toBe(false)
  expect(errors).toEqual([])
  await context.close()
})


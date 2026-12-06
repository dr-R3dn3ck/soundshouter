// Global nickname, live ticker, leaderboard and Kellerkind against the real server.
import { test, expect } from '@playwright/test'

async function browserAs(browser, nick, viewport = { width: 1280, height: 900 }) {
  const context = await browser.newContext({ viewport })
  const page = await context.newPage()
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()) })
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  if (nick) {
    await page.getByTestId('nick-chip').click()
    await page.locator('#nick-input').fill(nick)
    await page.getByRole('button', { name: 'Speichern' }).click()
    await expect(page.getByTestId('nick-chip')).toContainText(nick)
  }
  return { context, page, errors }
}

test('nickname, live ticker, shouts and game points in the leaderboard', async ({ browser }) => {
  const a = await browserAs(browser, 'Anna')
  const b = await browserAs(browser, 'Ben')
  const phone = await browserAs(browser, null, { width: 390, height: 844 })
  await expect(phone.page.getByTestId('nick-chip')).toContainText(/Gast-\d{3}/) // default nickname

  // the nickname survives a reload
  await a.page.reload()
  await expect(a.page.getByTestId('nick-chip')).toContainText('Anna')

  // B watches the leaderboard
  await b.page.goto('/#leaderboard')
  await expect(b.page.getByRole('heading', { name: /Wer ist am lautesten/ })).toBeVisible()

  // A shouts: everybody sees "Anna: <sound>" live, B's leaderboard counts it
  const first = a.page.locator('tbody tr').first()
  const sound = (await first.locator('th').textContent()).trim()
  await first.getByRole('button', { name: /SHOUT/ }).click()
  await expect(b.page.getByTestId('ticker')).toContainText(`Anna: ${sound}`)
  await expect(phone.page.getByTestId('live-toast')).toHaveText(`+++ Anna: ${sound}`)
  const annaRow = b.page.locator('tbody tr', { has: b.page.locator('th', { hasText: 'Anna' }) })
  await expect(annaRow.locator('td').nth(1)).toHaveText('1')

  // game points of a jump'n'run run (simulated: own points, then falling down)
  const egg = a.page.getByRole('button', { name: /Soundshouter-Logo/ })
  for (let i = 0; i < 5; i++) await egg.click()
  const dialog = a.page.getByRole('dialog', { name: 'Treffpunkt' })
  await expect(dialog.locator('ml-game canvas')).toBeVisible()
  await expect(dialog.getByTestId('treff-nick')).toHaveText('Anna')
  await a.page.waitForTimeout(2200) // plausibility: points need playing time
  await a.page.evaluate(() => {
    const g = document.querySelector('ml-game')
    g.dispatchEvent(new CustomEvent('ml-score', { detail: { points: 30, game: 'treff', auto: false } }))
    g.dispatchEvent(new CustomEvent('ml-score', { detail: { points: 20, game: 'treff', auto: false } }))
    g.dispatchEvent(new CustomEvent('ml-score', { detail: { points: 999, game: 'treff', auto: true } })) // autopilot
  })
  await expect(dialog.getByTestId('treff-run')).toHaveText('Lauf: 50')
  await a.page.evaluate(() => document.querySelector('ml-game').dispatchEvent(new CustomEvent('ml-run-end', { detail: { game: 'treff', points: 0 } })))
  await expect(dialog.locator('ol[aria-label="Top 5"]')).toContainText('Anna')
  await a.page.keyboard.press('Escape')

  await b.page.reload()
  await expect(annaRow.locator('td').nth(2)).toHaveText('50') // jump'n'run best
  await expect(annaRow.locator('td').last()).toHaveText('60') // 50 + 10 × 1 shout

  for (const x of [a, b, phone]) {
    expect(x.errors).toEqual([])
    await x.context.close()
  }
})

test('Kellerkind: own view from the navigation, loads on demand and runs', async ({ page }) => {
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  page.on('console', m => { if (m.type() === 'error') errors.push(m.text()) })
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  const before = await page.evaluate(() => performance.getEntriesByType('resource').map(r => r.name))
  expect(before.some(s => /ml-games|KellerView/.test(s))).toBe(false)

  await page.getByRole('link', { name: 'Kellerkind' }).click()
  await expect(page).toHaveURL(/#keller$/)
  await expect(page.getByRole('heading', { name: 'Kellerkind' })).toBeVisible()
  const canvas = page.getByTestId('keller-host').locator('ml-game canvas')
  await expect(canvas).toBeVisible()
  await expect(page.getByTestId('keller-host').locator('ml-game')).toHaveAttribute('mode', 'play')

  // the canvas is drawn and changes when playing (WASD + arrows)
  const shot1 = await canvas.screenshot()
  await canvas.click()
  await page.keyboard.down('KeyD'); await page.keyboard.down('ArrowUp')
  await page.waitForTimeout(600)
  await page.keyboard.up('KeyD'); await page.keyboard.up('ArrowUp')
  const shot2 = await canvas.screenshot()
  expect(shot1.equals(shot2)).toBe(false)

  // mouse: aims and shoots (held button), never moves the figure; scaled canvas is mapped to 480×270
  const state = () => page.evaluate(() => {
    const S = document.querySelector('ml-game').game.state()
    return { x: S.p.x, y: S.p.y, shots: S.shots.filter(s => s.friendly).map(s => [s.vx, s.vy]) }
  })
  const before2 = await state()
  const box = await canvas.boundingBox()
  // pointer straight to the right of the figure, in logical coordinates → screen
  const tx = box.x + (before2.x + 120) / 480 * box.width, ty = box.y + before2.y / 270 * box.height
  await page.mouse.move(tx, ty)
  await page.mouse.down()
  await page.waitForTimeout(400)
  const during = await state()
  await page.mouse.up()
  expect([during.x, during.y]).toEqual([before2.x, before2.y])
  expect(during.shots.length).toBeGreaterThan(0)
  const [vx, vy] = during.shots.at(-1)
  expect(vx).toBeGreaterThan(150)
  expect(Math.abs(vy)).toBeLessThan(20)
  expect(errors).toEqual([])
})

test('ticker: the loop does not jump, every event runs once and disappears', async ({ browser, request }) => {
  test.setTimeout(90_000)
  // narrowest width with the ticker (md): events cross it quickly
  const context = await browser.newContext({ viewport: { width: 780, height: 700 } })
  const page = await context.newPage()
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  // position of the loop: progress of its animation and its rendered offset
  const loop = () => page.evaluate(() => {
    const el = document.querySelector('[data-testid=ticker-filler]')
    const a = el.getAnimations().find(x => x.animationName === 'ml-marquee')
    return { time: a.currentTime, x: new DOMMatrix(getComputedStyle(el).transform).m41, now: performance.now() }
  })
  const before = await loop()
  await new Promise(r => setTimeout(r, 350)) // the server announces at most one event per 300 ms and client
  expect((await request.post('/api/v1/play/1', { headers: { 'X-Nick': 'Tick' } })).status()).toBe(200)
  const run = page.locator('[data-testid=ticker] [data-run]')
  await expect(run).toHaveCount(1)
  await expect(run).toContainText('Tick: ')
  const after = await loop()
  // the loop kept running at its pace: no restart, no jump
  expect(after.time - before.time).toBeGreaterThan(0)
  expect(Math.abs((after.time - before.time) - (after.now - before.now))).toBeLessThan(150)
  const speed = await page.evaluate(() => document.querySelector('[data-testid=ticker-filler]').scrollWidth / 2 / 38 / 1000)
  expect(Math.abs((before.x - after.x) - speed * (after.now - before.now))).toBeLessThan(8)
  await expect(page.getByTestId('ticker-filler')).toHaveClass(/ml-ticker__track--dim/)
  // it moves from right to left
  const x1 = await run.evaluate(el => el.getBoundingClientRect().x)
  await page.waitForTimeout(300)
  const x2 = await run.evaluate(el => el.getBoundingClientRect().x)
  expect(x2).toBeLessThan(x1)

  // burst: every newest event is on screen within a second (the ticker speeds up instead of queueing)
  const visibleText = () => page.evaluate(() => {
    const box = document.querySelector('[data-testid=ticker]').getBoundingClientRect()
    return [...document.querySelectorAll('[data-testid=ticker] [data-run]')]
      .filter(el => el.getBoundingClientRect().left < box.right - 20).map(el => el.textContent)
  })
  for (let i = 1; i <= 8; i++) {
    await new Promise(r => setTimeout(r, 350)) // the server announces at most one event per 300 ms and client
    const sent = Date.now()
    expect((await request.post(`/api/v1/play/${(i % 5) + 1}`, { headers: { 'X-Nick': `Burst${i}` } })).status()).toBe(200)
    await expect.poll(visibleText, { timeout: 1500, intervals: [50] }).toContainEqual(expect.stringContaining(`Burst${i}:`))
    expect(Date.now() - sent).toBeLessThan(1500)
  }
  // the first event ran once and is gone (the burst sped it up); the rest is covered by
  // the unit tests (removal after the run, loop comes back) to keep this test short
  await expect(page.locator('[data-testid=ticker] [data-run]', { hasText: 'Tick:' })).toHaveCount(0, { timeout: 10_000 })
  await context.close()
})

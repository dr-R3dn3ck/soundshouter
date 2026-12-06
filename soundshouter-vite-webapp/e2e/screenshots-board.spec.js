// Screenshots: nickname, live ticker, leaderboard, Kellerkind (only with E2E_SCREENSHOTS=<dir>).
import { test, expect } from '@playwright/test'

const dir = process.env.E2E_SCREENSHOTS
const prefix = process.env.E2E_SCREENSHOTS_PREFIX ?? ''
test.skip(!dir, 'set E2E_SCREENSHOTS=<dir> to write screenshots')
const shot = (target, name, opts = {}) => target.screenshot({ path: `${dir}/${prefix}${name}.png`, caret: 'hide', ...opts })

async function as(browser, nick, viewport = { width: 1440, height: 900 }) {
  const context = await browser.newContext({ viewport, deviceScaleFactor: 2 })
  await context.addInitScript(n => localStorage.setItem('soundshouter.nick', n), nick)
  const page = await context.newPage()
  await page.goto('/')
  await expect(page.locator('tbody tr th').first()).toBeVisible()
  return { context, page }
}

test('nickname, ticker, leaderboard and Kellerkind', async ({ browser, request }) => {
  test.setTimeout(120_000)
  // some leaderboard data (different "IPs" are not possible here, so wait for the limits)
  const post = (game, nick, points, seconds) => request.post(`/api/v1/leaderboard/${game}`, { data: { nick, points, seconds } })
  await post('jumprun', 'Kim', 640, 60); await new Promise(r => setTimeout(r, 3100))
  await post('keller', 'Kim', 310, 120); await new Promise(r => setTimeout(r, 3100))
  await post('keller', 'LanLord', 520, 200); await new Promise(r => setTimeout(r, 3100))
  await post('jumprun', 'Anna', 380, 60)

  const a = await as(browser, 'Anna')
  const b = await as(browser, 'Ben')
  const phone = await as(browser, 'Ben', { width: 390, height: 844 })

  // Anna shouts a few sounds: Ben sees them in the ticker
  for (const n of ['vader', 'shotgun', 'coin']) {
    await a.page.locator('tbody tr').filter({ hasText: n }).first().getByRole('button', { name: /SHOUT/ }).click()
    await a.page.waitForTimeout(1100)
  }
  await expect(b.page.getByTestId('ticker')).toContainText('Anna: coin')
  await b.page.mouse.move(0, 400)
  await shot(b.page, 'board-ticker-desktop', { clip: { x: 0, y: 0, width: 1440, height: 160 } })
  await expect(phone.page.getByTestId('live-toast')).toBeVisible()
  await shot(phone.page, 'board-toast-mobile')

  // nickname dialog
  await b.page.getByTestId('nick-chip').click()
  await b.page.locator('#nick-input').fill('Ben <3')
  await b.page.getByRole('button', { name: 'Speichern' }).click()
  await shot(b.page, 'board-nick-dialog')
  await b.page.locator('#nick-input').fill('Ben')
  await b.page.getByRole('button', { name: 'Speichern' }).click()

  // leaderboard as Anna
  await a.page.goto('/#leaderboard')
  await expect(a.page.locator('tbody tr[data-me]')).toBeVisible()
  await shot(a.page, 'board-leaderboard')
  await a.page.setViewportSize({ width: 390, height: 844 })
  await shot(a.page, 'board-leaderboard-mobile')
  await a.page.setViewportSize({ width: 1440, height: 900 })

  // Kellerkind with a weapon, perks and items on the floor, crosshair at the mouse
  await a.page.goto('/#keller')
  const canvas = a.page.getByTestId('keller-host').locator('ml-game canvas')
  await expect(canvas).toBeVisible()
  await a.page.evaluate(() => {
    const g = document.querySelector('ml-game').game, S = g.state()
    g.give('konfetti'); g.give('kuehlpad'); g.give('kuehlpad'); g.give('rgb'); g.give('backup'); g.give('magnet')
    const r = S.rooms.get('0,0')
    r.pickups.push({ x: 120, y: 100, kind: 'item', item: { kind: 'weapon', id: 'laser', name: 'Glasfaser-Laser' }, ped: true })
    r.pickups.push({ x: 360, y: 100, kind: 'item', item: { kind: 'perk', id: 'firewall', name: 'Firewall' }, ped: true })
    r.pickups.push({ x: 120, y: 200, kind: 'item', item: { kind: 'weapon', id: 'granate', name: 'Sauerteig-Granate' }, ped: true })
  })
  const box = await canvas.boundingBox()
  await a.page.mouse.move(box.x + box.width * 0.75, box.y + box.height * 0.62)
  await a.page.mouse.down()
  await a.page.waitForTimeout(260)
  await shot(canvas, 'board-keller')
  await a.page.mouse.up()
  await shot(a.page, 'board-keller-page')

  for (const x of [a, b, phone]) await x.context.close()
})

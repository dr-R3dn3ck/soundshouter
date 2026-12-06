// Party mode with the demo provider: guests search, request songs and vote, the queue
// updates live in every browser, the engine plays the song with the most votes, and
// admins skip songs and see the provider state.
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET, toneWav } from './fixtures.js'

const admin = { 'X-Admin-Secret': ADMIN_SECRET }

async function asNick(browser, nick) {
  const ctx = await browser.newContext()
  await ctx.addInitScript(n => localStorage.setItem('soundshouter.nick', n), nick)
  const page = await ctx.newPage()
  return { ctx, page }
}

test.beforeEach(async ({ request }) => {
  await request.delete('/api/v1/admin/party/requests', { headers: admin })
})

test('guests request songs, vote, and the queue updates live', async ({ browser, request }) => {
  const anna = await asNick(browser, 'Anna')
  const ben = await asNick(browser, 'Ben')
  await anna.page.goto('/')
  await anna.page.getByRole('link', { name: 'Party', exact: true }).click()
  await expect(anna.page.getByTestId('party')).toBeVisible()
  await ben.page.goto('/#party')

  // Anna searches and requests two songs; the first one starts playing at once
  await anna.page.locator('#party-search').fill('router')
  await expect(anna.page.getByTestId('party-results').locator('li')).toHaveCount(3)
  await anna.page.getByRole('button', { name: 'Paketverlust wünschen' }).click()
  await expect(anna.page.getByTestId('party-notice')).toContainText('Paketverlust')
  await expect(anna.page.getByTestId('party-now-title')).toHaveText('Paketverlust')
  await expect(ben.page.getByTestId('party-now')).toContainText('gewünscht von Anna')

  await anna.page.getByRole('button', { name: 'TTL 1 wünschen' }).click()
  await anna.page.getByRole('button', { name: 'Switch dich frei wünschen' }).click()
  // a third open request is too many (max_open_per_nick = 2)
  await anna.page.locator('#party-search').fill('kellerkinder')
  await anna.page.getByRole('button', { name: 'Taschenlampe wünschen' }).click()
  await expect(anna.page.getByTestId('party-notice')).toContainText('2 offene Wünsche')

  // Ben sees the queue without reloading and votes the second one up
  const queue = ben.page.getByTestId('party-queue').locator('li')
  await expect(queue).toHaveCount(2)
  await expect(queue.first()).toHaveAttribute('data-entry', 'TTL 1')
  await ben.page.getByRole('button', { name: /Switch dich frei: 1 Votes, voten/ }).click()
  await expect(queue.first()).toHaveAttribute('data-entry', 'Switch dich frei')
  await expect(anna.page.getByTestId('party-queue').locator('li').first()).toHaveAttribute('data-entry', 'Switch dich frei')

  // requesting a queued song again counts as a vote
  await ben.page.locator('#party-search').fill('ttl')
  await ben.page.getByRole('button', { name: 'TTL 1: voten' }).click()
  await expect(ben.page.getByTestId('party-queue').locator('[data-entry="TTL 1"] button[aria-pressed]').first()).toHaveAttribute('aria-pressed', 'true')

  // three guests vote a queued song out (threshold 3)
  const before = await (await request.get('/api/v1/party')).json()
  const out = before.queue.find(e => e.title === 'Switch dich frei')
  for (const n of ['Xaver', 'Yvonne', 'Zora']) {
    await request.post(`/api/v1/party/requests/${out.id}/downvote`, { headers: { 'X-Nick': n } })
  }
  await expect(ben.page.getByTestId('party-queue').locator('[data-entry="Switch dich frei"]')).toHaveCount(0)

  // an admin skips: the song with the most votes comes next (both have 2: the earlier one)
  expect((await request.post('/api/v1/admin/party/skip')).status()).toBe(401)
  expect((await request.post('/api/v1/admin/party/skip', { headers: admin })).status()).toBe(204)
  await expect(ben.page.getByTestId('party-now-title')).toHaveText('TTL 1')
  const history = await (await request.get('/api/v1/party/history')).json()
  expect(history.map(h => h.title)).toContain('Paketverlust')

  await anna.ctx.close()
  await ben.ctx.close()
})

test('admins see the party settings', async ({ page }) => {
  await page.goto('/#admin')
  await page.locator('#admin-secret').fill(ADMIN_SECRET)
  await page.getByRole('button', { name: /Anmelden/ }).click()
  await page.getByRole('tab', { name: 'Party' }).click()
  await expect(page.getByTestId('party-provider')).toContainText('Demo')
  await expect(page.getByTestId('party-provider')).toContainText('verbunden')
  await expect(page.getByTestId('admin-party')).toContainText('max. 2 offene Wünsche')

  // the mixer: the demo player reports 80 %, sliders change the volumes
  await expect(page.getByTestId('mix-value-music')).toHaveText('80 %')
  await page.locator('#mix-sounds').fill('40')
  await expect.poll(async () => (await (await page.request.get('/api/v1/admin/mixer', { headers: admin })).json()).sounds).toBe(40)
  await page.locator('#mix-sounds').fill('100')

  // stop and start the music; guests see it live
  const guest = await page.context().browser().newPage()
  await guest.goto('/#party')
  await page.getByRole('button', { name: /Musik stoppen/ }).click()
  await expect(page.getByTestId('party-stopped')).toBeVisible()
  await expect(guest.getByTestId('party-now-label')).toHaveText('MUSIK GESTOPPT')
  await page.getByRole('button', { name: /Musik starten/ }).click()
  await expect(page.getByTestId('party-stopped')).toHaveCount(0)
  await expect(guest.getByTestId('party-now-label')).not.toHaveText('MUSIK GESTOPPT')
  await guest.close()
})

test('the search shows artists and albums, and their songs', async ({ page }) => {
  await page.goto('/#party')
  await page.locator('#party-search').fill('neon')
  await page.getByRole('button', { name: 'Künstler Neon Papier öffnen' }).click()
  await expect(page.getByTestId('browse-title')).toHaveText('Neon Papier')
  await page.getByTestId('party-browse').getByRole('list', { name: 'Alben' }).getByRole('button').first().click()
  await expect(page.getByTestId('browse-title')).toHaveText('Neon Papier Live')
  await expect(page.getByTestId('party-browse').getByRole('button', { name: /wünschen|voten/ })).toHaveCount(3)
  await page.getByRole('button', { name: '← zurück' }).click()
  await page.getByRole('button', { name: '← zur Suche' }).click()
  await expect(page.getByTestId('party-results').locator('li')).toHaveCount(3)
})

test('admins open the controls in every view and hear about new uploads', async ({ page, request }) => {
  await page.goto('/#admin')
  await page.locator('#admin-secret').fill(ADMIN_SECRET)
  await page.getByRole('button', { name: /Anmelden/ }).click()
  await page.getByRole('link', { name: 'Shouter', exact: true }).click()
  await page.getByTestId('settings-button').click()
  const dock = page.getByTestId('admin-dock')
  await expect(dock).toBeVisible()
  await expect(dock.getByTestId('admin-mixer')).toBeVisible()
  await expect(dock.getByTestId('dock-music')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(dock).toHaveCount(0)

  // someone uploads a sound: the admin gets a notice (and a badge on the button)
  const r = await request.post('/api/v1/uploads', {
    multipart: { name: 'hinweis', category: 'Games', file: { name: 'h.wav', mimeType: 'audio/wav', buffer: toneWav(0.5) } },
  })
  expect(r.status()).toBe(201)
  await expect(page.getByTestId('admin-notice')).toContainText('Freigabe')
  await expect(page.getByTestId('settings-badge')).toBeVisible()
  const { id } = await r.json()
  await request.delete(`/api/v1/admin/uploads/${id}`, { headers: admin })
})

test('the search at the top finds sounds and music in every view', async ({ page }) => {
  await page.goto('/#leaderboard')
  await page.locator('#search-navbar').first().fill('router')
  const panel = page.getByTestId('search-results')
  await expect(panel.locator('section[aria-label=Sounds]')).toBeVisible()
  await expect(panel.getByTestId('search-music')).toContainText('Paketverlust')
  await panel.getByRole('button', { name: 'Künstler Die Router öffnen' }).click()
  await expect(page).toHaveURL(/#party$/)
  await expect(page.getByTestId('browse-title')).toHaveText('Die Router')
})

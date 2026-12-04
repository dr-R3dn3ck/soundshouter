// Admin controls: pause and resume playback. While paused nothing is played, every
// browser shows a banner, and a SHOUT tells the user why nothing happens.
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET } from './fixtures.js'

const admin = { 'X-Admin-Secret': ADMIN_SECRET }

test.afterEach(async ({ request }) => {
  await request.post('/api/v1/admin/resume', { headers: admin })
})

test('the open shutdown route is gone and the admin routes need the secret', async ({ request }) => {
  expect((await request.get('/api/v1/shutdown')).status()).toBe(404)
  expect((await request.post('/api/v1/admin/shutdown')).status()).toBe(401)
  expect((await request.post('/api/v1/admin/pause')).status()).toBe(401)
  const status = await (await request.get('/api/v1/status')).json()
  expect(status).toMatchObject({ status: 'ok', paused: false, queue_connected: true, player: 'ok' })
})

test('an admin pauses and resumes playback', async ({ page, browser, request }) => {
  // a second visitor, who has nothing to do with the admin
  const visitorContext = await browser.newContext()
  const visitor = await visitorContext.newPage()
  await visitor.goto('/')
  await expect(visitor.getByTestId('paused-banner')).toHaveCount(0)

  await page.goto('/#admin')
  await page.locator('#admin-secret').fill(ADMIN_SECRET)
  await page.getByRole('button', { name: /Anmelden/ }).click()
  const server = page.getByTestId('admin-server')
  await expect(server.getByTestId('server-status')).toContainText('läuft')
  await expect(server.getByTestId('server-status')).toContainText('queue verbunden')

  await server.getByRole('button', { name: /Pause/ }).click()
  await expect(server.getByTestId('server-status')).toContainText('pausiert')
  expect((await (await request.get('/api/v1/status')).json()).paused).toBe(true)

  // the visitor sees it without reloading, and a SHOUT explains itself
  await expect(visitor.getByTestId('paused-banner')).toBeVisible()
  const before = (await (await request.get('/api/v1/sounds?limit=1000')).json()).find(s => s.name === 'coin').play_count
  await visitor.locator('tbody tr').filter({ hasText: 'coin' }).getByRole('button', { name: /SHOUT/ }).click()
  await expect(visitor.getByTestId('error-toast')).toContainText('pausiert')
  expect((await request.post('/api/v1/play/1')).status()).toBe(503)

  // a browser that opens the page while paused learns it right away
  const late = await visitorContext.newPage()
  await late.goto('/')
  await expect(late.getByTestId('paused-banner')).toBeVisible()

  await server.getByRole('button', { name: /Fortsetzen/ }).click()
  await expect(server.getByTestId('server-status')).toContainText('läuft')
  await expect(visitor.getByTestId('paused-banner')).toHaveCount(0)
  await visitor.locator('tbody tr').filter({ hasText: 'coin' }).getByRole('button', { name: /SHOUT/ }).click()
  await expect.poll(async () =>
    (await (await request.get('/api/v1/sounds?limit=1000')).json()).find(s => s.name === 'coin').play_count
  ).toBe(before + 1) // only the SHOUT after the pause was played

  // "Server beenden" asks once more (and is not confirmed here: the specs share the server)
  await server.getByRole('button', { name: 'Server beenden' }).click()
  await expect(server.getByRole('button', { name: 'Wirklich beenden?' })).toBeVisible()
  await visitorContext.close()
})

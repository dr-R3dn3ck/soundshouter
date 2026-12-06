// Upload with trimming and admin approval against the real server.
// Runs after soundshouter.spec.js (alphabetical), because it adds a sound.
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET, ALL_NAMES, toneWav } from './fixtures.js'

const rowNames = page => page.locator('tbody tr th')

test('upload two files, trim one, admin approves one and rejects the other, then SHOUT it', async ({ page, request }) => {
  const errors = []
  page.on('pageerror', e => errors.push(e.message))

  await page.goto('/#upload')
  await expect(page.getByRole('heading', { name: /Neue Sounds für alle/ })).toBeVisible()
  await page.locator('#upload-files').setInputFiles([
    { name: 'laser_shot.wav', mimeType: 'audio/wav', buffer: toneWav(3) },
    { name: 'boring.wav', mimeType: 'audio/wav', buffer: toneWav(2) },
  ])
  const items = page.locator('li[data-file]')
  await expect(items).toHaveCount(2)
  await expect(page.locator('#name-1')).toHaveValue('laser shot')
  await expect(items.first().locator('canvas')).toBeVisible()
  await expect(items.first().getByTestId('length')).toHaveText('3.00 s von 3.00 s')

  // trim the first file to 0.5 s - 1.5 s
  await page.locator('#name-1').fill('Laser')
  await page.locator('#start-1').fill('0.5')
  await page.locator('#start-1').press('Tab')
  await page.locator('#end-1').fill('1.5')
  await page.locator('#end-1').press('Tab')
  await expect(items.first().getByTestId('length')).toHaveText('1.00 s von 3.00 s')

  await page.locator('#upload-category').fill('Sci-Fi')
  await expect(page.getByText('neue Kategorie, wird mit der Freigabe angelegt')).toBeVisible()
  await page.getByRole('button', { name: /2 Sounds hochladen/ }).click()
  await expect(page.getByText('HOCHGELADEN · WARTET AUF FREIGABE')).toHaveCount(2)

  // not visible before approval
  await page.goto('/')
  await expect(rowNames(page)).toHaveCount(ALL_NAMES.length)
  await expect(page.locator('aside#logo-sidebar')).not.toContainText('Sci-Fi')

  // admin: wrong secret first
  await page.getByRole('link', { name: 'Admin', exact: true }).click()
  await page.locator('#admin-secret').fill('wrong')
  await page.getByRole('button', { name: /Anmelden/ }).click()
  await expect(page.getByRole('alert')).toHaveText('Das Secret stimmt nicht.')
  await page.locator('#admin-secret').fill(ADMIN_SECRET)
  await page.getByRole('button', { name: /Anmelden/ }).click()

  const laser = page.locator('li[data-upload="Laser"]')
  const boring = page.locator('li[data-upload="boring"]')
  await expect(laser).toBeVisible()
  await expect(laser.locator('.ml-tag').first()).toHaveText('1.00 S') // only the snippet was uploaded
  await expect(boring.locator('.ml-tag').first()).toHaveText('2.00 S')
  // the nickname of the uploader (here the default "Gast-<Zahl>" of this browser)
  const nick = (await page.getByTestId('nick-chip').textContent()).replace(/^Du:/, '').trim()
  expect(nick).toMatch(/^Gast-\d{3}$/)
  await expect(laser.getByTestId('uploader')).toHaveText(nick)

  await laser.getByRole('button', { name: 'Anhören' }).click()
  await expect(laser.locator('audio')).toBeVisible()

  await boring.getByRole('button', { name: 'Ablehnen' }).click()
  await expect(page.getByText('„boring“ wurde abgelehnt und gelöscht.')).toBeVisible()
  await laser.getByRole('button', { name: 'Freigeben' }).click()
  await expect(page.getByText('„Laser“ ist freigegeben.')).toBeVisible()
  await expect(page.getByText('Nichts zu tun.')).toBeVisible()

  // the secret is remembered for the session
  await page.reload()
  await expect(page.locator('#admin-secret')).toHaveCount(0)

  // now it is a sound in the new category and can be played
  await page.getByRole('link', { name: 'Shouter', exact: true }).click()
  await expect(rowNames(page)).toHaveCount(ALL_NAMES.length + 1)
  await page.locator('aside#logo-sidebar li').filter({ hasText: 'Sci-Fi' }).click()
  await expect(rowNames(page)).toHaveText(['Laser'])
  await page.locator('tbody tr').filter({ hasText: 'Laser' }).getByRole('button', { name: /SHOUT/ }).click()

  const sounds = async () => (await (await request.get('/api/v1/sounds?limit=1000')).json()).find(s => s.name === 'Laser')
  expect((await sounds()).duration).toBeCloseTo(1, 1)
  await expect.poll(async () => (await sounds()).play_count, { timeout: 5000 }).toBe(1) // played by the audio player

  // signing out forgets the secret
  await page.goto('/#admin')
  await page.getByRole('button', { name: 'Abmelden' }).click()
  await expect(page.locator('#admin-secret')).toBeVisible()
  expect(errors).toEqual([])
})

test('upload form refuses files that are not audio', async ({ page }) => {
  await page.goto('/#upload')
  await page.locator('#upload-files').setInputFiles({ name: 'notes.txt', mimeType: 'text/plain', buffer: Buffer.from('not a sound') })
  await expect(page.getByRole('alert')).toContainText('Diese Datei kann ich nicht lesen')
})

test('API rejects non-audio uploads and protects admin endpoints', async ({ request }) => {
  const r = await request.post('/api/v1/uploads', {
    multipart: { name: 'x', category: 'y', file: { name: 'x.wav', mimeType: 'audio/wav', buffer: Buffer.from('nope') } },
  })
  expect(r.status()).toBe(422)
  expect((await request.get('/api/v1/admin/uploads')).status()).toBe(401)
  expect((await request.get('/api/v1/admin/uploads', { headers: { 'X-Admin-Secret': 'wrong' } })).status()).toBe(401)
  expect((await request.get('/api/v1/admin/uploads', { headers: { 'X-Admin-Secret': ADMIN_SECRET } })).status()).toBe(200)
})

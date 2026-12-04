// "Meine Uploads" and the searchable category choice. Runs last (adds a sound).
import { test, expect } from '@playwright/test'
import { ADMIN_SECRET, toneWav } from './fixtures.js'

test('upload with a searched subcategory, pending, approved by the admin, then SHOUT from "Meine Uploads"', async ({ page, request }) => {
  const errors = []
  page.on('pageerror', e => errors.push(e.message))
  await page.goto('/#upload')
  await page.reload()
  await page.locator('#upload-files').setInputFiles([{ name: 'fanfare.wav', mimeType: 'audio/wav', buffer: toneWav(1) }])
  await expect(page.locator('li[data-file] canvas')).toHaveCount(1)

  // subcategory searched without a category: sets both
  const sub = page.locator('#sub-1')
  await sub.click()
  await sub.fill('starw')
  await expect(page.locator('#sub-1-list [role=option]').first()).toHaveText('Movies > StarWars')
  await sub.press('Enter')
  await expect(page.locator('#cat-1')).toHaveValue('Movies')
  await expect(sub).toHaveValue('StarWars')

  await page.getByRole('button', { name: /Hochladen/ }).click()
  await expect(page.getByText('HOCHGELADEN · WARTET AUF FREIGABE')).toBeVisible()
  const mine = page.locator('[data-my-upload="fanfare"]')
  await expect(mine.getByTestId('my-upload-status')).toHaveText('AUSSTEHEND')
  await expect(mine).toContainText('Movies > StarWars')

  // the admin approves it (with the searchable fields prefilled)
  const list = await (await request.get('/api/v1/admin/uploads', { headers: { 'X-Admin-Secret': ADMIN_SECRET } })).json()
  const up = list.find(u => u.name === 'fanfare')
  expect(up.subcategory).toBe('StarWars')
  expect(up.token).toBeUndefined()
  expect((await request.post(`/api/v1/admin/uploads/${up.id}/approve`, { headers: { 'X-Admin-Secret': ADMIN_SECRET } })).status()).toBe(200)

  // after a reload the browser still knows its upload and sees the result
  await page.reload()
  await expect(mine.getByTestId('my-upload-status')).toHaveText('FREIGEGEBEN')
  const played = page.waitForResponse(r => r.url().includes('/api/v1/play/') && r.request().method() === 'POST')
  await mine.getByRole('button', { name: 'SHOUT fanfare' }).click()
  expect((await played).status()).toBe(200)
  expect(errors).toEqual([])
})

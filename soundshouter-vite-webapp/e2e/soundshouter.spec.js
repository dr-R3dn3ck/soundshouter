import { test, expect } from '@playwright/test'
import mqtt from 'mqtt'
import { ALL_NAMES, ALL_CATEGORIES, TOPIC } from './fixtures.js'

const rows = page => page.locator('tbody tr')
const rowNames = page => page.locator('tbody tr th')
const sidebar = page => page.locator('aside#logo-sidebar li')
const sidebarNames = page => page.locator('aside#logo-sidebar li button > span:last-child')
const footerSubcats = page => page.locator('footer ul[aria-label="Unterkategorien"] li')
const search = page => page.locator('input:visible').first()

async function soundId(request, name) {
  const sounds = await (await request.get('/api/v1/sounds?limit=1000')).json()
  return sounds.find(s => s.name === name).id
}

const sorted = async locator => (await locator.allInnerTexts()).map(t => t.trim()).sort()

let browserErrors = []
test.beforeEach(async ({ page }) => {
  browserErrors = []
  page.on('pageerror', e => browserErrors.push(e.message))
  page.on('console', m => { if (m.type() === 'error') browserErrors.push(m.text()) })
  await page.goto('/')
  await expect(rows(page)).toHaveCount(ALL_NAMES.length)
})

test.afterEach(() => {
  expect(browserErrors, 'no JS errors in the browser').toEqual([])
})

test('page loads and shows all imported sounds', async ({ page, request }) => {
  await expect(page.getByText('Soundshouter').first()).toBeVisible()
  // import order depends on the file system, so compare sorted
  await expect.poll(() => sorted(rowNames(page))).toEqual([...ALL_NAMES].sort())
  await expect.poll(() => sorted(sidebarNames(page))).toEqual([...ALL_CATEGORIES].sort()) // 12 > API default of 10

  const vader = rows(page).filter({ hasText: 'vader' })
  await expect(vader.locator('td').nth(1)).toHaveText('1') // duration in seconds
  // play count as the server has it (leaderboard.spec.js shouts before, depending on the import order)
  const vaderCount = (await (await request.get('/api/v1/sounds?limit=1000')).json()).find(s => s.name === 'vader').play_count
  await expect(vader.locator('td').nth(2)).toHaveText(String(vaderCount))
})

test('search filters by name', async ({ page }) => {
  await search(page).fill('o')
  await expect.poll(() => sorted(rowNames(page))).toEqual(['coin', 'intro', 'shotgun', 'yoda'])
  await search(page).fill('sho')
  await expect(rowNames(page)).toHaveText(['shotgun'])
  await search(page).fill('nothing-matches')
  await expect(rows(page)).toHaveCount(0)
  await search(page).fill('')
  await expect(rows(page)).toHaveCount(ALL_NAMES.length)
})

test('category and subcategory filter', async ({ page }) => {
  await sidebar(page).filter({ hasText: 'Movies' }).click()
  await expect.poll(() => sorted(rowNames(page))).toEqual(['intro', 'vader', 'yoda'])
  await expect(footerSubcats(page)).toHaveText(['StarWars'])

  await footerSubcats(page).filter({ hasText: 'StarWars' }).click()
  await expect.poll(() => sorted(rowNames(page))).toEqual(['vader', 'yoda'])

  await sidebar(page).filter({ hasText: 'Games' }).click()
  await expect.poll(() => sorted(rowNames(page))).toEqual(['coin', 'shotgun'])
  await expect(footerSubcats(page)).toHaveText(['Doom'])
  await footerSubcats(page).click()
  await expect(rowNames(page)).toHaveText(['shotgun'])
})

test('SHOUT posts to /api/v1/play/{id} and the id arrives via MQTT', async ({ page, request }) => {
  const id = await soundId(request, 'shotgun')

  const client = await mqtt.connectAsync(process.env.E2E_MQTT_URL, { clientId: 'e2e-listener', reconnectPeriod: 0 })
  try {
    await client.subscribeAsync(TOPIC)
    const received = new Promise(resolve => client.on('message', (topic, payload) => resolve({ topic, payload: payload.toString() })))

    const reqPromise = page.waitForRequest(r => r.method() === 'POST' && r.url().endsWith(`/api/v1/play/${id}`))
    const respPromise = page.waitForResponse(r => r.url().endsWith(`/api/v1/play/${id}`))
    await rows(page).filter({ hasText: 'shotgun' }).getByRole('button', { name: /SHOUT/ }).click()

    await reqPromise
    const resp = await respPromise
    expect(resp.status()).toBe(200)
    expect(await resp.json()).toBe(id)

    const msg = await Promise.race([received, new Promise((_, rej) => setTimeout(() => rej(new Error('no MQTT message')), 5000))])
    expect(msg).toEqual({ topic: TOPIC, payload: String(id) })
  } finally {
    await client.endAsync()
  }
})

// The real audio player (MQTT subscriber -> load file -> rodio output -> play count).
// By default it plays into ALSA's null device (see global-setup.js), so no audio
// hardware is needed; E2E_AUDIO=1 uses the real device. The sound files are silent.
test('audio player plays the sound and increments the play count', async ({ page, request }) => {
  const id = await soundId(request, 'coin')
  // other specs (pause.spec.js) play "coin" too: count from what it is now
  const playCount = async () => (await (await request.get('/api/v1/sounds?limit=1000')).json()).find(s => s.id === id).play_count
  const before = await playCount()
  await rows(page).filter({ hasText: 'coin' }).getByRole('button', { name: /SHOUT/ }).click()
  await expect.poll(playCount, { timeout: 5000 }).toBe(before + 1)
})

test('mobile: menu button (flowbite collapse) reveals the search', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 })
  const mobileSearch = page.locator('#navbar-search input')
  await expect(mobileSearch).toBeHidden()
  await page.getByRole('button', { name: 'Open main menu' }).click()
  await expect(mobileSearch).toBeVisible()
  await mobileSearch.fill('coin')
  await expect(rowNames(page)).toHaveText(['coin'])
})

test('mobile: category chips filter the list and SHOUT is reachable', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 740 })
  await expect(page.locator('aside#logo-sidebar')).toBeHidden()
  const chips = page.getByRole('list', { name: 'Kategorien' }).getByRole('button')
  await expect(chips).toHaveCount(ALL_CATEGORIES.length)
  const games = page.getByRole('list', { name: 'Kategorien' }).getByRole('button', { name: 'Games', exact: true })
  // the icon bar sits in the sticky footer and scrolls sideways when there are many categories
  await expect(page.getByRole('list', { name: 'Kategorien' }).getByRole('button').first()).toBeInViewport()
  await games.click()
  await expect.poll(() => sorted(rowNames(page))).toEqual(['coin', 'shotgun'])
  await expect(games).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('#sounds-label')).toHaveText('02 // SOUNDS // GAMES')
  const shout = rows(page).filter({ hasText: 'coin' }).getByRole('button', { name: /SHOUT/ })
  await expect(shout).toBeInViewport()
  const box = await shout.boundingBox()
  expect(box.height).toBeGreaterThanOrEqual(44) // touch target
  // no horizontal page scroll
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360)
})

test('desktop: collapsed sidebar is an icon rail that still filters', async ({ page }) => {
  await page.getByRole('button', { name: 'Kategorien einklappen' }).click()
  const rail = page.locator('aside#logo-sidebar')
  await expect(rail).toHaveClass(/w-16/)
  const movies = rail.getByRole('button', { name: 'Movies', exact: true })
  await expect(movies).toHaveAttribute('title', 'Movies')
  const box = await movies.boundingBox()
  expect(box.height).toBeGreaterThanOrEqual(44)
  await movies.click()
  await expect.poll(() => sorted(rowNames(page))).toEqual(['intro', 'vader', 'yoda'])
  await expect(movies).toHaveAttribute('aria-pressed', 'true')
  await page.getByRole('button', { name: 'Kategorien ausklappen' }).click()
  await expect(rail).toHaveClass(/w-64/)
})

test('favourites: heart, start page, quick selection, kept after reload', async ({ page }) => {
  await expect(page.getByRole('list', { name: 'Favoriten' })).toHaveCount(0)
  const heart = rows(page).filter({ hasText: 'coin' }).getByRole('button', { name: 'Favorit: coin' })
  await heart.click()
  await expect(heart).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByRole('list', { name: 'Favoriten' })).toHaveText('coin')

  await page.reload()
  await expect(rows(page)).toHaveCount(ALL_NAMES.length)
  await expect(page.getByRole('list', { name: 'Favoriten' })).toHaveText('coin')
  expect(await page.evaluate(() => localStorage.getItem('soundshouter.favorites'))).toMatch(/^\[\d+\]$/)

  // first entry of the quick selection filters to the favourites
  await expect(sidebarNames(page).first()).toHaveText('Favoriten')
  await sidebar(page).first().click()
  await expect(rowNames(page)).toHaveText(['coin'])

  // one tap in the favourites bar plays it
  const resp = page.waitForResponse(r => r.url().includes('/api/v1/play/') && r.request().method() === 'POST')
  await page.getByRole('button', { name: 'SHOUT coin', exact: true }).click()
  expect((await resp).status()).toBe(200)

  // phones: favourites entry first in the footer icon bar
  await page.setViewportSize({ width: 390, height: 844 })
  await expect(page.getByRole('list', { name: 'Kategorien' }).getByRole('button').first()).toHaveAttribute('aria-label', 'Favoriten')
})

test('embedded API docs are reachable', async ({ page }) => {
  await page.goto('/swagger-ui/')
  await expect(page.getByText('/api/v1/sounds').first()).toBeVisible()
})

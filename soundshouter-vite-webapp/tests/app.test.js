import { describe, it, expect, vi, beforeAll } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))
vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn() } }))
// the game needs a real canvas; here only a stand-in element is registered
vi.mock('../src/vendor/ml-games.js', () => {
  if (!customElements.get('ml-game')) customElements.define('ml-game', class extends HTMLElement {})
  return {}
})

import axios from '../src/js/axios'
import App from '../src/App.vue'

const RESPONSES = {
  '/api/v1/sounds?limit=1000': [
    { id: 1, name: 'vader', category_id: 1, subcategory_id: 10, duration: 2, play_count: 0 },
    { id: 2, name: 'shotgun', category_id: 2, subcategory_id: null, duration: 1, play_count: 4 },
  ],
  '/api/v1/categories?limit=1000': [{ id: 1, name: 'Movies' }, { id: 2, name: 'Games' }],
  '/api/v1/subcategories?limit=1000': [{ id: 10, name: 'StarWars', category_id: 1 }],
}

beforeAll(() => {
  vi.spyOn(console, 'log').mockImplementation(() => {})
  window.matchMedia = vi.fn().mockReturnValue({ matches: false })
  axios.get.mockImplementation(url => Promise.resolve({ data: RESPONSES[url] }))
  axios.post.mockResolvedValue({ data: 1 })
})

describe('App (with mocked API)', () => {
  it('loads data, filters, and shouts', async () => {
    const w = mount(App, { attachTo: document.body })
    await flushPromises()

    // initial load
    expect(axios.get).toHaveBeenCalledWith('/api/v1/sounds?limit=1000')
    const rowNames = () => w.findAll('tbody tr th').map(t => t.text())
    expect(rowNames()).toEqual(['vader', 'shotgun'])
    expect(w.findAll('aside li').map(l => l.text())).toEqual(['Movies', 'Games'])
    expect(w.findAll('aside li svg').map(s => s.attributes('data-icon'))).toEqual(['film', 'game'])

    // search
    await w.find('input').setValue('shot')
    expect(rowNames()).toEqual(['shotgun'])

    // category click -> sounds of category + its subcategories in the footer
    await w.findAll('aside li button')[0].trigger('click')
    expect(rowNames()).toEqual(['vader'])
    expect(w.find('#sounds-label').text()).toBe('02 // SOUNDS // MOVIES')
    expect(w.findAll('footer ul[aria-label=Unterkategorien] li').map(l => l.text())).toEqual(['StarWars'])
    expect(w.findAll('aside button[aria-pressed=true]').map(a => a.text())).toEqual(['Movies'])
    expect(w.find('tbody .ml-tag').text()).toBe('Movies') // category name instead of id

    // category icon bar (phones/tablets) filters the same way and shows the active one
    const chips = w.findAll('footer ul[aria-label=Kategorien] button')
    expect(chips.map(c => c.attributes('aria-label'))).toEqual(['Movies', 'Games'])
    await chips[1].trigger('click')
    expect(rowNames()).toEqual(['shotgun'])
    expect(chips[1].attributes('aria-pressed')).toBe('true')
    await w.findAll('aside li button')[0].trigger('click')

    // subcategory click
    await w.find('footer ul[aria-label=Unterkategorien] li').trigger('click')
    expect(rowNames()).toEqual(['vader'])

    // shout
    await w.find('tbody .ml-shout').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/play/1', null, { headers: { 'X-Nick': expect.any(String) } })

    w.unmount()
  })
})

describe('App: favourites and views', () => {
  it('favourites appear on the start page and in the quick selection', async () => {
    localStorage.clear()
    const { reloadFavorites } = await import('../src/js/favorites.js')
    reloadFavorites()
    const w = mount(App, { attachTo: document.body })
    await flushPromises()
    expect(w.find('section[aria-labelledby=favorites-title]').exists()).toBe(false)
    expect(w.findAll('aside li').map(l => l.text())).toEqual(['Movies', 'Games'])

    await w.find('button[aria-label="Favorit: shotgun"]').trigger('click')
    expect(w.find('ul[aria-label=Favoriten]').text()).toBe('shotgun')
    expect(w.findAll('aside li').map(l => l.text())).toEqual(['Favoriten', 'Movies', 'Games'])
    expect(w.find('aside li svg').attributes('data-icon')).toBe('heart')
    expect(JSON.parse(localStorage.getItem('soundshouter.favorites'))).toEqual([2])

    // the favourites entry filters the list
    await w.findAll('aside li button')[0].trigger('click')
    expect(w.findAll('tbody tr th').map(t => t.text())).toEqual(['shotgun'])
    expect(w.find('#sounds-label').text()).toContain('02 // SOUNDS // FAVORITEN')

    // one tap in the favourites bar plays the sound
    await w.find('button[aria-label="SHOUT shotgun"]').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/play/2', null, { headers: { 'X-Nick': expect.any(String) } })

    // removing the last favourite leaves the favourites view
    await w.find('button[aria-label="Favorit: shotgun"]').trigger('click')
    expect(w.findAll('tbody tr th').map(t => t.text())).toEqual(['vader', 'shotgun'])
    expect(w.findAll('aside li').map(l => l.text())).toEqual(['Movies', 'Games'])
    w.unmount()
  })

  it('switches views with the URL hash', async () => {
    window.location.hash = '#upload'
    const w = mount(App, { attachTo: document.body })
    await flushPromises()
    expect(w.find('#upload-files').exists()).toBe(true)
    expect(w.find('table').exists()).toBe(false)
    expect(w.find('nav a[aria-current=page]').text()).toBe('Hochladen')

    window.location.hash = '#admin'
    window.dispatchEvent(new HashChangeEvent('hashchange'))
    await flushPromises()
    expect(w.find('#admin-secret').exists()).toBe(true)

    // a category in the quick selection goes back to the sound list
    await w.findAll('aside li button')[0].trigger('click')
    expect(w.find('table').exists()).toBe(true)
    expect(window.location.hash).toBe('')
    w.unmount()
  })

  it('opens the easter egg with the logo or the Konami code and closes it with Esc', async () => {
    window.location.hash = ''
    const w = mount(App, { attachTo: document.body })
    await flushPromises()
    expect(w.find('[role=dialog]').exists()).toBe(false)
    expect(document.querySelector('ml-game')).toBeNull() // not loaded before

    const egg = w.find('button.ml-egg')
    for (let i = 0; i < 5; i++) await egg.trigger('click')
    await vi.waitFor(() => expect(document.querySelector('ml-game')).toBeTruthy(), { timeout: 5000 })
    expect(w.find('[role=dialog]').exists()).toBe(true)
    const game = document.querySelector('ml-game')
    expect(game.getAttribute('game')).toBe('treff')
    expect(game.getAttribute('room')).toBe('soundshouter')
    expect(game.getAttribute('server')).toBe('ws://' + window.location.host + '/api/v1/treff/ws')
    expect(typeof game.soundHook).toBe('function')
    expect(w.find('[data-testid=treff-players]').text()).toBe('Dabei: 1')
    game.dispatchEvent(new CustomEvent('ml-treff-players', { detail: { players: 2 } }))
    game.dispatchEvent(new CustomEvent('ml-treff-sound', { detail: { player: 'Kim', name: 'vader' } }))
    await flushPromises()
    expect(w.find('[data-testid=treff-players]').text()).toBe('Dabei: 2')
    expect(w.find('[data-testid=treff-last-sound]').text()).toBe('Kim ♪ vader')

    // sound switch is remembered
    const toggle = w.findAll('[role=dialog] button').find(b => b.text().startsWith('Sounds im Spiel'))
    expect(toggle.text()).toBe('Sounds im Spiel: an')
    await toggle.trigger('click')
    expect(toggle.text()).toBe('Sounds im Spiel: aus')
    expect(localStorage.getItem('soundshouter.treff.sounds')).toBe('off')
    localStorage.removeItem('soundshouter.treff.sounds')

    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', code: 'Escape' }))
    await flushPromises()
    expect(w.find('[role=dialog]').exists()).toBe(false)
    expect(document.querySelector('ml-game')).toBeNull()

    // Konami code, but not while typing in the search field
    const codes = ['ArrowUp', 'ArrowUp', 'ArrowDown', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'ArrowLeft', 'ArrowRight', 'KeyB', 'KeyA']
    const input = w.find('input').element
    codes.forEach(code => input.dispatchEvent(new KeyboardEvent('keydown', { code, bubbles: true })))
    await flushPromises()
    expect(w.find('[role=dialog]').exists()).toBe(false)
    codes.forEach(code => window.dispatchEvent(new KeyboardEvent('keydown', { code })))
    await vi.waitFor(() => expect(document.querySelector('ml-game')).toBeTruthy(), { timeout: 5000 })
    expect(w.find('[role=dialog]').exists()).toBe(true)
    await w.find('button[aria-label="Spiel schließen (Esc)"]').trigger('click')
    expect(w.find('[role=dialog]').exists()).toBe(false)
    w.unmount()
  })
})

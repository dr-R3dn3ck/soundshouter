import { describe, it, expect, vi, beforeAll } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))
vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn() } }))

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
    expect(w.find('main .ml-label').text()).toBe('02 // SOUNDS // MOVIES')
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
    await w.find('tbody button').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/play/1')

    w.unmount()
  })
})

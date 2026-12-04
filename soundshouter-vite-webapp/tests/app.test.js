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

    // search
    await w.find('input').setValue('shot')
    expect(rowNames()).toEqual(['shotgun'])

    // category click -> sounds of category + its subcategories in the footer
    await w.findAll('aside li')[0].trigger('click')
    expect(rowNames()).toEqual(['vader'])
    expect(w.findAll('footer li').map(l => l.text())).toEqual(['StarWars'])

    // subcategory click
    await w.find('footer li').trigger('click')
    expect(rowNames()).toEqual(['vader'])

    // shout
    await w.find('tbody button').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/play/1')

    w.unmount()
  })
})

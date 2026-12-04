import { describe, it, expect, vi, beforeEach } from 'vitest'

vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn() } }))

import axios from '../src/js/axios'
import * as data from '../src/js/data.js'

const SOUNDS = [
  { id: 1, name: 'vader breathing', category_id: 1, subcategory_id: 10, duration: 2, play_count: 0 },
  { id: 2, name: 'Vader NO', category_id: 1, subcategory_id: null, duration: 1, play_count: 3 },
  { id: 3, name: 'doom shotgun', category_id: 2, subcategory_id: 20, duration: 1, play_count: 1 },
]
const SUBCATS = [
  { id: 10, name: 'StarWars', category_id: 1 },
  { id: 20, name: 'Doom', category_id: 2 },
]

function names(list) { return list.value.map(s => s.name) }

beforeEach(() => {
  vi.clearAllMocks()
  vi.spyOn(console, 'log').mockImplementation(() => {})
  data.sounds.value = SOUNDS.map(s => ({ ...s }))
  data.subcategories.value = SUBCATS.map(s => ({ ...s }))
  data.categories.value = []
  data.soundsFiltered.value = []
  data.subcategoriesFiltered.value = []
})

describe('filterSounds (search box)', () => {
  it('empty filter shows all sounds', () => {
    data.filterSounds('')
    expect(names(data.soundsFiltered)).toEqual(['vader breathing', 'Vader NO', 'doom shotgun'])
  })

  it('filters by substring of the name', () => {
    data.filterSounds('shot')
    expect(names(data.soundsFiltered)).toEqual(['doom shotgun'])
  })

  it('is case sensitive (current behaviour)', () => {
    data.filterSounds('vader')
    expect(names(data.soundsFiltered)).toEqual(['vader breathing'])
  })

  it('no match gives an empty list', () => {
    data.filterSounds('xyz')
    expect(data.soundsFiltered.value).toEqual([])
  })

  it('skips entries without name', () => {
    data.sounds.value.push({ id: 9 })
    data.filterSounds('')
    expect(data.soundsFiltered.value).toHaveLength(3)
  })
})

describe('category / subcategory filters', () => {
  it('filterSubCategories selects subcategories and sounds of a category', () => {
    data.filterSubCategories(1)
    expect(data.subcategoriesFiltered.value.map(s => s.name)).toEqual(['StarWars'])
    expect(names(data.soundsFiltered)).toEqual(['vader breathing', 'Vader NO'])
  })

  it('filterSubCategories replaces a previous selection', () => {
    data.filterSubCategories(1)
    data.filterSubCategories(2)
    expect(data.subcategoriesFiltered.value.map(s => s.name)).toEqual(['Doom'])
    expect(names(data.soundsFiltered)).toEqual(['doom shotgun'])
  })

  it('filterSoundsBySubCatergorie selects sounds of a subcategory', () => {
    data.filterSoundsBySubCatergorie(10)
    expect(names(data.soundsFiltered)).toEqual(['vader breathing'])
  })

  it('unknown ids give empty lists', () => {
    data.filterSubCategories(99)
    expect(data.subcategoriesFiltered.value).toEqual([])
    expect(data.soundsFiltered.value).toEqual([])
  })
})

describe('API calls', () => {
  it('getSounds requests up to 1000 sounds and fills the lists', async () => {
    data.sounds.value = []
    axios.get.mockResolvedValue({ data: SOUNDS })
    await data.getSounds()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/sounds?limit=1000')
    expect(data.sounds.value).toHaveLength(3)
    expect(data.soundsFiltered.value).toHaveLength(3)
  })

  it('getCategories / getSubcategories store the response', async () => {
    axios.get.mockResolvedValueOnce({ data: [{ id: 1, name: 'Movies' }] })
    await data.getCategories()
    expect(data.categories.value).toEqual([{ id: 1, name: 'Movies' }])

    axios.get.mockResolvedValueOnce({ data: SUBCATS })
    await data.getSubcategories()
    expect(data.subcategories.value).toEqual(SUBCATS)
  })

  it('categories and subcategories are requested with limit=1000 (API default would be 10)', async () => {
    axios.get.mockResolvedValue({ data: [] })
    await data.getCategories()
    await data.getSubcategories()
    expect(axios.get).toHaveBeenNthCalledWith(1, '/api/v1/categories?limit=1000')
    expect(axios.get).toHaveBeenNthCalledWith(2, '/api/v1/subcategories?limit=1000')
  })

  it('more than 10 categories all reach the UI state', async () => {
    const many = Array.from({ length: 12 }, (_, i) => ({ id: i + 1, name: `cat${i}` }))
    axios.get.mockResolvedValueOnce({ data: many })
    await data.getCategories()
    expect(data.categories.value).toHaveLength(12)
  })

  it('more than 1000 sounds are fetched page by page', async () => {
    data.sounds.value = []
    const page = (from, n) => Array.from({ length: n }, (_, i) => ({ id: from + i, name: `s${from + i}`, category_id: 1 }))
    axios.get.mockReset()
    axios.get
      .mockResolvedValueOnce({ data: page(1, 1000) })
      .mockResolvedValueOnce({ data: page(1001, 1000) })
      .mockResolvedValueOnce({ data: page(2001, 5) })
    await data.getSounds()
    expect(axios.get.mock.calls.map(c => c[0])).toEqual([
      '/api/v1/sounds?limit=1000',
      '/api/v1/sounds?limit=1000&skip=1000',
      '/api/v1/sounds?limit=1000&skip=2000',
    ])
    expect(data.sounds.value).toHaveLength(2005)
    expect(data.sounds.value.at(-1).id).toBe(2005)
    expect(data.soundsFiltered.value).toHaveLength(2005)
  })

  it('an error on a later page leaves the sound list unchanged', async () => {
    data.sounds.value = []
    axios.get.mockReset()
    axios.get
      .mockResolvedValueOnce({ data: Array.from({ length: 1000 }, (_, i) => ({ id: i + 1, name: 'x' })) })
      .mockRejectedValueOnce(new Error('offline'))
    await expect(data.getSounds()).resolves.toBeUndefined()
    expect(data.sounds.value).toEqual([])
    data.sounds.value = SOUNDS.slice()
  })

  it('network errors are swallowed and leave the lists unchanged', async () => {
    axios.get.mockRejectedValue(new Error('offline'))
    await expect(data.getSounds()).resolves.toBeUndefined()
    await expect(data.getCategories()).resolves.toBeUndefined()
    expect(data.sounds.value).toHaveLength(3)
    expect(data.categories.value).toEqual([])
  })

  it('shoutNow posts the sound id to the play endpoint', () => {
    axios.post.mockResolvedValue({ data: 7 })
    data.shoutNow(7)
    expect(axios.post).toHaveBeenCalledWith('/api/v1/play/7', null, { headers: { 'X-Nick': expect.any(String) } })
  })

  it('shoutNow does not throw on errors', async () => {
    axios.post.mockRejectedValue(new Error('503'))
    expect(() => data.shoutNow(1)).not.toThrow()
  })
})

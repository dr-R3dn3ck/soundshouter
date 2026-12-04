import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn(), patch: vi.fn(), delete: vi.fn() } }))

import axios from '../src/js/axios'
import AdminSounds from '../src/components/AdminSounds.vue'
import AdminView from '../src/components/AdminView.vue'
import AdminCategories from '../src/components/AdminCategories.vue'

const CATS = [{ id: 1, name: 'Movies' }, { id: 2, name: 'Games' }]
const SUBS = [{ id: 5, name: 'StarWars', category_id: 1 }]
const SOUNDS = [
  { id: 7, name: 'vader', duration: 3, play_count: 4, category_id: 1, subcategory_id: 5, hidden: false, has_original: false },
  { id: 8, name: 'coin', duration: 1, play_count: 0, category_id: 2, subcategory_id: null, hidden: true, has_original: true },
]
// decoded audio stand-in: 3 s mono at 1 kHz
const buffer = { sampleRate: 1000, numberOfChannels: 1, length: 3000, duration: 3, getChannelData: () => new Float32Array(3000) }
const headers = () => ({ 'X-Admin-Secret': 's' })

beforeEach(() => {
  vi.clearAllMocks()
  axios.get.mockImplementation(url => url.startsWith('/api/v1/admin/sounds?')
    ? Promise.resolve({ data: { total: 2, items: SOUNDS } })
    : Promise.resolve({ data: new Blob([new Uint8Array(10)]) }))
  axios.post.mockResolvedValue({ data: {} })
  axios.patch.mockResolvedValue({ data: {} })
  axios.delete.mockResolvedValue({})
})

function mountSounds() {
  return mount(AdminSounds, { props: { headers, categories: CATS, subcategories: SUBS, decode: async () => buffer }, attachTo: document.body })
}

describe('admin: approved sounds', () => {
  it('lists all sounds incl. withdrawn ones, searches and filters', async () => {
    vi.useFakeTimers()
    const w = mountSounds()
    await flushPromises()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/admin/sounds?limit=25&skip=0', { headers: { 'X-Admin-Secret': 's' } })
    expect(w.find('[data-testid=admin-sound-count]').text()).toBe('2 Sounds')
    expect(w.find('[data-admin-sound=vader]').text()).toContain('Movies > StarWars · 3.00 s · 4×')
    expect(w.find('[data-admin-sound=coin]').text()).toContain('ZURÜCKGEZOGEN')
    expect(w.find('[data-admin-sound=coin]').text()).toContain('ZUGESCHNITTEN')
    await w.find('#admin-sound-search').setValue('vad')
    vi.advanceTimersByTime(300)
    await flushPromises()
    expect(axios.get).toHaveBeenLastCalledWith('/api/v1/admin/sounds?limit=25&skip=0&q=vad', expect.anything())
    await w.find('#admin-sound-category').setValue('1')
    await flushPromises()
    expect(axios.get).toHaveBeenLastCalledWith('/api/v1/admin/sounds?limit=25&skip=0&q=vad&category=1', expect.anything())
    vi.useRealTimers()
    w.unmount()
  })

  it('withdraw, restore and delete (with confirmation)', async () => {
    const w = mountSounds()
    await flushPromises()
    await w.find('[data-admin-sound=vader]').findAll('button').find(b => b.text() === 'Zurückziehen').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/sounds/7/hide', null, { headers: { 'X-Admin-Secret': 's' } })
    await flushPromises()
    expect(w.text()).toContain('„vader“ ist zurückgezogen.')
    expect(w.emitted('changed')).toHaveLength(1)
    await w.find('[data-admin-sound=coin]').findAll('button').find(b => b.text() === 'Wiederherstellen').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/sounds/8/show', null, expect.anything())
    const confirm = vi.spyOn(window, 'confirm').mockReturnValueOnce(false).mockReturnValueOnce(true)
    const del = w.find('button[aria-label="vader endgültig löschen"]')
    await del.trigger('click')
    expect(axios.delete).not.toHaveBeenCalled()
    await del.trigger('click')
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/admin/sounds/7', expect.anything())
    expect(confirm).toHaveBeenCalledTimes(2)
    w.unmount()
  })

  it('edit: trims with the upload editor and corrects name/category', async () => {
    const w = mountSounds()
    await flushPromises()
    await w.find('[data-admin-sound=vader]').findAll('button').find(b => b.text() === 'Bearbeiten').trigger('click')
    await flushPromises()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/admin/sounds/7/audio', { headers: { 'X-Admin-Secret': 's' }, responseType: 'blob' })
    const dialog = w.find('[role=dialog]')
    expect(dialog.find('#name-edit-7').element.value).toBe('vader')
    expect(dialog.find('#cat-edit-7').element.value).toBe('Movies')
    expect(dialog.find('#sub-edit-7').element.value).toBe('StarWars')
    expect(dialog.find('#end-edit-7').element.value).toBe('3')
    await dialog.find('#start-edit-7').setValue(0.5)
    await dialog.find('#end-edit-7').setValue(1.5)
    await dialog.find('#name-edit-7').setValue('Darth')
    await dialog.findAll('button').find(b => b.text() === 'Speichern').trigger('click')
    await flushPromises()
    expect(axios.patch).toHaveBeenCalledWith('/api/v1/admin/sounds/7', { name: 'Darth' }, expect.anything())
    const [url, form] = axios.post.mock.calls[0]
    expect(url).toBe('/api/v1/admin/sounds/7/audio')
    expect(form.get('file').size).toBe(44 + 1000 * 2) // 1 s snippet as WAV
    expect(w.find('[role=dialog]').exists()).toBe(false)
    expect(w.text()).toContain('„Darth“ gespeichert.')
    w.unmount()
  })

  it('untouched audio is not uploaded again; "restore original" for trimmed sounds', async () => {
    const w = mountSounds()
    await flushPromises()
    await w.find('[data-admin-sound=coin]').findAll('button').find(b => b.text() === 'Bearbeiten').trigger('click')
    await flushPromises()
    const dialog = w.find('[role=dialog]')
    await dialog.findAll('button').find(b => b.text() === 'Original wiederherstellen').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/sounds/8/restore', null, expect.anything())
    await w.find('[data-admin-sound=vader]').findAll('button').find(b => b.text() === 'Bearbeiten').trigger('click')
    await flushPromises()
    await w.find('[role=dialog]').findAll('button').find(b => b.text() === 'Speichern').trigger('click')
    await flushPromises()
    expect(axios.patch).not.toHaveBeenCalled()
    expect(axios.post.mock.calls.filter(c => c[0].endsWith('/audio'))).toHaveLength(0)
    w.unmount()
  })

  it('admin view has tabs for pending uploads and approved sounds', async () => {
    sessionStorage.setItem('soundshouter.adminSecret', 's')
    axios.get.mockImplementation(url => url === '/api/v1/admin/uploads' ? Promise.resolve({ data: [] })
      : url === '/api/v1/admin/check' ? Promise.resolve({ status: 204 })
      : Promise.resolve({ data: { total: 2, items: SOUNDS } }))
    const w = mount(AdminView, { props: { categories: CATS, subcategories: SUBS }, attachTo: document.body })
    await flushPromises()
    const tabs = w.findAll('[role=tab]')
    expect(tabs.map(t => t.text())).toEqual(['Ausstehend (0)', 'Freigegebene Sounds', 'Kategorien'])
    await tabs[1].trigger('click')
    await flushPromises()
    expect(tabs[1].attributes('aria-selected')).toBe('true')
    expect(w.find('[data-admin-sound=vader]').exists()).toBe(true)
    sessionStorage.clear()
    w.unmount()
  })

  it('sets the category for several selected sounds at once', async () => {
    const w = mountSounds()
    await flushPromises()
    expect(w.find('[data-testid=bulk-bar]').exists()).toBe(false)
    await w.find('input[aria-label="vader auswählen"]').setValue(true)
    await w.find('input[aria-label="coin auswählen"]').setValue(true)
    const bar = w.find('[data-testid=bulk-bar]')
    expect(bar.text()).toContain('2 ausgewählt')
    await bar.find('#bulk-category').setValue('Neu')
    await bar.findAll('button').find(b => b.text() === 'Für Auswahl setzen').trigger('click')
    await flushPromises()
    expect(axios.patch.mock.calls.map(c => [c[0], c[1]])).toEqual([
      ['/api/v1/admin/sounds/7', { category: 'Neu', subcategory: '' }],
      ['/api/v1/admin/sounds/8', { category: 'Neu', subcategory: '' }],
    ])
    expect(w.text()).toContain('2 Sounds jetzt in „Neu“.')
    expect(w.find('[data-testid=bulk-bar]').exists()).toBe(false)
    w.unmount()
  })
})

describe('admin: categories', () => {
  const OVERVIEW = [
    { id: 2, name: 'Games', sounds: 1, subcategories: [] },
    { id: 3, name: 'Leer', sounds: 0, subcategories: [] },
    { id: 1, name: 'Movies', sounds: 2, subcategories: [{ id: 5, name: 'StarWars', sounds: 1 }, { id: 6, name: 'Nichts', sounds: 0 }] },
  ]
  beforeEach(() => { axios.get.mockResolvedValue({ data: OVERVIEW }) })

  it('rename, move, delete only empty ones, merge', async () => {
    const w = mount(AdminCategories, { props: { headers }, attachTo: document.body })
    await flushPromises()
    const movies = w.find('[data-admin-category=Movies]')
    expect(movies.text()).toContain('2 Sounds')
    expect(w.find('button[aria-label="Kategorie Movies löschen"]').attributes('disabled')).toBeDefined()
    expect(w.find('button[aria-label="Kategorie Leer löschen"]').attributes('disabled')).toBeUndefined()
    expect(w.find('button[aria-label="Unterkategorie StarWars löschen"]').attributes('disabled')).toBeDefined()
    // rename
    await w.find('#cat-name-1').setValue('Filme')
    await movies.findAll('button').find(b => b.text() === 'Umbenennen').trigger('click')
    await flushPromises()
    expect(axios.patch).toHaveBeenCalledWith('/api/v1/admin/categories/1', { name: 'Filme' }, expect.anything())
    expect(w.emitted('changed')).toHaveLength(1)
    // move a subcategory
    await w.find('select[aria-label="StarWars verschieben nach"]').setValue('2')
    await flushPromises()
    expect(axios.patch).toHaveBeenCalledWith('/api/v1/admin/subcategories/5', { category_id: 2 }, expect.anything())
    // delete an empty one
    await w.find('button[aria-label="Unterkategorie Nichts löschen"]').trigger('click')
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/admin/subcategories/6', expect.anything())
    // merge with confirmation
    vi.spyOn(window, 'confirm').mockReturnValue(true)
    await w.find('select[aria-label="Leer zusammenführen mit"]').setValue('2')
    await w.find('[data-admin-category=Leer]').findAll('button').find(b => b.text() === 'Zusammenführen').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/categories/3/merge', { into: 2 }, expect.anything())
    w.unmount()
  })

  it('shows the server message on a conflict', async () => {
    axios.patch.mockRejectedValueOnce({ response: { status: 409, data: { error: 'Es gibt schon eine Kategorie mit diesem Namen. Zusammenführen?' } } })
    const w = mount(AdminCategories, { props: { headers }, attachTo: document.body })
    await flushPromises()
    await w.find('#cat-name-1').setValue('games')
    await w.find('[data-admin-category=Movies]').findAll('button').find(b => b.text() === 'Umbenennen').trigger('click')
    await flushPromises()
    expect(w.find('[role=alert]').text()).toContain('Es gibt schon eine Kategorie')
    w.unmount()
  })
})


import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))
vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn(), delete: vi.fn() } }))

import axios from '../src/js/axios'
import { favorites, reloadFavorites } from '../src/js/favorites.js'
import SoundElement from '../src/components/SoundElement.vue'
import FavoritesBar from '../src/components/FavoritesBar.vue'
import UploadView from '../src/components/UploadView.vue'
import AdminView from '../src/components/AdminView.vue'

beforeEach(() => {
  vi.clearAllMocks()
  localStorage.clear()
  sessionStorage.clear()
  reloadFavorites()
})

describe('favourite heart', () => {
  it('toggles the sound in the favourites', async () => {
    const w = mount(SoundElement, { props: { id: 4, name: 'vader', duration: 1, play_count: 0, category_id: 1 } })
    const heart = w.find('button[aria-label="Favorit: vader"]')
    expect(heart.attributes('aria-pressed')).toBe('false')
    await heart.trigger('click')
    expect(favorites.value).toEqual([4])
    expect(heart.attributes('aria-pressed')).toBe('true')
    await heart.trigger('click')
    expect(favorites.value).toEqual([])
  })

  it('FavoritesBar shows favourites and shouts on click', async () => {
    expect(mount(FavoritesBar, { props: { sounds: [] } }).find('section').exists()).toBe(false)
    const w = mount(FavoritesBar, { props: { sounds: [{ id: 1, name: 'vader' }, { id: 2, name: 'coin' }] } })
    expect(w.findAll('li').map(l => l.text())).toEqual(['vader', 'coin'])
    await w.find('button[aria-label="SHOUT coin"]').trigger('click')
    expect(w.emitted('shout')[0][0]).toBe(2)
  })
})

// decoded audio stand-in: 3 s mono at 1 kHz
const fakeBuffer = { sampleRate: 1000, numberOfChannels: 1, length: 3000, duration: 3, getChannelData: () => new Float32Array(3000) }
const file = (name) => new File([new Uint8Array(10)], name, { type: 'audio/mpeg' })

async function uploadWith(files, decode = async () => fakeBuffer) {
  const w = mount(UploadView, { props: { categories: [{ id: 1, name: 'Movies' }], subcategories: [{ id: 5, name: 'StarWars', category_id: 1 }], maxSeconds: 30, decode } })
  const input = w.find('#upload-files')
  Object.defineProperty(input.element, 'files', { value: files, configurable: true })
  await input.trigger('change')
  await flushPromises()
  return w
}

describe('upload form', () => {
  it('trims each file and uploads only the snippet as WAV', async () => {
    axios.post.mockResolvedValue({ status: 201, data: {} })
    const w = await uploadWith([file('darth_vader.mp3'), file('coin.mp3')])
    const items = w.findAll('li[data-file]')
    expect(items).toHaveLength(2)
    expect(w.find('#name-1').element.value).toBe('darth vader')
    expect(w.find('[data-testid=length]').text()).toContain('3.00 s von 3.00 s')

    await w.find('#start-1').setValue(0.5)
    await w.find('#end-1').setValue(1.5)
    await w.find('#upload-category').setValue('Movies')
    await w.find('#upload-subcategory').setValue('StarWars')
    expect(w.findAll('#upload-subcategory-list [role=option]').map(o => o.text())).toEqual(['StarWars'])
    await w.find('form').trigger('submit')
    await flushPromises()

    expect(axios.post).toHaveBeenCalledTimes(2)
    const [url, form] = axios.post.mock.calls[0]
    expect(url).toBe('/api/v1/uploads')
    expect(form.get('name')).toBe('darth vader')
    expect(form.get('category')).toBe('Movies')
    expect(form.get('subcategory')).toBe('StarWars')
    const blob = form.get('file')
    expect(blob.type).toBe('audio/wav')
    expect(blob.size).toBe(44 + 1000 * 2) // 1 s snippet, not the 3 s file
    expect(axios.post.mock.calls[1][1].get('file').size).toBe(44 + 3000 * 2)
    expect(w.text()).toContain('HOCHGELADEN · WARTET AUF FREIGABE')
    expect(w.text()).toContain('+2 HOCHGELADEN')
  })

  it('marks a new category and needs one before uploading', async () => {
    const w = await uploadWith([file('a.mp3')])
    const submit = w.find('button[type=submit]')
    expect(submit.attributes('disabled')).toBeDefined()
    await w.find('#upload-category').setValue('Brandneu')
    expect(w.text()).toContain('neue Kategorie, wird mit der Freigabe angelegt')
    expect(submit.attributes('disabled')).toBeUndefined()
  })

  it('blocks snippets longer than the limit', async () => {
    const long = { ...fakeBuffer, length: 40000, duration: 40 }
    const w = await uploadWith([file('long.mp3')], async () => long)
    expect(w.find('#end-1').element.value).toBe('30') // preselected to the limit
    await w.find('#upload-category').setValue('Movies')
    await w.find('#end-1').setValue(35)
    expect(w.find('[data-testid=length]').text()).toContain('max. 30 s')
    expect(w.find('button[type=submit]').attributes('disabled')).toBeDefined()
  })

  it('shows files it cannot decode and server errors', async () => {
    let w = await uploadWith([file('broken.txt')], async () => { throw new Error('nope') })
    expect(w.text()).toContain('Diese Datei kann ich nicht lesen')

    axios.post.mockRejectedValue({ response: { status: 422, data: { error: 'Datei ist keine lesbare Audiodatei' } } })
    w = await uploadWith([file('a.mp3')])
    await w.find('#upload-category').setValue('Movies')
    await w.find('form').trigger('submit')
    await flushPromises()
    expect(w.find('[role=alert]').text()).toBe('Datei ist keine lesbare Audiodatei')
  })
})

describe('admin view', () => {
  const pending = [{ id: 7, name: 'vader', category: 'Movies', subcategory: null, duration: 1, size: 2048, created_at: '2026-12-04 20:00:00' }]

  async function signIn(w, secret) {
    await w.find('#admin-secret').setValue(secret)
    await w.find('form').trigger('submit')
    await flushPromises()
  }

  it('explains a wrong secret and disabled admin', async () => {
    axios.get.mockRejectedValueOnce({ response: { status: 401 } })
    const w = mount(AdminView)
    await signIn(w, 'falsch')
    expect(w.find('[role=alert]').text()).toBe('Das Secret stimmt nicht.')
    axios.get.mockRejectedValueOnce({ response: { status: 403 } })
    await signIn(w, 'egal')
    expect(w.find('[role=alert]').text()).toContain('[admin]')
    expect(sessionStorage.getItem('soundshouter.adminSecret')).toBeNull()
  })

  it('signs in, lists, approves with corrections and rejects', async () => {
    axios.get.mockImplementation(url => Promise.resolve({ data: url.endsWith('/admin/uploads') ? structuredClone(pending.concat({ ...pending[0], id: 8, name: 'spam' })) : null }))
    axios.post.mockResolvedValue({ data: { id: 1 } })
    axios.delete.mockResolvedValue({ status: 204 })
    const w = mount(AdminView, { props: { categories: [{ id: 1, name: 'Movies' }] } })
    await signIn(w, 'geheim')

    expect(axios.get).toHaveBeenCalledWith('/api/v1/admin/check', { headers: { 'X-Admin-Secret': 'geheim' } })
    expect(sessionStorage.getItem('soundshouter.adminSecret')).toBe('geheim')
    expect(w.findAll('li[data-upload]')).toHaveLength(2)

    await w.find('#a-name-7').setValue('Darth Vader')
    await w.findAll('button').find(b => b.text() === 'Freigeben').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/uploads/7/approve',
      { name: 'Darth Vader', category: 'Movies', subcategory: '' }, { headers: { 'X-Admin-Secret': 'geheim' } })
    expect(w.emitted('approved')).toHaveLength(1)
    expect(w.text()).toContain('„Darth Vader“ ist freigegeben.')

    await w.findAll('button').find(b => b.text() === 'Ablehnen').trigger('click')
    await flushPromises()
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/admin/uploads/8', { headers: { 'X-Admin-Secret': 'geheim' } })
    expect(w.text()).toContain('Nichts zu tun')

    await w.findAll('button').find(b => b.text() === 'Abmelden').trigger('click')
    expect(sessionStorage.getItem('soundshouter.adminSecret')).toBeNull()
    expect(w.find('#admin-secret').exists()).toBe(true)
  })

  it('remembers the secret for the session', async () => {
    sessionStorage.setItem('soundshouter.adminSecret', 'geheim')
    axios.get.mockResolvedValue({ data: [] })
    const w = mount(AdminView)
    await flushPromises()
    expect(w.find('#admin-secret').exists()).toBe(false)
    expect(w.text()).toContain('0 warten auf Freigabe')
  })
})

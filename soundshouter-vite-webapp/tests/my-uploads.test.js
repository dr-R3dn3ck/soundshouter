import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn() } }))

import axios from '../src/js/axios'
import { myUploads, addUpload, removeUpload, refreshUploads, reloadMyUploads, UPLOADS_KEY, MAX_UPLOADS } from '../src/js/myUploads.js'
import MyUploads from '../src/components/MyUploads.vue'

const tok = i => i.toString(16).padStart(32, '0')

beforeEach(() => {
  localStorage.clear(); reloadMyUploads(); vi.clearAllMocks()
  vi.spyOn(console, 'log').mockImplementation(() => {})
})

describe('Meine Uploads: storage', () => {
  it('survives broken JSON and keeps only plausible entries', () => {
    localStorage.setItem(UPLOADS_KEY, '{kaputt')
    reloadMyUploads()
    expect(myUploads.value).toEqual([])
    localStorage.setItem(UPLOADS_KEY, JSON.stringify([{ token: tok(1), name: 'ok' }, { name: 'ohne token' }, 5, null]))
    reloadMyUploads()
    expect(myUploads.value.map(u => u.name)).toEqual(['ok'])
  })

  it('stores metadata, newest first, at most 200', () => {
    for (let i = 0; i < MAX_UPLOADS + 5; i++) addUpload({ token: tok(i), name: `s${i}`, category: 'Games', duration: 1 })
    expect(myUploads.value).toHaveLength(MAX_UPLOADS)
    expect(myUploads.value[0].name).toBe(`s${MAX_UPLOADS + 4}`)
    expect(myUploads.value[0].status).toBe('pending')
    expect(JSON.parse(localStorage.getItem(UPLOADS_KEY))).toHaveLength(MAX_UPLOADS)
    removeUpload(tok(MAX_UPLOADS + 4))
    expect(myUploads.value[0].name).toBe(`s${MAX_UPLOADS + 3}`)
    addUpload({ name: 'ohne token' })
    expect(myUploads.value).toHaveLength(MAX_UPLOADS - 1)
  })

  it('takes the status from the server, keeps the rest', async () => {
    addUpload({ token: tok(1), name: 'eins', category: 'Games' })
    addUpload({ token: tok(2), name: 'zwei', category: 'Games' })
    addUpload({ token: tok(3), name: 'drei', category: 'Games' })
    const post = vi.fn().mockResolvedValue({ data: {
      [tok(1)]: { status: 'approved', sound_id: 9, name: 'Eins!', category: 'Movies', subcategory: null },
      [tok(2)]: { status: 'rejected' },
      [tok(3)]: { status: 'unknown' },
    } })
    expect(await refreshUploads(post)).toBe(true)
    expect(post).toHaveBeenCalledWith('/api/v1/uploads/status', { tokens: [tok(3), tok(2), tok(1)] })
    const by = n => myUploads.value.find(u => u.token === tok(n))
    expect(by(1)).toMatchObject({ status: 'approved', sound_id: 9, name: 'Eins!', category: 'Movies' })
    expect(by(2).status).toBe('rejected')
    expect(by(3).status).toBe('pending')
    expect(await refreshUploads(vi.fn().mockRejectedValue(new Error('offline')))).toBe(false)
    // 429: one retry
    const again = vi.fn().mockRejectedValueOnce({ response: { status: 429 } }).mockResolvedValue({ data: { [tok(2)]: { status: 'pending' } } })
    expect(await refreshUploads(again, 1)).toBe(true)
    expect(again).toHaveBeenCalledTimes(2)
    expect(by(1).status).toBe('approved')
  })
})

describe('Meine Uploads: view', () => {
  it('shows each status, SHOUT and heart for approved ones, remove', async () => {
    addUpload({ token: tok(1), name: 'warte', category: 'Games' })
    addUpload({ token: tok(2), name: 'frei', category: 'Movies', subcategory: 'StarWars' })
    addUpload({ token: tok(3), name: 'nein', category: 'Games' })
    axios.post.mockImplementation(url => url === '/api/v1/uploads/status'
      ? Promise.resolve({ data: { [tok(2)]: { status: 'approved', sound_id: 4, name: 'frei', category: 'Movies', subcategory: 'StarWars' }, [tok(3)]: { status: 'rejected' } } })
      : Promise.resolve({ data: 4 }))
    const w = mount(MyUploads)
    await flushPromises()
    const row = n => w.find(`[data-my-upload="${n}"]`)
    expect(row('warte').find('[data-testid=my-upload-status]').text()).toBe('AUSSTEHEND')
    expect(row('frei').find('[data-testid=my-upload-status]').text()).toBe('FREIGEGEBEN')
    expect(row('frei').find('[data-testid=my-upload-status]').classes()).toContain('ml-tag--malz')
    expect(row('nein').find('[data-testid=my-upload-status]').text()).toBe('ABGELEHNT')
    expect(row('warte').find('button[aria-label^="SHOUT"]').exists()).toBe(false)
    await row('frei').find('button[aria-label="SHOUT frei"]').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/play/4', null, expect.anything())
    await row('frei').find('button[aria-label="Favorit: frei"]').trigger('click')
    expect(row('frei').find('button[aria-label="Favorit: frei"]').attributes('aria-pressed')).toBe('true')
    await row('nein').find('button[aria-label="nein aus der Liste entfernen"]').trigger('click')
    expect(w.find('[data-my-upload="nein"]').exists()).toBe(false)
    w.unmount()
  })

  it('shows uploads that an admin withdrew later', async () => {
    addUpload({ token: tok(9), name: 'weg', category: 'Games' })
    axios.post.mockResolvedValue({ data: { [tok(9)]: { status: 'withdrawn', sound_id: 3, name: 'weg', category: 'Games' } } })
    const w = mount(MyUploads)
    await flushPromises()
    const row = w.find('[data-my-upload="weg"]')
    expect(row.find('[data-testid=my-upload-status]').text()).toBe('ZURÜCKGEZOGEN')
    expect(row.find('button[aria-label^="SHOUT"]').exists()).toBe(false)
    w.unmount()
  })
})


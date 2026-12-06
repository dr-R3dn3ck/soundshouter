import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'
import { nextTick } from 'vue'

vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn() } }))
vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))

import axios from '../src/js/axios'
import * as data from '../src/js/data.js'
import { paused, liveConnected, loadFailed, errorNotice, failedShout, showError, clearError, playErrorText, loadStatus } from '../src/js/status.js'
import { connectLive } from '../src/js/live.js'
import SoundElement from '../src/components/SoundElement.vue'
import AdminServer from '../src/components/AdminServer.vue'

const httpError = (status, body) => Object.assign(new Error(String(status)), { response: { status, data: body } })

beforeEach(() => {
  vi.clearAllMocks()
  vi.spyOn(console, 'error').mockImplementation(() => {})
  paused.value = false
  liveConnected.value = null
  loadFailed.value = false
  failedShout.value = null
  clearError()
})
afterEach(() => vi.useRealTimers())

describe('error messages', () => {
  it('explains why a SHOUT failed', () => {
    expect(playErrorText(httpError(503, { error: 'paused' }))).toMatch(/pausiert/)
    expect(playErrorText(httpError(429, { error: 'too_many' }))).toMatch(/Zu schnell/)
    expect(playErrorText(httpError(404))).toMatch(/gibt es nicht mehr/)
    expect(playErrorText(httpError(503))).toMatch(/nichts abspielen/)
    expect(playErrorText(new Error('Network Error'))).toMatch(/nicht erreichbar/)
    expect(playErrorText(httpError(500))).toMatch(/konnte nicht/)
  })

  it('shows an error for a few seconds', () => {
    vi.useFakeTimers()
    showError('kaputt')
    expect(errorNotice.value.text).toBe('kaputt')
    vi.advanceTimersByTime(4100)
    expect(errorNotice.value).toBeNull()
  })
})

describe('shoutNow', () => {
  it('resolves to true when the server accepted the sound', async () => {
    axios.post.mockResolvedValue({ data: 7 })
    await expect(data.shoutNow(7)).resolves.toBe(true)
    expect(errorNotice.value).toBeNull()
    expect(failedShout.value).toBeNull()
  })

  it('tells the user when the server refuses', async () => {
    axios.post.mockRejectedValue(httpError(429, { error: 'too_many' }))
    await expect(data.shoutNow(7)).resolves.toBe(false)
    expect(errorNotice.value.text).toMatch(/Zu schnell/)
    expect(failedShout.value.id).toBe(7)
    expect(paused.value).toBe(false)
  })

  it('learns from the answer that playback is paused', async () => {
    axios.post.mockRejectedValue(httpError(503, { error: 'paused' }))
    await data.shoutNow(3)
    expect(paused.value).toBe(true)
  })
})

describe('loading the lists', () => {
  it('remembers a failed load until the next attempt', async () => {
    axios.get.mockRejectedValue(new Error('offline'))
    await data.getSounds()
    expect(loadFailed.value).toBe(true)
    axios.get.mockResolvedValue({ data: [] })
    await data.reloadAll()
    expect(loadFailed.value).toBe(false)
  })
})

describe('loadStatus', () => {
  it('reads the pause state from the server', async () => {
    const http = { get: vi.fn().mockResolvedValue({ data: { paused: true } }) }
    await loadStatus(http)
    expect(http.get).toHaveBeenCalledWith('/api/v1/status')
    expect(paused.value).toBe(true)
  })
  it('keeps the state when the server does not answer', async () => {
    paused.value = true
    expect(await loadStatus({ get: vi.fn().mockRejectedValue(new Error('x')) })).toBeNull()
    expect(paused.value).toBe(true)
  })
})

describe('connectLive', () => {
  it('reports pause/resume and the connection state', () => {
    let instance
    class FakeSource {
      constructor() { this.handlers = {}; instance = this }
      addEventListener(t, f) { this.handlers[t] = f }
      close() {}
    }
    const controls = []
    const states = []
    connectLive(() => {}, FakeSource, () => {}, { onControl: c => controls.push(c), onState: s => states.push(s) })
    instance.onopen()
    instance.handlers.control({ data: '{"paused":true}' })
    instance.handlers.control({ data: 'kaputt' })
    instance.onerror()
    expect(controls).toEqual([{ paused: true }])
    expect(states).toEqual([true, false])
  })
})

describe('SoundElement', () => {
  it('takes the reward back when the SHOUT failed', async () => {
    const w = mount(SoundElement, { props: { id: 5, name: 'vader', duration: 1, play_count: 0, category_id: 1 } })
    await w.find('.ml-shout').trigger('click')
    const rewarded = w.html()
    failedShout.value = { id: 6, n: 1 } // another sound: nothing changes
    await nextTick()
    expect(w.html()).toBe(rewarded)
    failedShout.value = { id: 5, n: 2 }
    await nextTick()
    expect(w.html()).not.toBe(rewarded)
  })
})

describe('AdminServer', () => {
  const headers = () => ({ 'X-Admin-Secret': 's3cret' })
  const STATUS = { status: 'ok', paused: false, queue_connected: true, player: 'ok', playing: 2 }

  async function mounted(status = STATUS) {
    axios.get.mockResolvedValue({ data: status })
    const w = mount(AdminServer, { props: { headers } })
    await flushPromises()
    return w
  }
  const button = (w, text) => w.findAll('button').find(b => b.text().includes(text))

  it('shows the server state', async () => {
    const w = await mounted()
    const text = w.find('[data-testid="server-status"]').text()
    expect(text).toMatch(/läuft/)
    expect(text).toMatch(/player bereit/)
    expect(text).toMatch(/queue verbunden/)
    expect(text).toMatch(/2 spielen/)
  })

  it('names a missing audio device', async () => {
    const w = await mounted({ ...STATUS, player: 'no_audio_device' })
    expect(w.text()).toMatch(/kein Audiogerät/)
  })

  it('pauses and resumes with the admin secret', async () => {
    const w = await mounted()
    axios.post.mockResolvedValue({ data: { ...STATUS, paused: true } })
    await button(w, 'Pause').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/pause', null, { headers: headers() })
    expect(paused.value).toBe(true)
    expect(w.text()).toMatch(/pausiert/)

    axios.post.mockResolvedValue({ data: STATUS })
    await button(w, 'Fortsetzen').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenLastCalledWith('/api/v1/admin/resume', null, { headers: headers() })
    expect(paused.value).toBe(false)
  })

  it('shows an error when pausing fails', async () => {
    const w = await mounted()
    axios.post.mockRejectedValue(httpError(401))
    await button(w, 'Pause').trigger('click')
    await flushPromises()
    expect(w.find('[role="alert"]').text()).toMatch(/nicht geklappt/)
  })

  it('shuts the server down only after a second click', async () => {
    const w = await mounted()
    axios.post.mockResolvedValue({ data: null })
    await button(w, 'Server beenden').trigger('click')
    expect(axios.post).not.toHaveBeenCalled()
    await button(w, 'Wirklich beenden?').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/shutdown', null, { headers: headers() })
    expect(w.text()).toMatch(/fährt herunter/)
  })

  it('forgets the question after a few seconds', async () => {
    vi.useFakeTimers()
    axios.get.mockResolvedValue({ data: STATUS })
    const w = mount(AdminServer, { props: { headers } })
    await button(w, 'Server beenden').trigger('click')
    vi.advanceTimersByTime(5100)
    await nextTick()
    expect(button(w, 'Wirklich beenden?')).toBeUndefined()
  })
})

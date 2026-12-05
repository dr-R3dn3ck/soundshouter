import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises, enableAutoUnmount } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))
vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn(), put: vi.fn(), delete: vi.fn() } }))

import axios from '../src/js/axios'
import { setNick } from '../src/js/nick.js'
import { connectLive } from '../src/js/live.js'
import {
  progress, formatTime, partyErrorText, historyCsv, coverColors, initials, checkParty, partyEnabled,
  partyVersion, partyChanged, requestSong, vote,
} from '../src/js/party.js'
import PartyView from '../src/components/PartyView.vue'
import PartyCover from '../src/components/PartyCover.vue'
import AdminParty from '../src/components/AdminParty.vue'
import NavBar from '../src/components/NavBar.vue'
import AdminMixer from '../src/components/AdminMixer.vue'

enableAutoUnmount(afterEach)

const song = (n, extra = {}) => ({ uri: `demo:track:${n}`, title: `Song ${n}`, artist: 'Band', album: 'Album', image_url: null, duration_ms: 60000, link: null, ...extra })
const entry = (id, n, extra = {}) => ({ id, ...song(n), requested_by: 'Ben', votes: 1, voted: false, played_at: null, ...extra })

function partyState(extra = {}) {
  return {
    enabled: true, provider: 'demo', provider_label: 'Demo', max_open_per_nick: 3, my_open: 1,
    now: { track: song(1), position_ms: 10000, playing: true, request_id: 7, at: Date.now(), status: { connected: true, ready: true, search: true, message: null } },
    playing: entry(7, 1, { requested_by: 'Anna', votes: 3 }),
    queue: [entry(8, 2, { votes: 2, voted: true }), entry(9, 3, { requested_by: 'Jo' })],
    ...extra,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  sessionStorage.clear()
  setNick('Jo')
})
afterEach(() => { vi.useRealTimers() })

describe('party helpers', () => {
  it('interpolates the progress while playing and stops at the end', () => {
    const now = { track: { duration_ms: 60000 }, position_ms: 10000, playing: true, at: 1000 }
    expect(progress(now, 3500)).toBe(12500)
    expect(progress({ ...now, playing: false }, 3500)).toBe(10000)
    expect(progress(now, 999999)).toBe(60000)
    expect(progress(null)).toBe(0)
  })

  it('formats times and errors', () => {
    expect(formatTime(185000)).toBe('3:05')
    expect(formatTime(0)).toBe('0:00')
    expect(partyErrorText({ response: { status: 409, data: { message: 'Du hast schon 3 offene Wünsche.' } } })).toContain('3 offene')
    expect(partyErrorText({ response: { status: 429, data: {} } })).toContain('Zu schnell')
    expect(partyErrorText({})).toContain('nicht erreichbar')
  })

  it('writes the history as CSV for a spreadsheet', () => {
    const csv = historyCsv([entry(1, 1, { title: 'A; "B"', played_at: '2026-12-05 20:00:00', link: 'https://x' })])
    const [head, row] = csv.trim().split('\n')
    expect(head).toBe('Gespielt;Titel;Interpret;Album;Gewünscht von;Votes;Link')
    expect(row).toBe('2026-12-05 20:00:00;"A; ""B""";Band;Album;Ben;1;https://x')
  })

  it('makes covers for songs without an image', () => {
    expect(coverColors('x')).toEqual(coverColors('x'))
    expect(initials('magenta nacht')).toBe('MN')
    expect(initials('')).toBe('?')
  })

  it('sends the nickname with requests and votes', async () => {
    axios.post.mockResolvedValue({ data: { id: 1, duplicate: false } })
    await requestSong(axios, 'demo:track:01')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/party/requests', { uri: 'demo:track:01' }, { headers: { 'X-Nick': 'Jo' } })
    await vote(axios, 5, false)
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/party/requests/5/vote', { headers: { 'X-Nick': 'Jo' } })
  })

  it('knows whether party mode is on', async () => {
    axios.get.mockResolvedValueOnce({ data: { enabled: true } })
    expect(await checkParty(axios)).toBe(true)
    axios.get.mockRejectedValueOnce(new Error('offline'))
    expect(await checkParty(axios)).toBe(false)
  })

  it('passes party events of the live stream on', () => {
    const listeners = {}
    class FakeSource { addEventListener(n, cb) { listeners[n] = cb } close() {} }
    const got = []
    connectLive(() => {}, FakeSource, () => {}, { onParty: p => got.push(p) })
    listeners.party({ data: '{"reason":"queue"}' })
    listeners.party({ data: 'kaputt' })
    expect(got).toEqual([{ reason: 'queue' }])
  })
})

describe('PartyView', () => {
  async function view(state = partyState()) {
    axios.get.mockImplementation(url => url.startsWith('/api/v1/party/search')
      ? Promise.resolve({ data: { items: [song(2), song(4), song(1)], offset: 0, next: 10 } })
      : url === '/api/v1/party/history' ? Promise.resolve({ data: [entry(3, 5, { played_at: 'x' })] })
      : Promise.resolve({ data: state }))
    const w = mount(PartyView)
    await flushPromises()
    return w
  }

  it('shows the song, who asked for it and the queue in order', async () => {
    const w = await view()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/party?me=Jo')
    expect(w.get('[data-testid=party-now-title]').text()).toBe('Song 1')
    expect(w.get('[data-testid=party-now]').text()).toContain('gewünscht von Anna · 3 Votes')
    expect(w.get('[data-testid=party-left]').text()).toBe('2')
    const rows = w.findAll('[data-testid=party-queue] li')
    expect(rows.map(r => r.attributes('data-entry'))).toEqual(['Song 2', 'Song 3'])
    expect(rows[0].get('button[aria-pressed]').attributes('aria-pressed')).toBe('true')
    expect(rows[1].text()).toContain('DEIN WUNSCH')
    expect(w.find('[aria-label="Song überspringen"]').exists()).toBe(false, 'no admin')
  })

  it('searches, requests a song and votes', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const w = await view()
    await w.get('#party-search').setValue('band')
    vi.advanceTimersByTime(400)
    await flushPromises()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/party/search?q=band&offset=0')
    const results = w.findAll('[data-testid=party-results] li')
    expect(results).toHaveLength(3)
    // already queued and voted / playing / new
    expect(results[0].text()).toContain('gevotet')
    expect(results[2].text()).toContain('LÄUFT')

    axios.post.mockResolvedValueOnce({ data: { id: 10, duplicate: false } })
    await results[1].get('button').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/party/requests', { uri: 'demo:track:4' }, { headers: { 'X-Nick': 'Jo' } })
    expect(w.get('[data-testid=party-notice]').text()).toContain('Song 4')

    axios.post.mockRejectedValueOnce({ response: { status: 409, data: { message: 'Du hast schon 3 offene Wünsche.' } } })
    await results[1].get('button').trigger('click')
    await flushPromises()
    expect(w.get('[data-testid=party-notice]').text()).toContain('3 offene')

    // voting in the queue: on and off
    axios.post.mockResolvedValueOnce({})
    await w.findAll('[data-testid=party-queue] li')[1].get('button[aria-pressed]').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/party/requests/9/vote', null, { headers: { 'X-Nick': 'Jo' } })
    await w.findAll('[data-testid=party-queue] li')[0].get('button[aria-pressed]').trigger('click')
    await flushPromises()
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/party/requests/8/vote', { headers: { 'X-Nick': 'Jo' } })
  })

  it('reloads on live events and shows the history', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const w = await view()
    const calls = axios.get.mock.calls.length
    partyChanged()
    await flushPromises()
    vi.advanceTimersByTime(200)
    await flushPromises()
    expect(axios.get.mock.calls.length).toBeGreaterThan(calls)
    expect(partyVersion.value).toBeGreaterThan(0)

    const details = w.get('details')
    details.element.open = true
    await details.trigger('toggle')
    await flushPromises()
    expect(w.text()).toContain('Song 5')
    expect(w.text()).toContain('Liste herunterladen')
  })

  it('tells when the music service is not ready, and when nothing plays', async () => {
    const w = await view(partyState({
      now: { track: null, position_ms: 0, playing: false, request_id: null, at: 0, status: { connected: false, ready: false, search: false, message: 'Soloist ist nicht erreichbar.' } },
      playing: null, queue: [],
    }))
    expect(w.get('[data-testid=party-status]').text()).toContain('Soloist ist nicht erreichbar.')
    expect(w.get('[data-testid=party-now]').text()).toContain('Gerade läuft nichts')
    expect(w.text()).toContain('noch leer')
  })

  it('gives admins skip and remove', async () => {
    sessionStorage.setItem('soundshouter.adminSecret', 'geheim')
    const w = await view()
    axios.post.mockResolvedValueOnce({})
    await w.get('[aria-label="Song überspringen"]').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/skip', null, { headers: { 'X-Admin-Secret': 'geheim' } })
    axios.delete.mockResolvedValueOnce({})
    await w.get('[aria-label="Song 2 entfernen"]').trigger('click')
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/admin/party/requests/8', { headers: { 'X-Admin-Secret': 'geheim' } })
  })
})

describe('stopping the music', () => {
  it('admins stop and start it in the party view, guests see it', async () => {
    sessionStorage.setItem('soundshouter.adminSecret', 'geheim')
    axios.get.mockResolvedValue({ data: partyState({ stopped: true }) })
    const w = mount(PartyView)
    await flushPromises()
    expect(w.get('[data-testid=party-now-label]').text()).toBe('MUSIK GESTOPPT')
    axios.post.mockResolvedValueOnce({})
    await w.get('[aria-label="Musik starten"]').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/play', null, { headers: { 'X-Admin-Secret': 'geheim' } })
  })

  it('Admin > Party: start/stop, player state and restart', async () => {
    const headers = () => ({ 'X-Admin-Secret': 's' })
    axios.get.mockResolvedValue({ data: {
      provider: 'spotify', provider_label: 'Spotify', status: { connected: true, ready: false, search: true, message: null },
      stored: [], credentials: ['soloist_api_key'], account: false, redirect_uri: 'r', can_export: true, fallback_playlist: null,
      duck_percent: 35, max_open_per_nick: 3, stopped: false,
      player: { managed: true, state: 'running', message: 'Soloist läuft.', log: ['Build expires in 80 days'] },
    } })
    const w = mount(AdminParty, { props: { headers } })
    await flushPromises()
    const player = w.get('[data-testid=party-player]')
    expect(player.text()).toContain('läuft')
    expect(player.text()).toContain('„Soundshouter“ auswählen')
    expect(player.text()).toContain('Build expires in 80 days')
    const setup = w.get('[data-testid=party-setup]')
    expect(setup.attributes('open')).toBeDefined()
    expect(setup.findAll('li').map(l => l.attributes('data-done'))).toEqual(['true', 'false', 'true', 'false', 'true', 'false'])
    expect(w.text()).toContain('Soloist-API-Key')
    axios.post.mockResolvedValue({})
    await w.findAll('button').find(b => b.text().includes('Musik stoppen')).trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/stop', null, { headers: headers() })
    await w.findAll('button').find(b => b.text() === 'Soloist neu starten').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/player/restart', null, { headers: headers() })
  })
})

describe('PartyCover', () => {
  it('shows the image or initials', async () => {
    const w = mount(PartyCover, { props: { track: song(1, { image_url: 'https://img' }) } })
    expect(w.get('img').attributes('src')).toBe('https://img')
    await w.get('img').trigger('error')
    expect(w.text()).toBe('S1')
    expect(mount(PartyCover, { props: { track: null } }).text()).toBe('♪')
  })
})

describe('AdminParty', () => {
  const headers = () => ({ 'X-Admin-Secret': 's' })
  const admin = (extra = {}) => ({
    provider: 'spotify', provider_label: 'Spotify', status: { connected: true, ready: false, search: false, message: 'Soloist ist nicht angemeldet.' },
    stored: ['spotify_client_id'], credentials: ['spotify_client_id', 'spotify_client_secret'], account: false,
    redirect_uri: 'http://127.0.0.1:8000/api/v1/party/spotify/callback', can_export: true, fallback_playlist: null,
    duck_percent: 35, max_open_per_nick: 3, ...extra,
  })

  it('explains how to switch party mode on', async () => {
    axios.get.mockRejectedValueOnce({ response: { status: 404 } })
    const w = mount(AdminParty, { props: { headers } })
    await flushPromises()
    expect(w.text()).toContain('enabled = true')
  })

  it('stores credentials without showing them and connects the account', async () => {
    axios.get.mockResolvedValue({ data: admin() })
    const w = mount(AdminParty, { props: { headers } })
    await flushPromises()
    expect(w.get('[data-testid=party-provider]').text()).toContain('verbunden')
    expect(w.text()).toContain('Soloist ist nicht angemeldet.')
    expect(w.get('[data-testid=redirect-uri]').text()).toContain('127.0.0.1:8000')
    expect(w.get('#cred-spotify_client_secret').attributes('type')).toBe('password')
    expect(w.findAll('.ml-tag').map(t => t.text())).toEqual(['GESPEICHERT'])

    axios.put.mockResolvedValueOnce({})
    await w.get('#cred-spotify_client_secret').setValue('abc')
    await w.get('#cred-spotify_client_secret').element.form.dispatchEvent(new Event('submit'))
    await flushPromises()
    expect(axios.put).toHaveBeenCalledWith('/api/v1/admin/party/credentials', { spotify_client_secret: 'abc' }, { headers: headers() })
    expect(w.get('#cred-spotify_client_secret').element.value).toBe('')
    expect(w.text()).toContain('verschlüsselt')

    const open = vi.spyOn(window, 'open').mockImplementation(() => null)
    axios.post.mockResolvedValueOnce({ data: { authorize_url: 'https://accounts.spotify.com/authorize?x', redirect_uri: 'r' } })
    await w.findAll('button').find(b => b.text() === 'Spotify-Konto verbinden').trigger('click')
    await flushPromises()
    expect(open).toHaveBeenCalledWith('https://accounts.spotify.com/authorize?x', '_blank', 'noopener')
    axios.post.mockResolvedValueOnce({})
    await w.get('#party-callback').setValue('http://127.0.0.1:8000/cb?code=1&state=2')
    await w.get('#party-callback').element.form.dispatchEvent(new Event('submit'))
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/spotify/callback', { url: 'http://127.0.0.1:8000/cb?code=1&state=2' }, { headers: headers() })
  })

  it('saves the party as a playlist once an account is connected', async () => {
    axios.get.mockResolvedValue({ data: admin({ account: true }) })
    const w = mount(AdminParty, { props: { headers } })
    await flushPromises()
    axios.post.mockResolvedValueOnce({ data: { url: 'https://open.spotify.com/playlist/1', tracks: 12 } })
    await w.get('#party-playlist').setValue('LAN 2026')
    await w.get('#party-playlist').element.form.dispatchEvent(new Event('submit'))
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/export', { name: 'LAN 2026' }, { headers: headers() })
    expect(w.text()).toContain('12 Songs gespeichert')
    expect(w.get('a[href="https://open.spotify.com/playlist/1"]').exists()).toBe(true)
  })
})

describe('NavBar', () => {
  it('shows "Party" only when party mode is on', async () => {
    partyEnabled.value = false
    const w = mount(NavBar)
    expect(w.findAll('nav ul a').map(a => a.text())).not.toContain('Party')
    partyEnabled.value = true
    await flushPromises()
    expect(w.findAll('nav ul a').map(a => a.text())).toContain('Party')
    partyEnabled.value = false
  })
})

describe('AdminMixer', () => {
  const headers = () => ({ 'X-Admin-Secret': 's' })

  it('sets the volumes, music only with party mode', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    axios.get.mockResolvedValueOnce({ data: { master: 100, sounds: 80, music: 60, duck: 35 } })
    const w = mount(AdminMixer, { props: { headers } })
    await flushPromises()
    expect(w.get('[data-testid=mix-value-duck]').text()).toBe('35 %')
    axios.put.mockResolvedValue({ data: { master: 50, sounds: 80, music: 60, duck: 20 } })
    await w.get('#mix-master').setValue('50')
    await w.get('#mix-duck').setValue('20')
    vi.advanceTimersByTime(200)
    await flushPromises()
    expect(axios.put).toHaveBeenCalledTimes(1)
    expect(axios.put).toHaveBeenCalledWith('/api/v1/admin/mixer', { master: 50, duck: 20 }, { headers: headers() })
    expect(w.get('[data-testid=mix-value-master]').text()).toBe('50 %')

    axios.get.mockResolvedValueOnce({ data: { master: 100, sounds: 100, music: null, duck: null } })
    const off = mount(AdminMixer, { props: { headers } })
    await flushPromises()
    expect(off.find('#mix-music').exists()).toBe(false)
    expect(off.find('#mix-sounds').exists()).toBe(true)
  })
})

describe('fallback music', () => {
  it('admins add several playlists, choose the active one and forget them', async () => {
    const headers = () => ({ 'X-Admin-Secret': 's' })
    const chill = { uri: 'demo:playlist:chill', name: 'Chillout im Keller', owner: 'Demo', tracks: 24, image_url: null, link: null }
    const party = { uri: 'demo:playlist:party', name: 'LAN-Party Hits', owner: 'Demo', tracks: 24, image_url: null, link: null }
    const base = { provider: 'demo', provider_label: 'Demo', status: { connected: true, ready: true, search: true, message: null },
      stored: [], credentials: [], account: false, redirect_uri: null, can_export: false, duck_percent: 35, max_open_per_nick: 3,
      stopped: false, player: null, downvote_threshold: 3, autoplay: true }
    axios.get.mockImplementation(url => url.startsWith('/api/v1/admin/party/playlists')
      ? Promise.resolve({ data: [chill, party] })
      : Promise.resolve({ data: { ...base, fallback_playlist: chill, saved_playlists: [chill, party] } }))
    const w = mount(AdminParty, { props: { headers } })
    await flushPromises()
    const rows = w.findAll('[data-testid=saved-playlists] li')
    expect(rows.map(r => r.attributes('data-active'))).toEqual(['true', 'false'])
    expect(rows[0].text()).toContain('AKTIV')

    axios.put.mockResolvedValue({ data: {} })
    await w.get('[aria-label="LAN-Party Hits als Füllmusik"]').trigger('click')
    await flushPromises()
    expect(axios.put).toHaveBeenCalledWith('/api/v1/admin/party/fallback', { playlist: 'demo:playlist:party' }, { headers: headers() })
    axios.delete.mockResolvedValue({})
    await w.get('[aria-label="Chillout im Keller entfernen"]').trigger('click')
    await flushPromises()
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/admin/party/playlists/saved?uri=demo%3Aplaylist%3Achill', { headers: headers() })

    // search: known ones are marked, others can be remembered without playing
    await w.get('#party-playlist-search').setValue('keller')
    await w.get('#party-playlist-search').element.form.dispatchEvent(new Event('submit'))
    await flushPromises()
    expect(w.get('[data-testid=playlist-results]').text()).toContain('GEMERKT')

    // a pasted link is taken as it is
    await w.get('#party-playlist-search').setValue('https://open.spotify.com/playlist/abc')
    expect(w.get('#party-playlist-search').element.form.querySelector('button[type=submit]').textContent).toContain('Übernehmen')
    await w.get('#party-playlist-search').element.form.dispatchEvent(new Event('submit'))
    await flushPromises()
    expect(axios.put).toHaveBeenLastCalledWith('/api/v1/admin/party/fallback', { playlist: 'https://open.spotify.com/playlist/abc' }, { headers: headers() })
  })
})

describe('artists and albums in the search', () => {
  it('opens an artist, then one of its albums, and goes back', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    const artist = { uri: 'demo:artist:band', name: 'Band', image_url: null }
    const album = { uri: 'demo:album:band', name: 'Band Live', artist: 'Band', image_url: null, year: '2026' }
    axios.get.mockImplementation(url => {
      if (url.startsWith('/api/v1/party/search')) return Promise.resolve({ data: { items: [song(2)], offset: 0, next: null, artists: [artist], albums: [album] } })
      if (url.startsWith('/api/v1/party/artist')) return Promise.resolve({ data: { artist, albums: [album], tracks: [song(6)] } })
      if (url.startsWith('/api/v1/party/album')) return Promise.resolve({ data: { album, tracks: [song(7), song(8)] } })
      return Promise.resolve({ data: partyState() })
    })
    const w = mount(PartyView)
    await flushPromises()
    await w.get('#party-search').setValue('band')
    vi.advanceTimersByTime(400)
    await flushPromises()
    expect(w.get('[data-testid=party-artists]').text()).toContain('Band')
    expect(w.get('[data-testid=party-albums]').text()).toContain('Band Live')

    await w.get('[aria-label="Künstler Band öffnen"]').trigger('click')
    await flushPromises()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/party/artist?uri=demo%3Aartist%3Aband')
    expect(w.get('[data-testid=browse-title]').text()).toBe('Band')
    expect(w.get('[data-testid=party-browse]').text()).toContain('Song 6')

    await w.get('[data-testid=party-browse] [aria-label=Alben] button').trigger('click')
    await flushPromises()
    expect(w.get('[data-testid=browse-title]').text()).toBe('Band Live')
    axios.post.mockResolvedValueOnce({ data: { id: 11, duplicate: false } })
    await w.get('[aria-label="Song 8 wünschen"]').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/party/requests', { uri: 'demo:track:8' }, { headers: { 'X-Nick': 'Jo' } })

    await w.get('[data-testid=party-browse] button').trigger('click') // back to the artist
    expect(w.get('[data-testid=browse-title]').text()).toBe('Band')
    await w.get('[data-testid=party-browse] button').trigger('click') // back to the search
    expect(w.find('[data-testid=party-browse]').exists()).toBe(false)
    expect(w.get('[data-testid=party-results]').text()).toContain('Song 2')
  })
})

import { adminSecret, setAdminSecret, pendingUploads, adminNotice, onUploadsEvent } from '../src/js/admin.js'
import AdminDock from '../src/components/AdminDock.vue'
import SideBar from '../src/components/SideBar.vue'

describe('admin controls everywhere', () => {
  afterEach(() => setAdminSecret(''))

  it('notices new uploads only for admins, as system notification in the background', () => {
    const shown = []
    class Notify { static permission = 'granted'; constructor(t, o) { shown.push(o.body) } }
    onUploadsEvent({ pending: 2, new: true }, { Notify, doc: { hidden: true } })
    expect(pendingUploads.value).toBe(2)
    expect(adminNotice.value).toBe(null, 'not an admin')
    setAdminSecret('s')
    expect(sessionStorage.getItem('soundshouter.adminSecret')).toBe('s')
    onUploadsEvent({ pending: 3, new: true }, { Notify, doc: { hidden: true } })
    expect(adminNotice.value.text).toContain('3 warten')
    expect(shown).toEqual(['Neuer Sound: 3 warten auf Freigabe.'])
    onUploadsEvent({ pending: 2, new: false }, { Notify, doc: { hidden: true } })
    expect(shown.length).toBe(1, 'approvals are no news')
    expect(pendingUploads.value).toBe(2)
    onUploadsEvent({ pending: 1, new: true }, { Notify, doc: { hidden: false } })
    expect(shown.length).toBe(1, 'visible tab: only the notice in the page')
  })

  it('the sidebar has a settings button for admins with the waiting uploads', async () => {
    const w = mount(SideBar, { props: { barState: true, admin: false } })
    expect(w.find('[data-testid=settings-button]').exists()).toBe(false)
    await w.setProps({ admin: true, pending: 4 })
    expect(w.get('[data-testid=settings-badge]').text()).toBe('4')
    await w.get('[data-testid=settings-button]').trigger('click')
    expect(w.emitted('settings')).toHaveLength(1)
  })

  it('the control panel pauses, stops, skips and mixes', async () => {
    setAdminSecret('geheim')
    partyEnabled.value = true
    pendingUploads.value = 2
    axios.get.mockImplementation(url => url === '/api/v1/admin/mixer'
      ? Promise.resolve({ data: { master: 100, sounds: 100, music: 50, duck: 35 } })
      : Promise.resolve({ data: partyState() }))
    axios.post.mockResolvedValue({ data: { paused: true } })
    const w = mount(AdminDock)
    await flushPromises()
    const h = { headers: { 'X-Admin-Secret': 'geheim' } }
    expect(w.get('[data-testid=dock-uploads]').text()).toContain('2 Sounds warten')
    expect(w.get('[data-testid=dock-music]').text()).toContain('Band – Song 1')
    await w.findAll('button').find(b => b.text().includes('Alles pausieren')).trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/pause', null, h)
    await w.findAll('button').find(b => b.text().includes('Stopp')).trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/stop', null, h)
    await w.findAll('button').find(b => b.text().includes('Skip')).trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/admin/party/skip', null, h)
    expect(w.find('[data-testid=admin-mixer]').exists()).toBe(true)
    await w.get('[aria-label="Steuerung schließen"]').trigger('click')
    expect(w.emitted('close')).toHaveLength(1)
    partyEnabled.value = false
  })
})

describe('voting songs out', () => {
  it('guests vote against queued and playing songs', async () => {
    axios.get.mockResolvedValue({ data: partyState({ downvote_threshold: 3, min_play_secs: 120,
      playing: entry(7, 1, { requested_by: 'Anna', votes: 3, downvotes: 1, downvoted: false }),
      queue: [entry(8, 2, { votes: 2, downvotes: 0 }), entry(9, 3, { downvotes: 2, downvoted: true })] }) })
    const w = mount(PartyView)
    await flushPromises()
    expect(w.text()).toContain('bei 3 Gegenstimmen fliegt ein Song raus')
    expect(w.get('[data-testid=party-now-down]').text()).toContain('1/3')
    axios.post.mockResolvedValueOnce({ data: { downvotes: 2, removed: false } })
    await w.get('[data-testid=party-now-down]').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/party/requests/7/downvote', null, { headers: { 'X-Nick': 'Jo' } })
    expect(w.get('[data-testid=party-notice]').text()).toContain('2/3')

    axios.post.mockResolvedValueOnce({ data: { downvotes: 3, removed: true } })
    await w.get('[aria-label="Song 2: 0 dagegen, dagegen stimmen"]').trigger('click')
    await flushPromises()
    expect(w.get('[data-testid=party-notice]').text()).toContain('rausgevotet')
    // a downvote again takes it back
    await w.get('[aria-label="Song 3: 2 dagegen, zurücknehmen"]').trigger('click')
    await flushPromises()
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/party/requests/9/vote', { headers: { 'X-Nick': 'Jo' } })
  })

  it('admins set the threshold', async () => {
    const headers = () => ({ 'X-Admin-Secret': 's' })
    axios.get.mockResolvedValue({ data: { provider: 'demo', provider_label: 'Demo', status: { connected: true, ready: true, search: true, message: null },
      stored: [], credentials: [], account: false, redirect_uri: null, can_export: false, fallback_playlist: null, duck_percent: 35,
      max_open_per_nick: 3, stopped: false, player: null, downvote_threshold: 3 } })
    const w = mount(AdminParty, { props: { headers } })
    await flushPromises()
    expect(w.get('#party-downvotes').element.value).toBe('3')
    axios.put.mockResolvedValueOnce({})
    await w.findAll('[data-testid=party-idle] input')[1].trigger('change')
    await flushPromises()
    expect(axios.put).toHaveBeenCalledWith('/api/v1/admin/party/settings', { autoplay: false }, { headers: headers() })
    axios.put.mockResolvedValueOnce({})
    await w.get('#party-downvotes').setValue('5')
    await w.get('[data-testid=party-threshold]').trigger('submit')
    await flushPromises()
    expect(axios.put).toHaveBeenCalledWith('/api/v1/admin/party/settings', { downvote_threshold: 5 }, { headers: headers() })
  })
})

import SearchResults from '../src/components/SearchResults.vue'
import { sounds, categories } from '../src/js/data.js'
import { partyIntent } from '../src/js/party.js'

describe('search at the top: sounds and music in one panel', () => {
  it('shows matching sounds, music, and opens artists in the party', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    sounds.value = [{ id: 1, name: 'airhorn', category_id: 1 }, { id: 2, name: 'applaus', category_id: 1 }, { id: 3, name: 'coin', category_id: 2 }]
    categories.value = [{ id: 1, name: 'Party' }]
    partyEnabled.value = true
    axios.get.mockImplementation(url => url.startsWith('/api/v1/party/search')
      ? Promise.resolve({ data: { items: [song(2), song(4)], offset: 0, next: null, artists: [{ uri: 'demo:artist:a', name: 'Band', image_url: null }], albums: [] } })
      : Promise.resolve({ data: partyState() }))
    const w = mount(SearchResults, { props: { query: 'ai' } })
    await flushPromises()
    expect(w.findAll('[aria-label=Sounds] li').map(l => l.text())).toEqual([expect.stringContaining('airhorn')])
    vi.advanceTimersByTime(400)
    await flushPromises()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/party/search?q=ai&offset=0')
    const music = w.get('[data-testid=search-music]')
    expect(music.text()).toContain('GEWÜNSCHT') // song 2 is queued
    axios.post.mockResolvedValue({ data: { id: 5, duplicate: false } })
    await w.get('[aria-label="Song 4 wünschen"]').trigger('click')
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/party/requests', { uri: 'demo:track:4' }, { headers: { 'X-Nick': 'Jo' } })
    await w.get('[aria-label="airhorn shouten"]').trigger('click')
    expect(axios.post).toHaveBeenCalledWith('/api/v1/play/1', null, { headers: { 'X-Nick': 'Jo' } })

    await w.get('[aria-label="Künstler Band öffnen"]').trigger('click')
    expect(partyIntent.value).toEqual({ kind: 'artist', uri: 'demo:artist:a' })
    expect(window.location.hash).toBe('#party')
    expect(w.emitted('close')).toHaveLength(1)
    partyIntent.value = null
    partyEnabled.value = false
    window.location.hash = ''
  })

  it('without party mode only sounds', async () => {
    partyEnabled.value = false
    sounds.value = [{ id: 1, name: 'airhorn', category_id: 1 }]
    const w = mount(SearchResults, { props: { query: 'x' } })
    expect(w.text()).toContain('kein Sound gefunden')
    expect(w.find('[data-testid=search-music]').exists()).toBe(false)
  })
})

import NowPlayingMini from '../src/components/NowPlayingMini.vue'
import { partyNow } from '../src/js/party.js'

describe('now playing in the sidebar', () => {
  it('shows the song with progress, or only the cover when collapsed', async () => {
    partyNow.value = partyState()
    const w = mount(NowPlayingMini)
    expect(w.text()).toContain('Läuft gerade')
    expect(w.text()).toContain('Song 1')
    expect(w.attributes('href')).toBe('#party')
    const c = mount(NowPlayingMini, { props: { compact: true } })
    expect(c.text()).not.toContain('Song 1')
    expect(c.attributes('title')).toBe('Läuft gerade: Band – Song 1')
    partyNow.value = partyState({ stopped: true })
    await flushPromises()
    expect(w.text()).toContain('Musik gestoppt')
    partyNow.value = null
  })

  it('the sidebar keeps it and the controls at the bottom', () => {
    const w = mount(SideBar, { props: { barState: true, admin: true, party: true } })
    const bottom = w.get('[data-testid=sidebar-bottom]')
    expect(bottom.find('[data-testid=now-mini]').exists()).toBe(true)
    expect(bottom.find('[data-testid=settings-button]').exists()).toBe(true)
    expect(mount(SideBar, { props: { barState: true } }).find('[data-testid=sidebar-bottom]').exists()).toBe(false)
  })
})

describe('playlists without a title', () => {
  it('show a readable placeholder instead of the id', async () => {
    const bare = { uri: 'spotify:playlist:37i9', name: 'spotify:playlist:37i9', owner: null, tracks: null, image_url: null, link: 'https://open.spotify.com/playlist/37i9' }
    axios.get.mockResolvedValue({ data: { provider: 'spotify', provider_label: 'Spotify', status: { connected: true, ready: true, search: true, message: null },
      stored: [], credentials: [], account: false, redirect_uri: 'r', can_export: true, duck_percent: 35, max_open_per_nick: 3,
      stopped: false, player: null, downvote_threshold: 3, autoplay: true, fallback_playlist: bare, saved_playlists: [bare] } })
    const w = mount(AdminParty, { props: { headers: () => ({}) } })
    await flushPromises()
    const row = w.get('[data-testid=saved-playlists] li')
    expect(row.text()).toContain('Playlist ohne Titel')
    expect(row.text()).toContain('sobald sie einmal läuft')
    expect(row.text()).not.toContain('spotify:playlist')
  })
})

import AdminTicker from '../src/components/AdminTicker.vue'
import { tickerLines, setTickerLines, TICKER_FILLER } from '../src/js/live.js'

describe('ticker texts', () => {
  it('admins change them, the defaults come back with an empty list', async () => {
    const headers = () => ({ 'X-Admin-Secret': 's' })
    const w = mount(AdminTicker, { props: { headers } })
    await flushPromises()
    expect(w.get('#ticker-lines').element.value).toBe(TICKER_FILLER.join('\n'))
    axios.put.mockResolvedValueOnce({ data: { lines: ['Bier ist kalt', 'Pizza um 22 Uhr'] } })
    await w.get('#ticker-lines').setValue('Bier ist kalt\n\n  Pizza um 22 Uhr  ')
    await w.get('form').trigger('submit')
    await flushPromises()
    expect(axios.put).toHaveBeenCalledWith('/api/v1/admin/ticker', { lines: ['Bier ist kalt', 'Pizza um 22 Uhr'] }, { headers: headers() })
    expect(tickerLines.value).toEqual(['Bier ist kalt', 'Pizza um 22 Uhr'])
    axios.put.mockResolvedValueOnce({ data: { lines: TICKER_FILLER } })
    await w.findAll('button').find(b => b.text() === 'Standardtexte').trigger('click')
    await flushPromises()
    expect(axios.put).toHaveBeenLastCalledWith('/api/v1/admin/ticker', { lines: [] }, { headers: headers() })
    expect(tickerLines.value).toEqual(TICKER_FILLER)
    setTickerLines([]) // ignored
    expect(tickerLines.value).toEqual(TICKER_FILLER)
  })
})

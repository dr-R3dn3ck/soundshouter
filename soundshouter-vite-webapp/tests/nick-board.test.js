import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))
vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn(), delete: vi.fn() } }))
vi.mock('../src/vendor/ml-games.js', () => {
  if (!customElements.get('ml-game')) customElements.define('ml-game', class extends HTMLElement {})
  return {}
})

import axios from '../src/js/axios'
import { initialNick, cleanNick, isValidNick, nick, setNick, nickHeaders, NICK_KEY, OLD_GAME_NAME_KEY } from '../src/js/nick.js'
import { pushEvent, tickerEvents, toast, connectLive, onLiveEvent, createTickerEngine } from '../src/js/live.js'
import { createRunTracker, boardVersion } from '../src/js/leaderboard.js'
import NickDialog from '../src/components/NickDialog.vue'
import LeaderboardView from '../src/components/LeaderboardView.vue'
import NavBar from '../src/components/NavBar.vue'
import App from '../src/App.vue'

function memoryStore(init = {}) {
  const data = { ...init }
  return {
    getItem: k => (k in data ? data[k] : null),
    setItem: (k, v) => { data[k] = String(v) },
    removeItem: k => { delete data[k] },
    data,
  }
}

const BOARD = {
  shout_weight: 10,
  entries: [
    { rank: 1, nick: 'Kim', shouts: 3, jumprun_best: 400, keller_best: 120, jumprun_total: 900, keller_total: 120, score: 550 },
    { rank: 2, nick: 'Jo', shouts: 10, jumprun_best: 0, keller_best: 0, jumprun_total: 0, keller_total: 0, score: 100 },
  ],
  me: { rank: 2, nick: 'Jo', shouts: 10, jumprun_best: 0, keller_best: 0, jumprun_total: 0, keller_total: 0, score: 100 },
}

beforeEach(() => {
  localStorage.clear()
  setNick('Jo')
  vi.clearAllMocks()
  window.matchMedia = vi.fn().mockReturnValue({ matches: false })
  axios.get.mockImplementation(url => Promise.resolve({ data: url.startsWith('/api/v1/leaderboard') ? BOARD : [] }))
  vi.spyOn(console, 'log').mockImplementation(() => {})
})

describe('nickname', () => {
  it('keeps a stored nickname', () => {
    expect(initialNick(memoryStore({ [NICK_KEY]: 'Kim' }))).toBe('Kim')
  })

  it('takes over the old jump\'n\'run name and removes the old key', () => {
    const s = memoryStore({ [OLD_GAME_NAME_KEY]: 'Anna' })
    expect(initialNick(s)).toBe('Anna')
    expect(s.data).toEqual({ [NICK_KEY]: 'Anna' })
  })

  it('creates and saves Gast-<Zahl> when there is none', () => {
    const s = memoryStore()
    expect(initialNick(s, () => 0.5)).toBe('Gast-550')
    expect(s.data[NICK_KEY]).toBe('Gast-550')
  })

  it('validates like the server', () => {
    expect(isValidNick('Jörg der_2.')).toBe(true)
    expect(isValidNick('')).toBe(false)
    expect(isValidNick('<b>')).toBe(false)
    expect(isValidNick('x'.repeat(21))).toBe(false)
    expect(cleanNick('  a<b>c  ')).toBe('abc')
    expect(setNick('nope!')).toBe(false)
    expect(nick.value).toBe('Jo')
    expect(setNick(' Jörg ')).toBe(true)
    expect(localStorage.getItem(NICK_KEY)).toBe('Jörg')
    expect(nickHeaders()).toEqual({ 'X-Nick': 'J%C3%B6rg' })
  })

  it('dialog: invalid input shows the rule, valid input is saved', async () => {
    const w = mount(NickDialog, { attachTo: document.body })
    const input = w.find('#nick-input')
    expect(input.element.value).toBe('Jo')
    await input.setValue('a/b')
    await w.find('form').trigger('submit')
    expect(input.attributes('aria-invalid')).toBe('true')
    expect(w.emitted('close')).toBeUndefined()
    expect(nick.value).toBe('Jo')
    await input.setValue('Lan Lord')
    await w.find('form').trigger('submit')
    expect(nick.value).toBe('Lan Lord')
    expect(w.emitted('close')).toHaveLength(1)
    w.unmount()
  })

  it('chip in the navigation shows the nickname and opens the dialog', async () => {
    const w = mount(NavBar)
    const chip = w.find('[data-testid=nick-chip]')
    expect(chip.text()).toContain('Jo')
    expect(chip.attributes('aria-label')).toBe('Nickname: Jo (ändern)')
    await chip.trigger('click')
    expect(w.emitted('nick')).toHaveLength(1)
    expect(w.findAll('nav ul a:not([data-testid])').map(a => a.text())).toEqual(['Shouter', 'Hochladen', 'Leaderboard', 'Kellerkind', 'Admin'])
  })
})

describe('live ticker', () => {
  afterEach(() => { tickerEvents.value = []; vi.useRealTimers() })

  it('remembers the last 10 and tells the ticker about each new event once', () => {
    const got = []
    const stop = onLiveEvent(e => got.push(e.text))
    for (let i = 1; i <= 12; i++) pushEvent({ nick: 'Jo', name: `s${i}`, source: 'shout' })
    stop()
    pushEvent({ nick: 'Jo', name: 'danach' })
    expect(tickerEvents.value).toHaveLength(10)
    expect(tickerEvents.value[0].text).toBe('Jo: danach')
    expect(got).toEqual(Array.from({ length: 12 }, (_, i) => `Jo: s${i + 1}`))
  })

  describe('ticker speed', () => {
    const W = 1200, FPS = 60, dt = 1 / FPS
    // runs the engine for `secs`, adding `rate` events per second (150 px wide);
    // checks that nothing jumps and that every newest event shows up within 1 s
    function simulate(engine, secs, rate) {
      let id = 0, maxDelay = 0, nextAt = 0, t = 0, maxStep = 0
      const pending = new Map() // id -> time added
      const pos = new Map()
      while (t < secs) {
        if (rate && t >= nextAt) { engine.add(++id, 'x', 150, W); pending.set(id, t); nextAt += 1 / rate }
        engine.step(dt, W)
        t += dt
        for (const it of engine.items) {
          if (pos.has(it.id)) maxStep = Math.max(maxStep, pos.get(it.id) - it.x)
          pos.set(it.id, it.x)
          if (pending.has(it.id) && it.x < W - 40) { maxDelay = Math.max(maxDelay, t - pending.get(it.id)); pending.delete(it.id) }
        }
        // the newest is never dropped
        const newest = id && engine.items.find(it => it.id === id)
        if (id) expect(newest).toBeTruthy()
      }
      return { maxDelay, maxStep, id }
    }

    it('newest event visible within 1 s even at 10 events per second, no jumps, never above the limit', () => {
      const e = createTickerEngine({ base: 140, max: 600 })
      const r = simulate(e, 10, 10)
      expect(r.maxDelay).toBeLessThanOrEqual(1.0)
      expect(r.maxStep).toBeLessThanOrEqual(600 / 60 + 0.01) // never more than max speed per frame
      expect(e.speed).toBeLessThanOrEqual(600)
      expect(e.speed).toBeGreaterThan(140) // it sped up
    })

    it('one event at a time: right at the edge, base speed', () => {
      const e = createTickerEngine({ base: 140 })
      e.add(1, 'a', 150, W)
      expect(e.items[0].x).toBe(W)
      const r = simulate(e, 1, 0)
      expect(e.speed).toBe(140)
      expect(r.maxStep).toBeCloseTo(140 / 60, 5)
    })

    it('falls back smoothly to the base speed when it is calm', () => {
      const e = createTickerEngine({ base: 140, max: 600, accel: 1500 })
      simulate(e, 2, 8)
      const fast = e.speed
      expect(fast).toBeGreaterThan(300)
      let prev = fast
      for (let i = 0; i < 120; i++) { e.step(1 / 60, W); expect(prev - e.speed).toBeLessThanOrEqual(1500 / 60 + 1e-9); prev = e.speed }
      expect(e.speed).toBe(140)
    })

    it('two events in quick succession: the second waits right behind the first', () => {
      const e = createTickerEngine({ gap: 48 })
      e.add(1, 'a', 150, W)
      e.step(0.1, W)
      e.add(2, 'b', 150, W)
      const [a, b] = e.items
      expect(b.x).toBeCloseTo(a.x + 150 + 48)
    })
  })

  it('shows a toast that disappears again', () => {
    vi.useFakeTimers()
    pushEvent({ nick: 'Kim', name: 'vader' })
    expect(toast.value.text).toBe('Kim: vader')
    vi.advanceTimersByTime(4000)
    expect(toast.value).toBeNull()
  })

  it('connects to the server events', () => {
    const got = []
    let instance
    class FakeSource {
      constructor(url) { this.url = url; this.handlers = {}; instance = this }
      addEventListener(t, f) { this.handlers[t] = f }
      close() { this.closed = true }
    }
    const stop = connectLive(e => got.push(e), FakeSource)
    expect(instance.url).toBe('/api/v1/events')
    instance.handlers.play({ data: JSON.stringify({ nick: 'Kim', name: 'vader', source: 'shout' }) })
    instance.handlers.play({ data: 'kaputt' })
    expect(got).toEqual([{ nick: 'Kim', name: 'vader', source: 'shout' }])
    stop()
    expect(instance.closed).toBe(true)
  })

  it('ticker with reduced motion: the newest event stands still and replaces the previous one', async () => {
    vi.useFakeTimers()
    window.matchMedia = vi.fn().mockImplementation(q => ({ matches: q.includes('reduce') }))
    const w = mount(NavBar)
    pushEvent({ nick: 'Anna', name: 'eins' })
    await flushPromises()
    expect(w.findAll('[data-run]').map(r => r.text())).toEqual(['+++ Anna: eins +++'])
    pushEvent({ nick: 'Ben', name: 'zwei' })
    await flushPromises()
    expect(w.findAll('[data-run]').map(r => r.text())).toEqual(['+++ Ben: zwei +++'])
    vi.advanceTimersByTime(4100)
    await flushPromises()
    expect(w.findAll('[data-run]')).toHaveLength(0)
    w.unmount()
  })

  it('ticker: each event runs once in its own element, the loop is never re-rendered', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'requestAnimationFrame', 'cancelAnimationFrame', 'performance', 'Date'] })
    pushEvent({ nick: 'Alt', name: 'vorher' }) // before the ticker existed: not shown
    const w = mount(NavBar)
    const loop = w.find('[data-testid=ticker-filler]').element
    const loopHtml = loop.innerHTML
    pushEvent({ nick: 'Anna', name: 'airhorn' })
    await flushPromises()
    const first = w.find('[data-run]').element
    expect(first.textContent).toBe('+++ Anna: airhorn +++')
    expect(w.find('[data-testid=ticker-filler]').classes()).toContain('ml-ticker__track--dim')
    const x = el => Number((el.style.transform.match(/-?[\d.]+/) || [NaN])[0])
    expect(x(first)).toBe(1024) // starts at the right edge (jsdom has no layout: 1024 px)
    vi.advanceTimersByTime(500)
    const before = x(first)
    expect(before).toBeLessThan(1024)
    pushEvent({ nick: 'Ben', name: 'vader' })
    await flushPromises()
    const all = w.findAll('[data-run]')
    expect(all.map(r => r.text())).toEqual(['+++ Anna: airhorn +++', '+++ Ben: vader +++'])
    expect(all[0].element).toBe(first) // same element
    expect(x(first)).toBe(before)      // not repositioned when the next one comes
    vi.advanceTimersByTime(100)
    expect(before - x(first)).toBeLessThan(0.1 * 600 + 1) // keeps moving steadily
    expect(w.find('[data-testid=ticker-filler]').element).toBe(loop)
    expect(loop.innerHTML).toBe(loopHtml)
    expect(w.text()).not.toContain('Alt: vorher')
    // after its run each event is gone, and the loop comes back
    vi.advanceTimersByTime(120000)
    await flushPromises()
    expect(w.findAll('[data-run]')).toHaveLength(0)
    expect(w.find('[data-testid=ticker-filler]').classes()).not.toContain('ml-ticker__track--dim')
    w.unmount()
  })
})

describe('leaderboard', () => {
  it('run tracker: only own points, plausibility data, explicit run score', async () => {
    let t = 0
    const submit = vi.fn().mockResolvedValue({ data: { rank: 1 } })
    const r = createRunTracker('jumprun', { now: () => t, submit })
    r.add({ points: 10, auto: true })
    r.add({ points: 20, auto: false })
    r.add({ points: 5 })
    t = 12000
    const before = boardVersion.value
    expect(await r.end()).toEqual({ rank: 1 })
    expect(submit).toHaveBeenCalledWith('jumprun', 25, 12)
    expect(boardVersion.value).toBe(before + 1)
    expect(await r.end()).toBeNull() // nothing collected: nothing sent
    expect(submit).toHaveBeenCalledTimes(1)
    t = 30000
    expect(await r.end(300)).toEqual({ rank: 1 })
    expect(submit).toHaveBeenLastCalledWith('jumprun', 300, 18)
    submit.mockRejectedValueOnce(new Error('429'))
    expect(await r.end(5)).toBeNull()
  })

  it('view: formula, own entry highlighted, top 1 in malz', async () => {
    const w = mount(LeaderboardView)
    await flushPromises()
    expect(axios.get).toHaveBeenCalledWith('/api/v1/leaderboard?limit=50&me=Jo')
    expect(w.text()).toContain("Highscore = Jump'n'Run-Bestwert + Kellerkind-Bestwert + 10 × Shouts")
    const rows = w.findAll('tbody tr')
    expect(rows.map(r => r.find('th').text())).toEqual(['Kim', 'JoDU'])
    expect(rows[0].classes()).toContain('text-malz')
    expect(rows[1].attributes('data-me')).toBe('true')
    expect(w.findAll('button').some(b => b.text() === 'löschen')).toBe(false) // no admin
  })

  it('view: own entry below the top list, admin can delete', async () => {
    sessionStorage.setItem('soundshouter.adminSecret', 's3cret')
    axios.get.mockResolvedValue({ data: { ...BOARD, entries: BOARD.entries.slice(0, 1) } })
    axios.delete.mockResolvedValue({})
    vi.spyOn(window, 'confirm').mockReturnValue(true)
    const w = mount(LeaderboardView)
    await flushPromises()
    expect(w.findAll('tbody th').map(t => t.text())).toEqual(['Kim', 'JoDU'])
    await w.find('button[aria-label="Eintrag Kim löschen"]').trigger('click')
    expect(axios.delete).toHaveBeenCalledWith('/api/v1/admin/leaderboard/Kim', { headers: { 'X-Admin-Secret': 's3cret' } })
    sessionStorage.clear()
  })
})

describe('views in the app', () => {
  afterEach(() => { window.location.hash = '' })

  it('#leaderboard and #keller; Kellerkind is loaded only there and played by yourself', async () => {
    window.location.hash = '#leaderboard'
    const w = mount(App, { attachTo: document.body })
    await flushPromises()
    expect(w.find('#board-title').exists()).toBe(true)
    expect(document.querySelector('ml-game')).toBeNull()

    window.location.hash = '#keller'
    window.dispatchEvent(new HashChangeEvent('hashchange'))
    await vi.waitFor(() => expect(document.querySelector('ml-game')).toBeTruthy(), { timeout: 5000 })
    const game = document.querySelector('ml-game')
    expect(game.getAttribute('game')).toBe('keller')
    expect(game.getAttribute('mode')).toBe('play')
    expect(w.find('#keller-title').text()).toBe('Kellerkind')
    expect(w.find('nav a[aria-current=page]').text()).toBe('Kellerkind')

    // a finished run is reported with the nickname
    axios.post.mockResolvedValue({ data: { rank: 1, keller_best: 70 } })
    game.dispatchEvent(new CustomEvent('ml-run-end', { detail: { game: 'keller', points: 70 } }))
    await flushPromises()
    expect(axios.post).toHaveBeenCalledWith('/api/v1/leaderboard/keller', { points: 70, seconds: expect.any(Number) }, { headers: { 'X-Nick': 'Jo' } })
    expect(w.find('[data-testid=keller-last-run]').text()).toContain('Lauf vorbei: 70 Punkte')

    // nickname dialog from the navigation
    await w.find('[data-testid=nick-chip]').trigger('click')
    expect(w.find('#nick-title').exists()).toBe(true)
    w.unmount()
  })

  it('shows a live event as toast', async () => {
    const w = mount(App, { attachTo: document.body })
    await flushPromises()
    pushEvent({ nick: 'Kim', name: 'vader', source: 'shout' })
    await flushPromises()
    expect(w.find('[data-testid=live-toast]').text()).toBe('+++ Kim: vader')
    w.unmount()
  })
})

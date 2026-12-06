import { describe, it, expect, vi, beforeEach } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))
vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn() } }))

import {
  createTapCounter, createKonami, KONAMI, isTypingTarget, pickSound, createCooldown,
  createSoundHook, relayUrl, loadSoundsEnabled, saveSoundsEnabled,
} from '../src/js/treff.js'
import {
  makeLevel, newSoundHints, ghostTouch, prostCheck, GAMES, SPEAKER_ROW, JCH, mouseAim, kellerFan, KELLER_PERKS, chooseBoss, KELLER_BOSSES, KELLER_EASY_BOSSES,
  RAUSCH_SECONDS, RAUSCH_JUMP, NORMAL_JUMP, TREFF_LIVES, TREFF_MAX_LIVES,
} from '../src/vendor/ml-games.js'
import NavBar from '../src/components/NavBar.vue'

const SOUNDS = [
  { id: 1, name: 'vader' }, { id: 2, name: 'shotgun' }, { id: 3, name: 'Prost Kollegen' }, { id: 4, name: 'bierdose' },
]

beforeEach(() => localStorage.clear())

describe('opening the easter egg', () => {
  it('needs five presses within the time window', () => {
    let t = 0
    const c = createTapCounter(5, 2500, () => t)
    for (let i = 0; i < 4; i++) { expect(c.press()).toBe(false); t += 400 }
    expect(c.press()).toBe(true)
    expect(c.count).toBe(0)
    // too slow: old presses expire
    for (let i = 0; i < 6; i++) { expect(c.press()).toBe(false); t += 1000 }
  })

  it('recognizes the Konami code, also after a wrong start', () => {
    const k = createKonami()
    const seq = ['KeyX', 'ArrowUp', ...KONAMI]
    const results = seq.map(code => k.key(code))
    expect(results.slice(0, -1).every(r => !r)).toBe(true)
    expect(results.at(-1)).toBe(true)
    expect(KONAMI.slice(0, 5).map(code => k.key(code)).some(Boolean)).toBe(false)
  })

  it('ignores typing in form fields', () => {
    expect(isTypingTarget(document.createElement('input'))).toBe(true)
    expect(isTypingTarget(document.createElement('textarea'))).toBe(true)
    expect(isTypingTarget(document.createElement('button'))).toBe(false)
    expect(isTypingTarget(null)).toBe(false)
  })

  it('the logo is a real button that emits egg on the fifth press', async () => {
    const w = mount(NavBar)
    const egg = w.find('button.ml-egg')
    expect(egg.attributes('type')).toBe('button')
    expect(egg.attributes('aria-label')).toMatch(/Soundshouter-Logo/)
    for (let i = 0; i < 3; i++) await egg.trigger('click')
    expect(egg.classes()).toContain('ml-egg--warm') // reward glow in malz from the 3rd press
    expect(w.emitted('egg')).toBeUndefined()
    await egg.trigger('click'); await egg.trigger('click')
    expect(w.emitted('egg')).toHaveLength(1)
    expect(egg.classes()).not.toContain('ml-egg--warm')
  })
})

describe('settings', () => {
  it('keeps the sound switch in localStorage', () => {
    expect(loadSoundsEnabled()).toBe(true)
    saveSoundsEnabled(false)
    expect(loadSoundsEnabled()).toBe(false)
  })

  it('builds the relay URL from the page location', () => {
    expect(relayUrl({ protocol: 'http:', host: 'lan:8000' })).toBe('ws://lan:8000/api/v1/treff/ws')
    expect(relayUrl({ protocol: 'https:', host: 'shout.example' })).toBe('wss://shout.example/api/v1/treff/ws')
  })
})

describe('sounds from the game', () => {
  it('prefers favourites, otherwise any sound', () => {
    const first = () => 0, last = () => 0.999
    expect(pickSound(SOUNDS, [2], { random: first }).id).toBe(2)
    expect(pickSound(SOUNDS, [2, 4], { random: last }).id).toBe(4)
    expect(pickSound(SOUNDS, [99], { random: last }).id).toBe(4) // unknown favourite: all sounds
    expect(pickSound(SOUNDS, [], { random: first }).id).toBe(1)
    expect(pickSound([], [1])).toBeNull()
  })

  it('with match only takes sounds with that name (beer mug), favourites first', () => {
    expect(pickSound(SOUNDS, [], { match: 'prost|bier', random: () => 0 }).id).toBe(3)
    expect(pickSound(SOUNDS, [4], { match: 'prost|bier', random: () => 0 }).id).toBe(4)
    expect(pickSound(SOUNDS.slice(0, 2), [], { match: 'prost|bier' })).toBeNull()
  })

  it('client cooldown per player', () => {
    let t = 0
    const cd = createCooldown(20000, () => t)
    expect(cd.left()).toBe(0)
    cd.start(); t = 4500
    expect(cd.left()).toBe(16)
    t = 20000
    expect(cd.left()).toBe(0)
  })

  it('sound hook: plays via the game endpoint, respects switch and cooldowns', async () => {
    let t = 0, on = true
    const post = vi.fn().mockResolvedValue({ data: 1 })
    const hook = createSoundHook({
      getSounds: () => SOUNDS, getFavorites: () => [2], enabled: () => on,
      cooldown: createCooldown(20000, () => t), post, random: () => 0,
    })
    expect(await hook()).toEqual({ ok: true, name: 'shotgun', id: 2 })
    expect(post).toHaveBeenCalledWith('/api/v1/treff/play/2?room=soundshouter', null, { headers: { 'X-Nick': expect.any(String) } })
    expect(await hook()).toEqual({ ok: false, wait: 20 }) // own cooldown, no request
    expect(post).toHaveBeenCalledTimes(1)

    t = 30000
    post.mockRejectedValueOnce({ response: { status: 429, data: { retry_after: 7 } } })
    expect(await hook()).toEqual({ ok: false, wait: 7 }) // room cooldown on the server
    post.mockRejectedValueOnce({ response: { status: 403 } })
    expect(await hook()).toBeNull() // disabled in config.toml
    post.mockRejectedValueOnce(new Error('network'))
    expect(await hook()).toEqual({ ok: false, msg: 'gerade nicht' })

    expect(await hook({ match: 'prost|bier' })).toEqual({ ok: true, name: 'Prost Kollegen', id: 3 })
    t = 60000
    on = false
    expect(await hook()).toBeNull()
    expect(post).toHaveBeenCalledTimes(5)
  })
})

describe('jump\'n\'run level', () => {
  const speakers = L => {
    const cols = []
    for (let i = 0; i < 60; i++) {
      for (let c = 0; c < JCH; c++) if (L.solid(i * JCH + c, SPEAKER_ROW) === 's') cols.push(i * JCH + c)
    }
    return cols
  }

  it('speaker blocks come from the seed: same place for everyone, rare, reachable', () => {
    const a = speakers(makeLevel(1234, 0, { speakers: true }))
    const b = speakers(makeLevel(1234, 0, { speakers: true }))
    expect(a).toEqual(b)
    expect(a.length).toBeGreaterThan(20)
    expect(a.length).toBeLessThan(50)
    const gaps = a.slice(1).map((c, i) => c - a[i])
    const mean = gaps.reduce((x, y) => x + y, 0) / gaps.length
    expect(mean).toBeGreaterThan(20)
    expect(mean).toBeLessThan(40)
    const L = makeLevel(1234, 0, { speakers: true })
    for (const c of a) {
      for (let r = SPEAKER_ROW + 1; r < 13; r++) expect(L.solid(c, r)).toBeNull() // free below: can be bumped
      expect(L.solid(c, 13)).toBe('g')
    }
    expect(speakers(makeLevel(99, 0, { speakers: true }))).not.toEqual(a)
  })

  it('without the option the level is unchanged', () => {
    const plain = makeLevel(1234), withExtras = makeLevel(1234, 0, { speakers: true, mugs: true })
    expect(speakers(plain)).toEqual([])
    for (let col = 0; col < 40 * JCH; col++) {
      for (let r = 0; r < 15; r++) {
        const s = withExtras.solid(col, r)
        expect(s === 's' ? null : s).toBe(plain.solid(col, r))
      }
    }
  })

  it('beer mugs come from the seed and float above ground or a platform', () => {
    const mugs = L => { const out = []; for (let i = 0; i < 60; i++) out.push(...L.chunk(i).mugs.map(m => [m.x, m.y])); return out }
    const a = mugs(makeLevel(77, 0, { mugs: true }))
    expect(a).toEqual(mugs(makeLevel(77, 0, { mugs: true })))
    expect(a.length).toBeGreaterThan(8)
    expect(a.length).toBeLessThan(35)
    const L = makeLevel(77, 0, { mugs: true })
    for (const [x, y] of a) {
      const col = Math.floor(x / 18), row = Math.floor(y / 18)
      expect(L.solid(col, row)).toBeNull()
      expect(L.solid(col, row + 1)).not.toBeNull()
    }
  })
})

describe('network: sound hints', () => {
  it('reports new triggers by others once, not old ones of players joining', () => {
    const seen = new Map()
    expect(newSoundHints(seen, [{ id: 'a', d: { n: 'Jo', snd: { k: 3, n: 'vader', c: 40 } } }])).toEqual([])
    expect(newSoundHints(seen, [{ id: 'a', d: { n: 'Jo', snd: { k: 3, n: 'vader', c: 40 } } }])).toEqual([])
    expect(newSoundHints(seen, [
      { id: 'a', d: { n: 'Jo', snd: { k: 4, n: 'shotgun', c: 72 } } },
      { id: 'b', d: { n: 'Kim' } },
    ])).toEqual([{ id: 'a', player: 'Jo', name: 'shotgun', col: 72 }])
    expect(newSoundHints(seen, [{ id: 'b', d: { n: 'Kim', snd: { k: 1, n: '<b>x</b>', c: 'x' } } }]))
      .toEqual([{ id: 'b', player: 'Kim', name: 'bxb', col: null }])
    expect(seen.has('a')).toBe(false) // gone players are forgotten
  })
})

describe('Malzrausch', () => {
  function game() {
    const events = []
    const api = {
      opts: { room: 'test-' + Math.random() }, isAuto: () => false, addScore: () => {},
      soundHook: null, soundEvent: d => events.push(d), players: () => {},
    }
    const g = GAMES.treff.create(api)
    const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
    return { g, inp, events }
  }

  it('lasts eight seconds', () => {
    const { g, inp } = game()
    expect(g.state().rausch).toBe(0)
    // no real mugs on the way during the test
    const first = Math.floor(g.state().x / (JCH * 18))
    for (let i = Math.max(0, first - 2); i < first + 12; i++) g.level.chunk(i).mugs.forEach(m => { m.taken = true })
    g.drink()
    expect(g.state().rausch).toBe(RAUSCH_SECONDS)
    expect(g.state().rn).toBe(1)
    for (let i = 0; i < 79; i++) g.update(0.1, inp)
    expect(g.state().rausch).toBeGreaterThan(0)
    for (let i = 0; i < 2; i++) g.update(0.1, inp)
    expect(g.state().rausch).toBe(0)
    g.destroy()
  })

  it('jumps higher while it lasts', () => {
    expect(RAUSCH_JUMP).toBeGreaterThan(NORMAL_JUMP)
  })

  it('ghosts bounce off instead of hurting', () => {
    const p = { vy: 0, inv: 0 }
    expect(ghostTouch(p, 3)).toBe('bounce')
    expect(p.vy).toBe(0) // no knock-back
    expect(p.inv).toBeLessThan(1)
    const q = { vy: 0, inv: 0 }
    expect(ghostTouch(q, 0)).toBe('hit')
    expect(q.vy).toBeLessThan(0)
  })

  it('PROST once per pair and Rausch, only when both are in it and close', () => {
    const done = new Set()
    const me = { rausch: 5, x: 100, y: 200 }
    const peer = { id: 'p1', x: 110, y: 200, r: true, rn: 1 }
    expect(prostCheck(done, 1, me, { ...peer, r: false })).toBe(false)
    expect(prostCheck(done, 1, { ...me, rausch: 0 }, peer)).toBe(false)
    expect(prostCheck(done, 1, me, { ...peer, x: 200 })).toBe(false)
    expect(prostCheck(done, 1, me, peer)).toBe(true)
    expect(prostCheck(done, 1, me, peer)).toBe(false) // same pair, same Rausch
    expect(prostCheck(done, 1, me, { ...peer, id: 'p2' })).toBe(true) // other player
    expect(prostCheck(done, 2, me, peer)).toBe(true) // my next Rausch
    expect(prostCheck(done, 2, me, { ...peer, rn: 2 })).toBe(true) // their next Rausch
  })
})

describe('Kellerkind', () => {
  it('runs and reports the score when the run is over', () => {
    const ends = []
    const api = { opts: {}, isAuto: () => true, addScore: () => {}, enterDoor: () => {}, runEnd: p => ends.push(p) }
    const g = GAMES.keller.create(api)
    const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
    // the autopilot plays a while, then the last heart is lost
    for (let i = 0; i < 400; i++) g.update(0.05, inp)
    const p = g.state().p
    p.hp = 1; p.inv = 0; p.backupUsed = true // the autopilot may have picked up a Backup
    g.hurt()
    expect(ends).toHaveLength(1)
    expect(ends[0]).toBe(g.state().score)
    for (let i = 0; i < 100; i++) g.update(0.05, inp) // game over screen: reported once
    expect(ends).toHaveLength(1)
  })

  function keller() {
    const api = { opts: {}, isAuto: () => false, addScore: () => {}, enterDoor: () => {}, runEnd: () => {} }
    const g = GAMES.keller.create(api)
    const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
    const S = () => g.state()
    S().p.inv = 0
    S().enemies.length = 0 // start room is empty anyway
    return { g, inp, S }
  }

  it('mouse only aims: it never moves the figure, a click shoots towards the pointer', () => {
    const { g, inp, S } = keller()
    const p = S().p, x0 = p.x, y0 = p.y
    Object.assign(inp.pointer, { type: 'mouse', over: true, x: p.x + 100, y: p.y, down: false })
    for (let i = 0; i < 10; i++) g.update(0.05, inp)
    expect([p.x, p.y]).toEqual([x0, y0])
    expect(S().shots).toHaveLength(0) // hovering does not shoot
    inp.pointer.down = true
    g.update(0.05, inp)
    expect([p.x, p.y]).toEqual([x0, y0])
    const shot = S().shots[0]
    expect(shot.vx).toBeGreaterThan(150)
    expect(Math.abs(shot.vy)).toBeLessThan(1)
    // diagonal aim, held button = continuous fire at the fire rate
    inp.pointer.x = p.x - 50; inp.pointer.y = p.y - 50
    const seen = new Set(S().shots)
    for (let i = 0; i < 20; i++) { g.update(0.05, inp); S().shots.forEach(x => seen.add(x)) }
    const last = S().shots.at(-1)
    expect(last.vx).toBeLessThan(0); expect(last.vy).toBeLessThan(0)
    expect(Math.abs(Math.abs(last.vx) - Math.abs(last.vy))).toBeLessThan(1)
    expect(seen.size).toBeGreaterThanOrEqual(3) // 1 s at 0.36 s fire rate
    expect(mouseAim({ x: 10, y: 10 }, { x: 13, y: 10 })).toBeNull()
  })

  it('WASD moves, touch still walks towards the finger', () => {
    const { g, inp, S } = keller()
    const p = S().p, x0 = p.x
    inp.held.add('KeyD')
    for (let i = 0; i < 5; i++) g.update(0.05, inp)
    expect(p.x).toBeGreaterThan(x0)
    inp.held.clear()
    const x1 = p.x, y1 = p.y
    Object.assign(inp.pointer, { type: 'touch', x: p.x, y: p.y + 80, down: true })
    for (let i = 0; i < 5; i++) g.update(0.05, inp)
    expect(p.y).toBeGreaterThan(y1)
    expect(Math.abs(p.x - x1)).toBeLessThan(1)
  })

  it('a new weapon replaces the old one', () => {
    const { g, S } = keller()
    expect(S().p.weapon).toBe('korken')
    g.give('konfetti')
    expect(S().p.weapon).toBe('konfetti')
    g.give('laser')
    expect(S().p.weapon).toBe('laser')
  })

  it('Konfetti-Kanone shoots a fan of five', () => {
    const { g, inp, S } = keller()
    g.give('konfetti')
    const p = S().p
    Object.assign(inp.pointer, { type: 'mouse', over: true, x: p.x, y: p.y - 100, down: true })
    g.update(0.05, inp)
    const shots = S().shots.filter(s => s.friendly)
    expect(shots.length === 5 || shots.length === 10).toBe(true) // Doppelklick is not taken here
    const angles = shots.map(s => Math.atan2(s.vy, s.vx)).sort((a, b) => a - b)
    expect(angles.at(-1) - angles[0]).toBeCloseTo(0.7, 1)
    expect(kellerFan(1, 0, 5, 0.7).map(d => +Math.atan2(d.y, d.x).toFixed(3))).toEqual([-0.35, -0.175, 0, 0.175, 0.35])
  })

  it('perks stack up to their limit', () => {
    const { g, S } = keller()
    const p = S().p, fire0 = p.fire
    expect([1, 2, 3, 4, 5].map(() => g.give('kuehlpad'))).toEqual([true, true, true, false, false])
    expect(p.perks.kuehlpad).toBe(KELLER_PERKS.kuehlpad.max)
    expect(p.fire).toBeCloseTo(fire0 * 0.85 ** 3)
    g.give('overclock'); g.give('overclock'); g.give('overclock')
    expect(p.perks.overclock).toBe(2)
    expect(p.max).toBe(2) // two hearts less, never below one heart
  })

  it('Backup prevents one death per Keller', () => {
    const { g, S } = keller()
    g.give('backup')
    expect(g.give('backup')).toBe(false) // only once
    const p = S().p
    p.hp = 1; p.inv = 0
    g.hurt()
    expect(S().over).toBe(false)
    expect(p.hp).toBe(2)
    expect(p.backupUsed).toBe(true)
    p.hp = 1; p.inv = 0
    g.hurt()
    expect(S().over).toBe(true)
  })

  it('every weapon and perk works with the autopilot (no errors, enemies die)', () => {
    for (const w of ['peitsche', 'konfetti', 'laser', 'bumerang', 'mine', 'granate']) {
      const api = { opts: {}, isAuto: () => true, addScore: () => {}, enterDoor: () => {}, runEnd: () => {} }
      const g = GAMES.keller.create(api)
      g.give(w); Object.keys(KELLER_PERKS).forEach(id => g.give(id))
      const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      for (let i = 0; i < 1500; i++) { g.update(0.05, inp); if (g.state().over) break }
      expect(g.state().score, w).toBeGreaterThan(0)
    }
  })

  describe('bosses', () => {
    function arena(kind) {
      const k = keller()
      const p = k.S().p
      p.max = p.hp = 400; p.dmg = 3; // the test is about the boss, not about surviving
      const idle = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      for (let i = 0; i < 10; i++) k.g.update(0.05, idle) // room fade-in
      const boss = k.g.spawnBoss(kind)
      return { ...k, p, boss }
    }

    it('choice: Keller 1 from the easy ones, never the same twice in a row', () => {
      for (let i = 0; i < 50; i++) expect(KELLER_EASY_BOSSES).toContain(chooseBoss(1, null))
      let prev = null
      for (let f = 2; f < 200; f++) { const b = chooseBoss(f, prev); expect(b).not.toBe(prev); expect(KELLER_BOSSES[b]).toBeTruthy(); prev = b }
      const seen = new Set(Array.from({ length: 300 }, (_, i) => chooseBoss(2 + i, null)))
      expect(seen.size).toBe(Object.keys(KELLER_BOSSES).length)
    })

    it.each(Object.keys(KELLER_BOSSES))('%s spawns and the autopilot beats it without errors', kind => {
      const api = { opts: {}, isAuto: () => true, addScore: () => {}, enterDoor: () => {}, runEnd: () => {} }
      const g = GAMES.keller.create(api)
      const p = g.state().p
      p.max = p.hp = 1000; p.dmg = 2.5
      const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      g.spawnBoss(kind)
      let i = 0
      for (; i < 8000 && g.state().enemies.some(e => e.type === 'boss'); i++) g.update(0.05, inp)
      expect(g.state().enemies.some(e => e.type === 'boss'), `${kind} still alive`).toBe(false)
    })

    it('Endlos-Bug splits below 50 % and below 25 %', () => {
      const { g, S, boss } = arena('endlos')
      const minions = () => S().enemies.filter(e => e.minion).length
      const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      g.damage(boss, boss.max * 0.55); g.update(0.01, inp)
      expect(minions()).toBe(2)
      g.update(0.01, inp)
      expect(minions()).toBe(2) // only once per threshold
      g.damage(boss, boss.max * 0.25); g.update(0.01, inp)
      expect(minions()).toBe(4)
    })

    it('Router: shield while online, vulnerable during the restart', () => {
      const { g, S, boss } = arena('router')
      const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      const hp0 = boss.hp
      g.damage(boss, 5)
      expect(boss.hp).toBe(hp0)
      expect(boss.phase).toBe('online')
      for (let i = 0; i < 300 && boss.phase !== 'reboot'; i++) g.update(0.05, inp)
      expect(boss.phase).toBe('reboot')
      g.damage(boss, 5)
      expect(boss.hp).toBe(hp0 - 5)
      expect(S().shots.some(s => !s.friendly)).toBe(true) // it fired its spiral before
    })

    it('Captcha-Wächter: shielded while its bugs live, open afterwards', () => {
      const { g, S, boss } = arena('captcha')
      const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      for (let i = 0; i < 20; i++) g.update(0.05, inp)
      const minions = S().enemies.filter(e => e.minion)
      expect(minions.length).toBeGreaterThanOrEqual(2)
      const hp0 = boss.hp
      g.damage(boss, 5)
      expect(boss.hp).toBe(hp0)
      minions.forEach(m => { m.hp = 0 })
      for (let i = 0; i < 3; i++) g.update(0.05, inp)
      expect(boss.shield).toBe(false)
      g.damage(boss, 5)
      expect(boss.hp).toBe(hp0 - 5)
    })

    it('Druckerwarteschlange: warns before the dash and leaves paper jams', () => {
      const { g, S, boss, p } = arena('drucker')
      p.x += 120; p.y += 50 // off the middle row/column (jams never block a door)
      const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      const rocks0 = S().rooms.get('0,0').rocks.size
      let warned = false
      for (let i = 0; i < 400; i++) { g.update(0.05, inp); if (boss.phase === 'aim') { warned = true; expect(boss.tele).toBeGreaterThan(0) } }
      expect(warned).toBe(true)
      expect(S().rooms.get('0,0').rocks.size).toBeGreaterThan(rocks0)
    })

    it('Update gets faster with less life', () => {
      const { g, boss } = arena('update')
      const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
      boss.cd = 0; g.update(0.01, inp)
      const calm = boss.cd
      g.damage(boss, boss.max * 0.8); boss.cd = 0; g.update(0.01, inp)
      expect(boss.cd).toBeLessThan(calm)
    })
  })
})

describe('Treffpunkt: lives and game over', () => {
  function game(auto = false) {
    const ends = []
    const api = {
      opts: { room: 'leben-' + Math.random() }, isAuto: () => auto, addScore: () => {},
      soundHook: null, soundEvent: () => {}, players: () => {}, runEnd: p => ends.push(p),
    }
    const g = GAMES.treff.create(api)
    const inp = { held: new Set(), pressed: new Set(), taps: [], swipe: null, pointer: { x: 0, y: 0, down: false } }
    return { g, inp, ends }
  }
  const tick = (g, inp, n = 1) => { for (let i = 0; i < n; i++) g.update(0.05, inp) }

  it('a ghost costs one heart, then you blink (invulnerable) for a moment', () => {
    const { g } = game()
    expect(g.state().lives).toBe(TREFF_LIVES)
    g.hurt()
    expect(g.state().lives).toBe(TREFF_LIVES - 1)
    expect(g.state().inv).toBeGreaterThan(1)
    g.drink() // Malzrausch: ghosts bounce off
    g.hurt()
    expect(g.state().lives).toBe(TREFF_LIVES - 1)
    g.destroy()
  })

  it('falling costs a heart even in the Malzrausch; 0 hearts = game over, reported once', () => {
    const { g, inp, ends } = game()
    g.drink()
    g.fall(); tick(g, inp)
    expect(g.state().lives).toBe(TREFF_LIVES - 1)
    expect(g.state().over).toBe(false)
    tick(g, inp, 20) // respawn
    g.hurt() // Malzrausch: the ghost bounces off
    expect(g.state().lives).toBe(TREFF_LIVES - 1)
    g.fall(); tick(g, inp, 20)
    g.fall(); tick(g, inp)
    expect(g.state().lives).toBe(0)
    expect(g.state().over).toBe(true)
    expect(ends).toHaveLength(1)
    tick(g, inp, 30)
    g.hurt(); g.fall(); tick(g, inp)
    expect(ends).toHaveLength(1) // nothing more while it is over
    g.destroy()
  })

  it('again: space or tap restarts with full hearts and a new run', () => {
    const { g, inp } = game()
    for (let i = 0; i < TREFF_LIVES; i++) { g.fall(); tick(g, inp, i < TREFF_LIVES - 1 ? 20 : 1) }
    expect(g.state().over).toBe(true)
    inp.taps.push({ x: 1, y: 1 }); tick(g, inp) // too early (0.6 s protection)
    expect(g.state().over).toBe(true)
    inp.taps.length = 0; tick(g, inp, 15)
    inp.pressed.add('Space'); tick(g, inp)
    expect(g.state().over).toBe(false)
    expect(g.state().lives).toBe(TREFF_LIVES)
    expect(g.state().run).toEqual({ coins: 0, fives: 0, dist: expect.any(Number) })
    g.destroy()
  })

  it('the autopilot never loses hearts', () => {
    const { g, inp, ends } = game(true)
    g.hurt(); g.fall(); tick(g, inp)
    expect(g.state().lives).toBe(TREFF_LIVES)
    expect(ends).toHaveLength(0)
    g.destroy()
  })

  it('heart pickups come from the seed, are rare and fill up to 5 at most', () => {
    const hearts = L => { const out = []; for (let i = 0; i < 80; i++) out.push(...L.chunk(i).hearts.map(h => h.x)); return out }
    const a = hearts(makeLevel(4242, 0, { mugs: true, hearts: true }))
    expect(a).toEqual(hearts(makeLevel(4242, 0, { mugs: true, hearts: true })))
    expect(a.length).toBeGreaterThan(3)
    expect(a.length).toBeLessThan(20)
    expect(hearts(makeLevel(4242, 0, { mugs: true }))).toEqual([])
    // pickup limit: put hearts right on the player
    const { g, inp } = game()
    const L = g.level, s = g.state()
    const ch = L.chunk(Math.floor(s.x / (JCH * 18)))
    for (let i = 0; i < 4; i++) ch.hearts.push({ x: s.x + 7, y: s.y + 7, taken: false })
    tick(g, inp)
    expect(g.state().lives).toBe(TREFF_MAX_LIVES)
    expect(ch.hearts.filter(h => !h.taken).length).toBeGreaterThanOrEqual(2) // not taken when full
    g.destroy()
  })
})

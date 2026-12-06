// Easter egg "Treffpunkt": the networked jump'n'run from the megalaessig arcade
// (src/vendor/ml-games.js). Everything here is plain logic so it can be tested
// without a canvas: how the egg is opened, settings in localStorage, which sound a
// speaker block plays and the client-side cooldown.
import axios from './axios'
import { nickHeaders } from './nick.js'

export const ROOM = 'soundshouter'
export const SOUNDS_KEY = 'soundshouter.treff.sounds'
/** One game sound per player within this time (the server adds 10 s per room). */
export const CLIENT_COOLDOWN_MS = 20000

// ---------------------------------------------------------------------------
// opening the egg

/** Counts presses; `press()` is true on the n-th press within `windowMs`. */
export function createTapCounter(n = 5, windowMs = 2500, now = () => Date.now()) {
  let times = []
  return {
    press() {
      const t = now()
      times = times.filter(x => t - x < windowMs)
      times.push(t)
      if (times.length >= n) { times = []; return true }
      return false
    },
    get count() { return times.length },
  }
}

export const KONAMI = ['ArrowUp', 'ArrowUp', 'ArrowDown', 'ArrowDown', 'ArrowLeft', 'ArrowRight', 'ArrowLeft', 'ArrowRight', 'KeyB', 'KeyA']

/** Follows key codes; `key(code)` is true when the Konami code is complete. */
export function createKonami(sequence = KONAMI) {
  let recent = []
  return {
    key(code) {
      recent = [...recent, code].slice(-sequence.length)
      if (recent.length === sequence.length && recent.every((c, i) => c === sequence[i])) { recent = []; return true }
      return false
    },
  }
}

/** Typing into a form field never opens the egg. */
export function isTypingTarget(el) {
  if (!el) return false
  const tag = (el.tagName || '').toLowerCase()
  return tag === 'input' || tag === 'textarea' || tag === 'select' || !!el.isContentEditable
}

// ---------------------------------------------------------------------------
// settings

function read(key) {
  try { return localStorage.getItem(key) } catch { return null }
}
function write(key, value) {
  try { localStorage.setItem(key, value) } catch { /* storage blocked */ }
}

export function loadSoundsEnabled() { return read(SOUNDS_KEY) !== 'off' }
export function saveSoundsEnabled(on) { write(SOUNDS_KEY, on ? 'on' : 'off') }

/** WebSocket of the relay on the same host the web app came from. */
export function relayUrl(loc = window.location) {
  return (loc.protocol === 'https:' ? 'wss://' : 'ws://') + loc.host + '/api/v1/treff/ws'
}

// ---------------------------------------------------------------------------
// sounds from the game

/**
 * Picks the sound for a speaker block: one of the player's favourites if there are
 * any, otherwise any sound. With `match` (a regex source, e.g. "prost|bier") only
 * sounds with a matching name count; null if there is none.
 */
export function pickSound(sounds, favoriteIds, { match, random = Math.random } = {}) {
  let pool = sounds || []
  if (match) {
    const re = new RegExp(match, 'i')
    pool = pool.filter(s => re.test(s.name))
  }
  if (!pool.length) return null
  const fav = new Set(favoriteIds || [])
  const favs = pool.filter(s => fav.has(s.id))
  const from = favs.length ? favs : pool
  return from[Math.min(from.length - 1, Math.floor(random() * from.length))]
}

export function createCooldown(ms = CLIENT_COOLDOWN_MS, now = () => Date.now()) {
  let until = 0
  return {
    /** seconds left, 0 when ready */
    left() { return Math.max(0, Math.ceil((until - now()) / 1000)) },
    start() { until = now() + ms },
  }
}

/**
 * The `soundHook` for <ml-game>: plays a sound via the game endpoint (cooldown per
 * room on the server) and answers {ok, name} / {ok:false, wait} / {ok:false, msg},
 * or null when game sounds are off or there is nothing to play.
 */
export function createSoundHook({ getSounds, getFavorites, enabled, cooldown = createCooldown(), room = ROOM, post = axios.post, random }) {
  return async ({ match } = {}) => {
    if (!enabled()) return null
    const wait = cooldown.left()
    if (wait) return { ok: false, wait }
    const sound = pickSound(getSounds(), getFavorites(), { match, random })
    if (!sound) return null
    try {
      await post(`/api/v1/treff/play/${sound.id}?room=${encodeURIComponent(room)}`, null, { headers: nickHeaders() })
      cooldown.start()
      return { ok: true, name: sound.name, id: sound.id }
    } catch (e) {
      const status = e && e.response && e.response.status
      if (status === 429) return { ok: false, wait: Number(e.response.data && e.response.data.retry_after) || 10 }
      if (status === 403) return null // switched off in config.toml
      return { ok: false, msg: 'gerade nicht' }
    }
  }
}

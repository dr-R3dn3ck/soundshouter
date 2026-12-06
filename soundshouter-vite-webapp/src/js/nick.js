// The nickname used everywhere in the web app: SHOUTs (leaderboard), uploads (shown to
// the admin), the games and the live ticker. Kept per browser in localStorage; there
// are no accounts. The server accepts the same characters (src/leaderboard.rs).
import { ref } from 'vue'

export const NICK_KEY = 'soundshouter.nick'
/** where the jump'n'run kept its player name before the nickname was global */
export const OLD_GAME_NAME_KEY = 'soundshouter.treff.name'
export const MAX_NICK = 20

/** letters, digits, space, . _ -; trimmed, at most 20 characters */
export function cleanNick(value) {
  return String(value ?? '').replace(/[^\p{L}\p{N} ._-]/gu, '').trim().slice(0, MAX_NICK).trim()
}

export function isValidNick(value) {
  const v = String(value ?? '').trim()
  return v.length > 0 && [...v].length <= MAX_NICK && cleanNick(v) === v
}

function storage() {
  try { return window.localStorage } catch { return null }
}

/** stored nickname, else the old game name, else a new "Gast-<Zahl>" (saved) */
export function initialNick(store = storage(), random = Math.random) {
  let n = ''
  try { n = cleanNick(store && store.getItem(NICK_KEY)) } catch { /* blocked */ }
  if (!n) {
    let old = ''
    try { old = cleanNick(store && store.getItem(OLD_GAME_NAME_KEY)) } catch { /* blocked */ }
    n = old || `Gast-${100 + Math.floor(random() * 900)}`
    try {
      store && store.setItem(NICK_KEY, n)
      store && store.removeItem(OLD_GAME_NAME_KEY)
    } catch { /* not remembered */ }
  }
  return n
}

export const nick = ref(initialNick())

/** sets and remembers the nickname; false if it is not valid */
export function setNick(value) {
  if (!isValidNick(value)) return false
  nick.value = String(value).trim()
  try { storage() && storage().setItem(NICK_KEY, nick.value) } catch { /* not remembered */ }
  return true
}

/** header that tells the server who is shouting / uploading / playing */
export function nickHeaders() {
  return { 'X-Nick': encodeURIComponent(nick.value) }
}

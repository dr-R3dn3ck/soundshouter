// What the server is doing, and messages for the user when something goes wrong:
// playback paused by an admin, the live connection lost, sounds that could not be
// loaded or played.
import { ref } from 'vue'

/** an admin paused playback: nothing is played until it is resumed */
export const paused = ref(false)
/** the live connection (Server-Sent Events) is up; null until the first attempt */
export const liveConnected = ref(null)
/** sounds/categories could not be loaded */
export const loadFailed = ref(false)
/** short error message shown as a toast: { id, text } */
export const errorNotice = ref(null)
/** the last SHOUT that failed: { id, n }; sound buttons take back their "played" feedback */
export const failedShout = ref(null)

export const ERROR_MS = 4000
let timer = null
let counter = 0

export function showError(text, { timeout = ERROR_MS } = {}) {
  errorNotice.value = { id: ++counter, text }
  clearTimeout(timer)
  if (timeout > 0) timer = setTimeout(() => { errorNotice.value = null }, timeout)
}

export function clearError() {
  clearTimeout(timer)
  errorNotice.value = null
}

/** message for a failed POST /play (axios error) */
export function playErrorText(err) {
  const status = err?.response?.status
  const code = err?.response?.data?.error
  if (code === 'paused') return 'Die Wiedergabe ist gerade pausiert.'
  if (status === 429) return 'Zu schnell. Kurz warten, dann wieder SHOUT.'
  if (status === 404) return 'Diesen Sound gibt es nicht mehr.'
  if (status === 503) return 'Der Server kann gerade nichts abspielen.'
  if (!err?.response) return 'Der Server ist nicht erreichbar.'
  return 'Der Sound konnte nicht abgespielt werden.'
}

export function shoutFailed(id, err) {
  if (err?.response?.data?.error === 'paused') paused.value = true
  failedShout.value = { id, n: ++counter }
  showError(playErrorText(err))
}

/** asks the server for its state once (the live stream keeps it current afterwards) */
export async function loadStatus(http) {
  try {
    const { data } = await http.get('/api/v1/status')
    paused.value = !!data?.paused
    return data
  } catch {
    return null
  }
}

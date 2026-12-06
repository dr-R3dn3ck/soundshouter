// Live events from the server (Server-Sent Events on /api/v1/events): every accepted
// SHOUT or game sound. Feeds the ticker in the navigation and, on phones where the
// ticker is hidden, a short toast above the icon bar.
import { ref } from 'vue'

export const TICKER_FILLER = ['LAUTSPRECHER AN, RECHNER AN', 'SHOUT VERANTWORTUNGSVOLL', 'ping lan.party: ttl=1337']
/** the fixed ticker texts; admins change them (GET /api/v1/ticker, live event `ticker`) */
export const tickerLines = ref([...TICKER_FILLER])
export function setTickerLines(lines) {
  if (Array.isArray(lines) && lines.length) tickerLines.value = lines.map(String)
}
export async function loadTicker(http) {
  try { setTickerLines((await http.get('/api/v1/ticker')).data.lines) } catch { /* defaults */ }
}
export const MAX_TICKER = 10
export const TOAST_MS = 3500

/** newest first */
export const tickerEvents = ref([])
export const toast = ref(null)
let toastTimer = null
let toastId = 0

export function eventText(ev) {
  return `${ev.nick}: ${ev.name}`
}

const listeners = new Set()
/** called once for every new event (the ticker shows each event exactly once) */
export function onLiveEvent(cb) {
  listeners.add(cb)
  return () => listeners.delete(cb)
}

/** remembers an event (newest first, at most 10), tells the ticker and shows the toast */
export function pushEvent(ev, { timeout = TOAST_MS } = {}) {
  if (!ev || !ev.name) return
  const text = eventText(ev)
  tickerEvents.value = [{ ...ev, text }, ...tickerEvents.value].slice(0, MAX_TICKER)
  listeners.forEach(cb => { try { cb({ ...ev, text }) } catch { /* a broken listener must not stop the others */ } })
  toast.value = { id: ++toastId, text }
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => { toast.value = null }, timeout)
}

/**
 * Movement of the live events in the ticker. All events share one speed v (px/s).
 * A new event is put right behind the last one (at the right edge if there is room);
 * v rises smoothly (limited acceleration, positions never jump) so that the newest
 * event is visible within `horizon` seconds, and falls back to `base` when it is calm.
 * Above `max` the events still waiting outside on the right are dropped in favour of
 * the newest one, so the ticker never lags behind.
 */
export function createTickerEngine({ base = 140, max = 600, gap = 48, accel = 1500, horizon = 0.8, margin = 40 } = {}) {
  let items = [] // {id, text, width, x, due}
  let v = base, now = 0
  const visible = (it, w) => it.x < w - margin
  function required(w) {
    let need = base
    for (const it of items) {
      if (visible(it, w)) continue
      need = Math.max(need, (it.x - (w - margin)) / Math.max(0.05, it.due - now))
    }
    return need
  }
  return {
    get speed() { return v },
    get items() { return items },
    /** adds an event of `width` px to a ticker of `w` px; returns dropped ids */
    add(id, text, width, w) {
      const last = items[items.length - 1]
      let x = Math.max(w, last ? last.x + last.width + gap : w)
      let dropped = []
      if ((x - (w - margin)) / horizon > max) {
        // too much at once: drop what is still waiting outside, the newest goes next
        dropped = items.filter(it => it.x >= w).map(it => it.id)
        items = items.filter(it => it.x < w)
        const lastVisible = items[items.length - 1]
        x = Math.max(w, lastVisible ? lastVisible.x + lastVisible.width + gap : w)
      }
      items.push({ id, text, width, x, due: now + horizon })
      return dropped
    },
    /** advances by dt seconds; returns the ids that left the ticker on the left */
    step(dt, w) {
      now += dt
      const target = Math.min(max, required(w))
      const dv = accel * dt
      v = target > v ? Math.min(target, v + dv) : Math.max(target, v - dv)
      const gone = []
      items = items.filter(it => {
        it.x -= v * dt
        if (it.x + it.width < 0) { gone.push(it.id); return false }
        return true
      })
      return gone
    },
  }
}

/**
 * connects to the event stream; `onSounds` is called when an admin withdrew, restored,
 * changed or deleted a sound, `onControl({ paused })` at the start and when an admin
 * pauses or resumes playback, `onParty({ reason })` when the party queue or song changes, `onState(connected)` when the connection opens or is
 * lost (the browser reconnects by itself). Returns a function that disconnects.
 */
export function connectLive(onEvent = pushEvent, Source = window.EventSource, onSounds = () => {},
                            { onControl = () => {}, onState = () => {}, onParty = () => {}, onUploads = () => {}, onTicker = () => {} } = {}) {
  if (!Source) return () => {}
  const es = new Source('/api/v1/events')
  es.onopen = () => onState(true)
  es.onerror = () => onState(false)
  es.addEventListener('control', e => {
    try { onControl(JSON.parse(e.data)) } catch { /* ignore broken events */ }
  })
  es.addEventListener('play', e => {
    try { onEvent(JSON.parse(e.data)) } catch { /* ignore broken events */ }
  })
  es.addEventListener('sounds', e => {
    try { onSounds(JSON.parse(e.data)) } catch { /* ignore broken events */ }
  })
  es.addEventListener('ticker', e => {
    try { onTicker(JSON.parse(e.data)) } catch { /* ignore broken events */ }
  })
  es.addEventListener('uploads', e => {
    try { onUploads(JSON.parse(e.data)) } catch { /* ignore broken events */ }
  })
  es.addEventListener('party', e => {
    try { onParty(JSON.parse(e.data)) } catch { /* ignore broken events */ }
  })
  return () => es.close()
}

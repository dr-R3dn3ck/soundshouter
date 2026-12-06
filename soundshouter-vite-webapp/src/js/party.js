// Party mode: guests search the music service, request songs under their nickname and
// vote; the server keeps the queue and plays it (src/party in the server). The live
// stream sends a `party` event whenever the queue or the song changes.
import { ref } from 'vue'
import { nickHeaders } from './nick.js'

/** party mode is on (GET /api/v1/party says so); shows the "Party" link */
export const partyEnabled = ref(false)
/** bumped by the live `party` event: the party view reloads */
export const partyVersion = ref(0)
export function partyChanged() { partyVersion.value++ }

/** the party state for the "now playing" box in the sidebar (null until loaded) */
export const partyNow = ref(null)
export async function refreshPartyNow(http) {
  try { partyNow.value = await fetchParty(http) } catch { /* keeps the last state */ }
}

/** set by the search at the top: the party view opens this ({ kind, uri } or { query }) */
export const partyIntent = ref(null)

export async function fetchParty(http, me = '') {
  const { data } = await http.get(`/api/v1/party?me=${encodeURIComponent(me)}`)
  partyEnabled.value = !!data?.enabled
  return data
}

/** checks once whether party mode is on (for the navigation) */
export async function checkParty(http) {
  try { await fetchParty(http) } catch { partyEnabled.value = false }
  return partyEnabled.value
}

export async function searchSongs(http, q, offset = 0) {
  const { data } = await http.get(`/api/v1/party/search?q=${encodeURIComponent(q)}&offset=${offset}`)
  return data
}

export async function requestSong(http, uri) {
  const { data } = await http.post('/api/v1/party/requests', { uri }, { headers: nickHeaders() })
  return data
}

export function vote(http, id, on = true) {
  const url = `/api/v1/party/requests/${id}/vote`
  return on ? http.post(url, null, { headers: nickHeaders() }) : http.delete(url, { headers: nickHeaders() })
}

/** votes against a song; enough of them vote it out ({ downvotes, removed }) */
export async function downvote(http, id) {
  const { data } = await http.post(`/api/v1/party/requests/${id}/downvote`, null, { headers: nickHeaders() })
  return data
}

/** position of the song now, from the last reading (`now.at`) and the clock */
export function progress(now, nowMs = Date.now()) {
  if (!now || !now.track) return 0
  const len = now.track.duration_ms || 0
  let pos = now.position_ms || 0
  if (now.playing) pos += Math.max(0, nowMs - (now.at || nowMs))
  return len ? Math.min(pos, len) : pos
}

/** 185000 -> "3:05" */
export function formatTime(ms) {
  const s = Math.max(0, Math.floor((ms || 0) / 1000))
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, '0')}`
}

/** German message for a failed party request (axios error) */
export function partyErrorText(err) {
  const status = err?.response?.status
  const msg = err?.response?.data?.message
  if (msg) return msg
  if (status === 429) return 'Zu schnell, bitte kurz warten.'
  if (status === 404) return 'Den Song gibt es nicht (mehr).'
  if (!err?.response) return 'Der Server ist nicht erreichbar.'
  return 'Das hat nicht geklappt.'
}

function csvCell(v) {
  const s = String(v ?? '')
  return /[",;\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s
}

/** played songs as CSV (semicolons, opens in a German spreadsheet) */
export function historyCsv(entries) {
  const rows = [['Gespielt', 'Titel', 'Interpret', 'Album', 'Gewünscht von', 'Votes', 'Link']]
  for (const e of entries || []) rows.push([e.played_at || '', e.title, e.artist, e.album, e.requested_by, e.votes, e.link || e.uri])
  return rows.map(r => r.map(csvCell).join(';')).join('\n') + '\n'
}

/** cover for songs without an image: two colours from the title */
export function coverColors(text) {
  let h = 0
  for (const c of String(text || '')) h = (h * 31 + c.codePointAt(0)) >>> 0
  const palette = ['#FF48E4', '#0AE9D2', '#C6FF3D', '#F3ECDF', '#DC0FCB', '#1AC29A']
  return [palette[h % palette.length], palette[(h >>> 3) % palette.length]]
}

export function initials(text) {
  return String(text || '?').split(/\s+/).filter(Boolean).slice(0, 2).map(w => [...w][0]).join('').toUpperCase() || '?'
}

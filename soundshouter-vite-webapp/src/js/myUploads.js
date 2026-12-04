// "Meine Uploads": what this browser uploaded (metadata only, no audio), kept in
// localStorage. The server returned a secret token per upload; with it we ask what
// became of the upload (pending / approved / rejected).
import { ref } from 'vue'
import axios from './axios'

export const UPLOADS_KEY = 'soundshouter.uploads'
export const MAX_UPLOADS = 200

function read() {
  try {
    const v = JSON.parse(localStorage.getItem(UPLOADS_KEY))
    return Array.isArray(v) ? v.filter(u => u && typeof u.token === 'string' && typeof u.name === 'string').slice(0, MAX_UPLOADS) : []
  } catch {
    return [] // missing, broken JSON or storage blocked
  }
}
function write() {
  try { localStorage.setItem(UPLOADS_KEY, JSON.stringify(myUploads.value)) } catch { /* storage blocked */ }
}

/** newest first */
export const myUploads = ref(read())
export function reloadMyUploads() { myUploads.value = read() }

export function addUpload({ token, name, category, subcategory, duration, at = new Date().toISOString() }) {
  if (!token) return
  const entry = { token, name, category, subcategory: subcategory || null, duration, at, status: 'pending', sound_id: null }
  myUploads.value = [entry, ...myUploads.value.filter(u => u.token !== token)].slice(0, MAX_UPLOADS)
  write()
}

export function removeUpload(token) {
  myUploads.value = myUploads.value.filter(u => u.token !== token)
  write()
}

/** asks the server for the status of all remembered uploads */
export async function refreshUploads(post = axios.post, retryMs = 400) {
  const tokens = myUploads.value.map(u => u.token)
  if (!tokens.length) return false
  let data
  try {
    ({ data } = await post('/api/v1/uploads/status', { tokens }))
  } catch (e) {
    // asked a moment ago (the server allows one request per 300 ms): try once more
    if (e?.response?.status === 429 && retryMs) {
      await new Promise(r => setTimeout(r, retryMs))
      return refreshUploads(post, 0)
    }
    return false // offline: keep what we know
  }
  myUploads.value = myUploads.value.map(u => {
    const s = data && data[u.token]
    if (!s || s.status === 'unknown') return u
    return { ...u, status: s.status, sound_id: s.sound_id ?? null, name: s.name ?? u.name,
             category: s.category ?? u.category, subcategory: s.subcategory ?? u.subcategory }
  })
  write()
  return true
}

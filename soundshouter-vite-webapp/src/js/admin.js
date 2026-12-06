// Shared by the admin views: where the admin secret is kept for this browser tab, the
// header it is sent in, and admin state used everywhere (control panel, upload notices).
import { ref } from 'vue'

export const ADMIN_SECRET_KEY = 'soundshouter.adminSecret'
export const ADMIN_HEADER = 'X-Admin-Secret'

function stored() {
  try { return window.sessionStorage.getItem(ADMIN_SECRET_KEY) || '' } catch { return '' }
}

/** the admin secret of this tab ('' = not signed in); shows the admin controls */
export const adminSecret = ref(stored())

export function setAdminSecret(value) {
  adminSecret.value = value || ''
  try {
    if (value) window.sessionStorage.setItem(ADMIN_SECRET_KEY, value)
    else window.sessionStorage.removeItem(ADMIN_SECRET_KEY)
  } catch { /* not remembered */ }
}

export function adminHeaders() {
  return { [ADMIN_HEADER]: adminSecret.value }
}

/** uploads waiting for approval (live event `uploads`), null until known */
export const pendingUploads = ref(null)
/** short notice for admins: { id, text } */
export const adminNotice = ref(null)
let noticeId = 0
let noticeTimer = null

/**
 * Live event `uploads` ({ pending, new }): admins get a notice for a new upload, also
 * as a system notification when the tab is in the background and it was allowed.
 */
export function onUploadsEvent(ev, { Notify = globalThis.Notification, doc = globalThis.document, timeout = 6000 } = {}) {
  if (!ev || typeof ev.pending !== 'number') return
  pendingUploads.value = ev.pending
  if (!adminSecret.value || !ev.new) return
  const text = ev.pending === 1 ? 'Ein neuer Sound wartet auf Freigabe.' : `Neuer Sound: ${ev.pending} warten auf Freigabe.`
  adminNotice.value = { id: ++noticeId, text }
  clearTimeout(noticeTimer)
  noticeTimer = setTimeout(() => { adminNotice.value = null }, timeout)
  try {
    if (Notify && Notify.permission === 'granted' && doc && doc.hidden) {
      new Notify('Soundshouter', { body: text, tag: 'soundshouter-uploads' })
    }
  } catch { /* notifications not available */ }
}

/** asks once for system notifications (after the admin signed in) */
export function askForNotifications(Notify = globalThis.Notification) {
  try {
    if (Notify && Notify.permission === 'default') Notify.requestPermission()
  } catch { /* not available */ }
}

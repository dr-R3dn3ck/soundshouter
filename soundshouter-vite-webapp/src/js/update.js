// A tab that was opened before the server got a new build still knows the old file
// names of the lazily loaded parts (games). Loading them then fails with 404 and the
// easter egg or Kellerkind would silently not start. Vite reports that as
// "vite:preloadError": reload once to get the current build. The easter egg remembers
// that it was being opened and opens again after the reload (Kellerkind is in the URL).
export const RELOAD_KEY = 'soundshouter.reloadedForUpdate'
export const EGG_KEY = 'soundshouter.eggPending'
const WINDOW_MS = 15000

function store() { try { return window.sessionStorage } catch { return null } }

export function handlePreloadError(event, { now = Date.now(), reload = () => window.location.reload() } = {}) {
  const s = store()
  const last = Number((s && s.getItem(RELOAD_KEY)) || 0)
  if (now - last < WINDOW_MS) return false // reloaded just now and still failing: let the error show
  try { s && s.setItem(RELOAD_KEY, String(now)) } catch { /* reload anyway */ }
  if (event && event.preventDefault) event.preventDefault()
  reload()
  return true
}

export function installUpdateReload(target = window) {
  target.addEventListener('vite:preloadError', e => handlePreloadError(e))
}

export function markEggPending(now = Date.now()) { try { store().setItem(EGG_KEY, String(now)) } catch { /* ignore */ } }
export function clearEggPending() { try { store().removeItem(EGG_KEY) } catch { /* ignore */ } }
/** true if the easter egg was being opened right before a reload */
export function eggWasPending(now = Date.now()) {
  try {
    const t = Number(store().getItem(EGG_KEY) || 0)
    store().removeItem(EGG_KEY)
    return t > 0 && now - t < WINDOW_MS
  } catch { return false }
}

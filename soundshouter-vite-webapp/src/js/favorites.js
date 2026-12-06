// Favourite sounds, kept per browser in localStorage (a list of sound ids).
import { ref } from 'vue'

export const FAVORITES_KEY = 'soundshouter.favorites'

function read() {
  try {
    const value = JSON.parse(localStorage.getItem(FAVORITES_KEY))
    return Array.isArray(value) ? [...new Set(value.filter(Number.isInteger))] : []
  } catch {
    return [] // missing, broken JSON or storage blocked
  }
}

function write() {
  try {
    localStorage.setItem(FAVORITES_KEY, JSON.stringify(favorites.value))
  } catch {
    // storage blocked (private mode): favourites live until reload
  }
}

export const favorites = ref(read())

export function isFavorite(id) {
  return favorites.value.includes(id)
}

export function toggleFavorite(id) {
  favorites.value = isFavorite(id) ? favorites.value.filter(f => f !== id) : [...favorites.value, id]
  write()
}

/** Drops ids of sounds that no longer exist (call with the loaded sound ids). */
export function pruneFavorites(existingIds) {
  const existing = new Set(existingIds)
  const kept = favorites.value.filter(id => existing.has(id))
  if (kept.length !== favorites.value.length) {
    favorites.value = kept
    write()
  }
}

/** Re-reads localStorage (tests, other tabs). */
export function reloadFavorites() {
  favorites.value = read()
}

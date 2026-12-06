// Icons for user-defined category names (megalaessig style: one-colour line icons).
// Categories are free text, so the icon is picked by keyword; unknown names get a
// monogram badge instead.

// 24x24 line icons, drawn with stroke="currentColor"
export const ICONS = {
  film: 'M4 9h16v10a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1zM4 9l1-4 15-1 .5 3.5M8.5 4.6 10 8.3M13.5 4.2 15 8M8 13h8',
  game: 'M7 8h10a4 4 0 0 1 4 4v2.5a3 3 0 0 1-5.4 1.8L14.5 15h-5l-1.1 1.3A3 3 0 0 1 3 14.5V12a4 4 0 0 1 4-4zM7.5 10.5v3M6 12h3M15.5 11.5h.01M17.5 13h.01',
  music: 'M9 18V6l11-2v12M9 18a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM20 16a2.5 2.5 0 1 1-5 0 2.5 2.5 0 0 1 5 0zM9 10l11-2',
  meme: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM8 14c1 2 2.4 3 4 3s3-1 4-3zM8.5 9.5l1.5 1M15.5 9.5l-1.5 1',
  quote: 'M4 5h16v11H9l-5 4zM8.5 9.5v2.5M11 9.5v2.5M13.5 9.5v2.5M16 9.5v2.5',
  tv: 'M3 7h18v12H3zM8 3l4 4 4-4M7 22h10',
  animal: 'M8 11.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM16 11.5a2 2 0 1 0 0-4 2 2 0 0 0 0 4zM5 15.5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6zM19 15.5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6zM12 14c-2.5 0-4.5 2.6-4.5 4.4 0 1.4 1.4 1.8 2.4 1.5l2.1-.6 2.1.6c1 .3 2.4-.1 2.4-1.5 0-1.8-2-4.4-4.5-4.4z',
  sport: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM12 7.5l3.8 2.8-1.5 4.4H9.7l-1.5-4.4zM12 3v4.5M21 10.5l-5.2-.2M17.5 19.5l-3.2-4.8M6.5 19.5l3.2-4.8M3 10.5l5.2-.2',
  fail: 'M12 3l10 18H2zM12 10v5M12 18h.01',
  horn: 'M3 10v4h4l6 4V6L7 10zM16.5 8.5a5 5 0 0 1 0 7M19.5 6a8.5 8.5 0 0 1 0 12',
  misc: 'M5 12h.01M12 12h.01M19 12h.01',
}

/** The megalaessig pixel heart (7x6 grid, drawn filled). */
export const PIXEL_HEART = 'M1 0h2v1h1V0h2v1h1v2h-1v1h-1v1h-1v1h-1v-1h-1v-1h-1v-1H0V1h1z'

// keyword -> icon; matched against the lower-cased words of the category name
const KEYWORDS = [
  ['heart', ['favoriten', 'favorites', 'favourites', 'favs', 'lieblinge']],
  ['film', ['movie', 'movies', 'film', 'filme', 'kino', 'cinema']],
  ['game', ['game', 'games', 'gaming', 'spiel', 'spiele', 'zocken', 'lan']],
  ['music', ['music', 'musik', 'song', 'songs', 'lied', 'lieder']],
  ['meme', ['meme', 'memes', 'lol', 'funny', 'lustig']],
  ['quote', ['quote', 'quotes', 'zitat', 'zitate', 'spruch', 'sprüche', 'sprueche', 'sayings']],
  ['tv', ['tv', 'serie', 'serien', 'series', 'show', 'shows', 'fernsehen', 'cartoon', 'cartoons']],
  ['animal', ['tier', 'tiere', 'animal', 'animals', 'pet', 'pets']],
  ['sport', ['sport', 'sports', 'fußball', 'fussball', 'football', 'soccer']],
  ['fail', ['fail', 'fails', 'error', 'errors', 'fehler']],
  ['horn', ['sound', 'sounds', 'sfx', 'effekte', 'effects', 'alarm']],
  ['misc', ['etc', 'misc', 'sonstiges', 'diverses', 'other', 'others', 'andere', 'rest']],
]

/** Icon key for a category name, or null if no keyword matches. */
export function iconFor(name) {
  const words = String(name ?? '').toLowerCase().split(/[^\p{L}\p{N}]+/u).filter(Boolean)
  for (const [icon, keys] of KEYWORDS) {
    if (words.some(w => keys.includes(w))) return icon
  }
  return null
}

/** Up to two letters for the monogram badge: initials of two words, else the first two letters. */
export function monogram(name) {
  const words = String(name ?? '').split(/[^\p{L}\p{N}]+/u).filter(Boolean)
  if (words.length === 0) return '?'
  const letters = words.length > 1 ? words[0][0] + words[1][0] : words[0].slice(0, 2)
  return letters.toUpperCase()
}

// badge colours (malz is reserved for rewards, so it is not used here)
export const MONOGRAM_COLORS = ['magenta', 'cyan', 'paper']

/** Stable colour for a name, so a category keeps its badge colour. */
export function monogramColor(name) {
  let h = 0
  for (const ch of String(name ?? '')) h = (h * 31 + ch.codePointAt(0)) >>> 0
  return MONOGRAM_COLORS[h % MONOGRAM_COLORS.length]
}

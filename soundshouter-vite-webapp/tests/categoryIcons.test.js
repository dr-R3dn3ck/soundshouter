import { describe, it, expect } from 'vitest'
import { mount } from '@vue/test-utils'
import { iconFor, monogram, monogramColor, ICONS, MONOGRAM_COLORS } from '../src/js/categoryIcons.js'
import CategoryIcon from '../src/components/CategoryIcon.vue'

describe('category icon mapping', () => {
  it.each([
    ['Movies', 'film'], ['movies', 'film'], ['Filme', 'film'], ['Kino Klassiker', 'film'],
    ['Games', 'game'], ['Gaming', 'game'], ['Spiele', 'game'],
    ['music', 'music'], ['Musik', 'music'],
    ['memes', 'meme'], ['Sprüche', 'quote'], ['Zitate', 'quote'],
    ['TV', 'tv'], ['Serien', 'tv'], ['Tiere', 'animal'], ['Sport', 'sport'], ['Fußball', 'sport'],
    ['Fails', 'fail'], ['etc', 'misc'], ['Sonstiges', 'misc'],
  ])('%s -> %s', (name, icon) => {
    expect(iconFor(name)).toBe(icon)
    expect(ICONS[icon]).toBeTruthy()
  })

  it('matches whole words only', () => {
    expect(iconFor('Gamesdorf')).toBeNull()
    expect(iconFor('Retro-Games')).toBe('game')
  })

  it('unknown names have no icon', () => {
    expect(iconFor('Deep Rock Galactic')).toBeNull()
    expect(iconFor('')).toBeNull()
    expect(iconFor(undefined)).toBeNull()
  })
})

describe('monogram fallback', () => {
  it('uses initials of two words, else the first two letters', () => {
    expect(monogram('Deep Rock Galactic')).toBe('DR')
    expect(monogram('helldivers')).toBe('HE')
    expect(monogram('x')).toBe('X')
    expect(monogram('')).toBe('?')
  })

  it('has a stable colour that is never malz', () => {
    for (const n of ['a', 'Deep Rock', 'helldivers', 'Zocken 2', 'ä']) {
      expect(MONOGRAM_COLORS).toContain(monogramColor(n))
      expect(monogramColor(n)).toBe(monogramColor(n))
    }
    expect(MONOGRAM_COLORS).not.toContain('malz')
  })

  it('CategoryIcon renders an icon or the monogram badge', () => {
    expect(mount(CategoryIcon, { props: { name: 'Games' } }).attributes('data-icon')).toBe('game')
    const badge = mount(CategoryIcon, { props: { name: 'Deep Rock' } })
    expect(badge.attributes('data-icon')).toBe('monogram')
    expect(badge.text()).toBe('DR')
  })
})

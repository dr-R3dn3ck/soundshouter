import { describe, it, expect, beforeEach, vi } from 'vitest'
import { FAVORITES_KEY, favorites, isFavorite, toggleFavorite, pruneFavorites, reloadFavorites } from '../src/js/favorites.js'

beforeEach(() => {
  localStorage.clear()
  reloadFavorites()
})

describe('favourites in localStorage', () => {
  it('toggles and persists sound ids', () => {
    toggleFavorite(3)
    toggleFavorite(7)
    expect(favorites.value).toEqual([3, 7])
    expect(JSON.parse(localStorage.getItem(FAVORITES_KEY))).toEqual([3, 7])
    expect(isFavorite(3)).toBe(true)
    toggleFavorite(3)
    expect(favorites.value).toEqual([7])
    expect(isFavorite(3)).toBe(false)
    reloadFavorites()
    expect(favorites.value).toEqual([7])
  })

  it.each([
    ['broken JSON', '{nope'],
    ['not a list', '{"a":1}'],
    ['null', 'null'],
  ])('starts empty with %s', (_, raw) => {
    localStorage.setItem(FAVORITES_KEY, raw)
    reloadFavorites()
    expect(favorites.value).toEqual([])
  })

  it('ignores non-integer entries and duplicates', () => {
    localStorage.setItem(FAVORITES_KEY, JSON.stringify([1, '2', 1, 3.5, null, 4]))
    reloadFavorites()
    expect(favorites.value).toEqual([1, 4])
  })

  it('drops favourites of deleted sounds', () => {
    toggleFavorite(1); toggleFavorite(2); toggleFavorite(3)
    pruneFavorites([1, 3, 9])
    expect(favorites.value).toEqual([1, 3])
    expect(JSON.parse(localStorage.getItem(FAVORITES_KEY))).toEqual([1, 3])
  })

  it('keeps working when storage is blocked', () => {
    const set = vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked') })
    const get = vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('blocked') })
    reloadFavorites()
    expect(favorites.value).toEqual([])
    expect(() => toggleFavorite(5)).not.toThrow()
    expect(favorites.value).toEqual([5])
    set.mockRestore(); get.mockRestore()
  })
})

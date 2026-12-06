import { describe, it, expect, vi, beforeEach } from 'vitest'
import { handlePreloadError, markEggPending, clearEggPending, eggWasPending, RELOAD_KEY } from '../src/js/update.js'

beforeEach(() => sessionStorage.clear())

describe('outdated build in an open tab', () => {
  it('reloads once when a lazy part cannot be loaded, not in a loop', () => {
    const reload = vi.fn(), ev = { preventDefault: vi.fn() }
    expect(handlePreloadError(ev, { now: 100000, reload })).toBe(true)
    expect(reload).toHaveBeenCalledTimes(1)
    expect(ev.preventDefault).toHaveBeenCalled()
    expect(sessionStorage.getItem(RELOAD_KEY)).toBe('100000')
    // still failing right after the reload: show the error instead of reloading again
    expect(handlePreloadError({ preventDefault: vi.fn() }, { now: 105000, reload })).toBe(false)
    expect(reload).toHaveBeenCalledTimes(1)
    expect(handlePreloadError({}, { now: 200000, reload })).toBe(true)
  })

  it('remembers that the easter egg was being opened', () => {
    markEggPending(1000)
    expect(eggWasPending(5000)).toBe(true)
    expect(eggWasPending(5000)).toBe(false) // only once
    markEggPending(1000)
    expect(eggWasPending(60000)).toBe(false) // too old
    markEggPending(1000); clearEggPending()
    expect(eggWasPending(2000)).toBe(false)
  })
})

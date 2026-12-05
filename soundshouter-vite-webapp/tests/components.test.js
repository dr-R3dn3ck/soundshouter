import { describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))

import SoundElement from '../src/components/SoundElement.vue'
import SoundTable from '../src/components/SoundTable.vue'
import SideBar from '../src/components/SideBar.vue'
import SideBarElement from '../src/components/SideBarElement.vue'
import SubCatElement from '../src/components/SubCatElement.vue'
import Footer from '../src/components/Footer.vue'
import NavBar from '../src/components/NavBar.vue'

describe('SoundElement', () => {
  const props = { id: 5, name: 'vader', duration: 2.5, play_count: 7, category_id: 1 }

  it('renders name, category, duration and play count', () => {
    const w = mount(SoundElement, { props, attachTo: document.createElement('tbody') })
    const cells = w.findAll('th, td').map(c => c.text())
    expect(cells.slice(0, 4)).toEqual(['vader', '1', '2.5', '7'])
  })

  it('SHOUT button emits the sound id', async () => {
    const w = mount(SoundElement, { props })
    await w.find('.ml-shout').trigger('click')
    expect(w.emitted('emitShoutEvent')).toHaveLength(1)
    expect(w.emitted('emitShoutEvent')[0][0]).toBe(5)
  })
})

describe('SoundElement design details', () => {
  const props = { id: 5, name: 'vader', duration: 2.5, play_count: 7, category_id: 1 }

  it('shows the category name as tag when known, else the id', () => {
    expect(mount(SoundElement, { props: { ...props, category: 'Movies' } }).find('.ml-tag').text()).toBe('Movies')
    expect(mount(SoundElement, { props }).find('.ml-tag').text()).toBe('1')
  })

  it('shows short reward feedback after SHOUT: a flying megaphone, no text in the row', async () => {
    vi.useFakeTimers()
    const w = mount(SoundElement, { props })
    expect(w.find('[data-testid=shout-megaphone]').exists()).toBe(false)
    await w.find('.ml-shout').trigger('click')
    const first = w.get('[data-testid=shout-megaphone]')
    expect(first.classes()).toContain('ml-megaphone')
    expect(w.find('[role=status]').text()).toBe('Geshoutet')
    expect(w.find('[role=status]').classes()).toContain('sr-only')
    expect(w.text()).not.toContain('GESHOUTET')
    // another click starts a new megaphone
    await w.find('.ml-shout').trigger('click')
    expect(w.get('[data-testid=shout-megaphone]').element).not.toBe(first.element)
    vi.advanceTimersByTime(1000)
    await w.vm.$nextTick()
    expect(w.find('[data-testid=shout-megaphone]').exists()).toBe(false)
    expect(w.find('[role=status]').text()).toBe('')
    vi.useRealTimers()
  })
})

describe('SoundTable', () => {
  it('renders the header and the slot content', () => {
    const w = mount(SoundTable, {
      props: { barState: true },
      slots: { soundelements: '<tr class="row"><td>x</td></tr>' },
    })
    expect(w.findAll('thead th').map(t => t.text()))
      .toEqual(['Sound name', 'Category', 'Duration', 'Play Count', 'Action'])
    expect(w.find('tbody tr.row').exists()).toBe(true)
  })

  it('leaves room for the sidebar only when it is open', () => {
    expect(mount(SoundTable, { props: { barState: true } }).classes()).toContain('lg:ml-64')
    expect(mount(SoundTable, { props: { barState: false } }).classes()).toContain('lg:ml-16')
  })
})

describe('SideBar', () => {
  it('is an icon rail when collapsed', () => {
    const open = mount(SideBar, { props: { barState: true } })
    expect(open.find('aside').classes()).toContain('w-64')
    expect(open.text()).toContain('01 // KATEGORIEN')
    const rail = mount(SideBar, { props: { barState: false } })
    expect(rail.find('aside').classes()).toContain('w-16')
    expect(rail.text()).not.toContain('KATEGORIEN')
  })

  it('toggle button emits switchSideBarState and the slot is rendered', async () => {
    const w = mount(SideBar, { props: { barState: true }, slots: { element: '<li class="cat">A</li>' } })
    expect(w.find('li.cat').exists()).toBe(true)
    expect(w.find('button').attributes('aria-label')).toBe('Kategorien einklappen')
    await w.find('button').trigger('click')
    expect(w.emitted('switchSideBarState')).toHaveLength(1)
  })
})

describe('SideBarElement', () => {
  it('shows icon and name and emits its id on click', async () => {
    const w = mount(SideBarElement, { props: { id: 3, name: 'Movies' } })
    expect(w.text()).toContain('Movies')
    expect(w.find('svg').attributes('data-icon')).toBe('film')
    await w.find('button').trigger('click')
    expect(w.emitted('clickCatEvent')[0][0]).toBe(3)
  })

  it('marks the active category with aria-pressed', () => {
    const active = mount(SideBarElement, { props: { id: 3, name: 'Movies', active: true } })
    expect(active.find('button').attributes('aria-pressed')).toBe('true')
    expect(active.find('button').classes()).toContain('bg-magenta')
    const inactive = mount(SideBarElement, { props: { id: 3, name: 'Movies' } })
    expect(inactive.find('button').attributes('aria-pressed')).toBe('false')
  })

  it('compact (rail): icon only, name as aria-label and tooltip', () => {
    const w = mount(SideBarElement, { props: { id: 3, name: 'Movies', compact: true } })
    const b = w.find('button')
    expect(b.attributes('aria-label')).toBe('Movies')
    expect(b.attributes('title')).toBe('Movies')
    expect(w.find('span.sr-only').text()).toBe('Movies')
  })
})

describe('SubCatElement / Footer', () => {
  it('SubCatElement calls the injected parentFn with its id', async () => {
    const parentFn = vi.fn()
    const w = mount(SubCatElement, { props: { id: 20, subcat: 'Doom' }, global: { provide: { parentFn } } })
    expect(w.text()).toBe('Doom')
    await w.trigger('click')
    expect(parentFn).toHaveBeenCalledWith(20, expect.anything())
  })

  it('Footer renders one entry per subcategory', () => {
    const w = mount(Footer, {
      props: { subCatProps: [{ id: 1, name: 'A' }, { id: 2, name: 'B' }] },
      global: { provide: { parentFn: vi.fn() } },
    })
    expect(w.findAll('li').map(l => l.text())).toEqual(['A', 'B'])
  })
})

describe('NavBar', () => {
  it('emits the search text on input', async () => {
    const w = mount(NavBar)
    const input = w.find('input')
    await input.setValue('vad')
    expect(w.emitted('typeEvent').at(-1)).toEqual(['vad'])
  })

  it('cycles the logo every 5 seconds', async () => {
    vi.useFakeTimers()
    const w = mount(NavBar)
    const src = () => w.find('img').attributes('src')
    const first = src()
    vi.advanceTimersByTime(5000)
    await w.vm.$nextTick()
    expect(src()).not.toBe(first)
    w.unmount()
    vi.useRealTimers()
  })
})

describe('test tooling', () => {
  it('wrapper.html() pretty-prints (js-beautify with overridden glob/minimatch)', () => {
    const w = mount(SoundTable, { props: { barState: false } })
    expect(w.html()).toMatch(/<table[^>]*>\n\s+<!-- Sticky Header -->\n\s+<thead/)
  })
})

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
    await w.find('button').trigger('click')
    expect(w.emitted('emitShoutEvent')).toHaveLength(1)
    expect(w.emitted('emitShoutEvent')[0][0]).toBe(5)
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
    expect(mount(SoundTable, { props: { barState: true } }).classes()).toContain('ml-64')
    expect(mount(SoundTable, { props: { barState: false } }).classes()).not.toContain('ml-64')
  })
})

describe('SideBar', () => {
  it('shows or hides the sidebar based on barState', () => {
    const open = mount(SideBar, { props: { barState: true } })
    expect(open.find('aside').classes()).toContain('translate-x-0')
    const closed = mount(SideBar, { props: { barState: false } })
    expect(closed.find('aside').classes()).toContain('-translate-x-full')
    expect(closed.find('aside').classes()).not.toContain('translate-x-0')
  })

  it('toggle button emits switchSideBarState and the slot is rendered', async () => {
    const w = mount(SideBar, { props: { barState: true }, slots: { element: '<li class="cat">A</li>' } })
    expect(w.find('li.cat').exists()).toBe(true)
    await w.find('button').trigger('click')
    expect(w.emitted('switchSideBarState')).toHaveLength(1)
  })
})

describe('SideBarElement', () => {
  it('shows the category name and emits its id on click', async () => {
    const w = mount(SideBarElement, { props: { id: 3, name: 'Movies' } })
    expect(w.text()).toContain('Movies')
    await w.find('li').trigger('click')
    expect(w.emitted('clickCatEvent')[0][0]).toBe(3)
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

import { describe, it, expect, vi } from 'vitest'
import { mount, flushPromises } from '@vue/test-utils'

vi.mock('../src/js/axios', () => ({ default: { get: vi.fn(), post: vi.fn(), delete: vi.fn() } }))

import axios from '../src/js/axios'
import { fold, filterOptions, offersNew, categoryOptions, subcategoryOptions } from '../src/js/combo.js'
import CategoryCombo from '../src/components/CategoryCombo.vue'
import UploadView from '../src/components/UploadView.vue'

const CATS = [{ id: 1, name: 'Movies' }, { id: 2, name: 'Sprüche' }, { id: 3, name: 'Games' }]
const SUBS = [{ id: 10, name: 'StarWars', category_id: 1 }, { id: 11, name: 'Bürokratie', category_id: 2 }, { id: 12, name: 'Doom', category_id: 3 }]

describe('filter', () => {
  it('ignores case, umlauts and accents, matches parts', () => {
    expect(fold('Sprüche ÄÖÜ ß Café')).toBe('spruche aou ss cafe')
    const opts = categoryOptions(CATS)
    expect(filterOptions(opts, 'SPRUCH').map(o => o.label)).toEqual(['Sprüche'])
    expect(filterOptions(opts, 'm').map(o => o.label)).toEqual(['Movies', 'Games'])
    expect(filterOptions(opts, '').length).toBe(3)
    expect(offersNew(opts, 'movies')).toBe(false)
    expect(offersNew(opts, 'Memes')).toBe(true)
    expect(offersNew(opts, '  ')).toBe(false)
  })

  it('subcategories of the chosen category, or all as "Kategorie > Unterkategorie"', () => {
    expect(subcategoryOptions(CATS, SUBS, 'sprüche').map(o => o.label)).toEqual(['Bürokratie'])
    expect(subcategoryOptions(CATS, SUBS, 'Neu').map(o => o.label)).toEqual([])
    const all = subcategoryOptions(CATS, SUBS, '')
    expect(all.map(o => o.label)).toEqual(['Movies > StarWars', 'Sprüche > Bürokratie', 'Games > Doom'])
    expect(all[1]).toMatchObject({ value: 'Bürokratie', category: 'Sprüche' })
  })
})

describe('combobox', () => {
  function combo(value = '') {
    return mount(CategoryCombo, { props: { id: 'c', modelValue: value, options: categoryOptions(CATS) }, attachTo: document.body })
  }

  it('is an ARIA combobox: type filters, ↓/↑ move, Enter takes, Esc closes', async () => {
    const w = combo()
    const input = w.find('input')
    expect(input.attributes('role')).toBe('combobox')
    expect(input.attributes('aria-controls')).toBe('c-list')
    await input.trigger('focus')
    expect(input.attributes('aria-expanded')).toBe('true')
    await input.setValue('e') // Movies, Sprüche, Games all contain an e
    const options = () => w.findAll('[role=option]')
    expect(options().map(o => o.text())).toEqual(['Movies', 'Sprüche', 'Games', '+ Neu anlegen: e'])
    expect(options()[0].find('svg, span[data-icon]').exists()).toBe(true) // category icon
    expect(input.attributes('aria-activedescendant')).toBe('c-opt-0')
    await input.trigger('keydown', { key: 'ArrowDown' })
    await input.trigger('keydown', { key: 'ArrowDown' })
    await input.trigger('keydown', { key: 'ArrowUp' })
    expect(input.attributes('aria-activedescendant')).toBe('c-opt-1')
    expect(options()[1].attributes('aria-selected')).toBe('true')
    await input.trigger('keydown', { key: 'Enter' })
    expect(w.emitted('update:modelValue').at(-1)).toEqual(['Sprüche'])
    expect(w.emitted('select').at(-1)[0].value).toBe('Sprüche')
    expect(input.attributes('aria-expanded')).toBe('false')
    await input.trigger('keydown', { key: 'ArrowDown' })
    expect(input.attributes('aria-expanded')).toBe('true')
    await input.trigger('keydown', { key: 'Escape' })
    expect(input.attributes('aria-expanded')).toBe('false')
    w.unmount()
  })

  it('offers "+ Neu anlegen" when nothing matches and keeps the text', async () => {
    const w = combo()
    const input = w.find('input')
    await input.trigger('focus')
    await input.setValue('Memes')
    expect(w.findAll('[role=option]').map(o => o.text())).toEqual(['+ Neu anlegen: Memes'])
    await w.find('[role=option]').trigger('mousedown')
    expect(w.emitted('update:modelValue').at(-1)).toEqual(['Memes'])
    w.unmount()
  })
})

describe('upload with searchable categories', () => {
  const fakeBuffer = { duration: 1, length: 1000, sampleRate: 1000, numberOfChannels: 1, getChannelData: () => new Float32Array(1000) }
  const file = n => new File([new Uint8Array(10)], n, { type: 'audio/mpeg' })

  async function upload(files) {
    const w = mount(UploadView, { props: { categories: CATS, subcategories: SUBS, maxSeconds: 30, decode: async () => fakeBuffer }, attachTo: document.body })
    Object.defineProperty(w.find('#upload-files').element, 'files', { value: files, configurable: true })
    await w.find('#upload-files').trigger('change')
    await flushPromises()
    return w
  }

  it('subcategory search over all categories sets both; each file has its own; "für alle übernehmen"', async () => {
    axios.post.mockResolvedValue({ status: 201, data: {} })
    const w = await upload([file('a.mp3'), file('b.mp3')])
    // per file: search a subcategory without category → sets both
    const sub1 = w.find('#sub-1')
    await sub1.trigger('focus')
    await sub1.setValue('büro')
    expect(w.findAll('#sub-1-list [role=option]').map(o => o.text())).toEqual(['Sprüche > Bürokratie', '+ Neu anlegen: büro'])
    await w.find('#sub-1-list [role=option]').trigger('mousedown')
    expect(w.find('#cat-1').element.value).toBe('Sprüche')
    expect(w.find('#sub-1').element.value).toBe('Bürokratie')
    // the second file has its own choice
    await w.find('#cat-2').setValue('Games')
    expect(w.find('#cat-2').element.value).toBe('Games')
    // take the first file's choice for all
    await w.findAll('button').find(b => b.text() === 'Kategorie für alle übernehmen').trigger('click')
    expect(w.find('#cat-2').element.value).toBe('Sprüche')
    expect(w.find('#sub-2').element.value).toBe('Bürokratie')
    await w.find('form').trigger('submit')
    await flushPromises()
    expect(axios.post.mock.calls.map(c => [c[1].get('category'), c[1].get('subcategory')]))
      .toEqual([['Sprüche', 'Bürokratie'], ['Sprüche', 'Bürokratie']])
    w.unmount()
  })
})

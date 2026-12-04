import { describe, it, expect, vi } from 'vitest'
import { mount } from '@vue/test-utils'

vi.mock('flowbite', () => ({ initFlowbite: vi.fn() }))

import Footer from '../src/components/Footer.vue'
import NavBar from '../src/components/NavBar.vue'

describe('link to the source code', () => {
  it('in the footer credit line and in the phone menu, opens a new tab safely', () => {
    for (const [w, id] of [[mount(Footer, { props: { subCatProps: [] } }), 'repo-link'], [mount(NavBar), 'repo-link-mobile']]) {
      const a = w.find(`[data-testid=${id}]`)
      expect(a.attributes('href')).toBe('https://github.com/dr-R3dn3ck/soundshouter')
      expect(a.attributes('target')).toBe('_blank')
      expect(a.attributes('rel')).toBe('noopener noreferrer')
      expect(a.text()).toBe('// quellcode auf github')
    }
  })
})

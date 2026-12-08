import { afterEach, describe, expect, it } from 'vitest'
import { setLang } from './i18n'
import { createWorldSelector, worldAddress } from './worlds'
import { manifest } from './test-helpers'

afterEach(() => setLang('en'))

const worlds = [
  { id: 'tamriel', name: 'Skyrim', ru: 'Скайрим', root: '' },
  { id: 'solstheim', name: 'Solstheim', ru: 'Солстхейм', root: 'worlds/solstheim/' },
]

describe('worldAddress', () => {
  it('opens a World framed whole, or at a place in it', () => {
    expect(worldAddress('skyrim', 'solstheim')).toBe('?game=skyrim&lang=en&world=solstheim')
    expect(worldAddress('skyrim', 'solstheim', { x: 1000.4, y: -20.6, z: 7 })).toBe('?game=skyrim&lang=en&world=solstheim&x=1000&y=-21&z=7')
  })
})

describe('createWorldSelector', () => {
  it('links every World in the current language and marks the one shown', () => {
    setLang('ru')
    const selector = createWorldSelector(manifest(['skyrim'], { worlds, world: 'solstheim' }), 'skyrim')
    const links = [...selector!.querySelectorAll('a')]
    expect(links.map((link) => [link.textContent, link.getAttribute('href'), link.getAttribute('aria-current')])).toEqual([
      ['Скайрим', '?game=skyrim&lang=ru&world=tamriel', null],
      ['Солстхейм', '?game=skyrim&lang=ru&world=solstheim', 'page'],
    ])
  })

  it('is left out for a Game of one World', () => {
    expect(createWorldSelector(manifest(['morrowind']), 'morrowind')).toBeNull()
  })
})

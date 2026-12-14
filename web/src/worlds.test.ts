import { afterEach, describe, expect, it } from 'vitest'
import { setLang } from './i18n'
import { worldAddress } from './worlds'

afterEach(() => setLang('en'))

describe('worldAddress', () => {
  it('opens a World framed whole, or at a place in it', () => {
    expect(worldAddress('skyrim', 'solstheim')).toBe('?game=skyrim&lang=en&world=solstheim')
    expect(worldAddress('skyrim', 'solstheim', { x: 1000.4, y: -20.6, z: 7 })).toBe('?game=skyrim&lang=en&world=solstheim&x=1000&y=-21&z=7')
  })
})

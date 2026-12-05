import { describe, expect, it } from 'vitest'
import { hiddenTwin, initialSets, switchSet } from './sets'
import { location, pluginSet } from './test-helpers'

const morrowind = pluginSet('morrowind', { locked: true, defaultOn: true })
const bloodmoon = pluginSet('bloodmoon', { defaultOn: true })
const tr = pluginSet('tr')
const tamriel = pluginSet('tamriel', { backdropFor: ['tr'] })
const overhaul = pluginSet('overhaul', { replaces: ['morrowind', 'bloodmoon'] })
const sets = [morrowind, bloodmoon, tr, tamriel, overhaul]

describe('switching Plugin Sets', () => {
  it('shows a Replacement Set alone, and brings the locked sets back when another set is switched on', () => {
    const shown = new Set(['morrowind', 'tr'])
    switchSet(sets, shown, 'overhaul', true)
    expect([...shown]).toEqual(['overhaul'])
    switchSet(sets, shown, 'tr', true)
    expect([...shown].sort()).toEqual(['morrowind', 'tr'])
  })

  it('brings the locked sets back when a Replacement Set is switched off, and never switches them off', () => {
    const shown = new Set(['overhaul'])
    switchSet(sets, shown, 'overhaul', false)
    expect([...shown]).toEqual(['morrowind'])
    switchSet(sets, shown, 'morrowind', false)
    expect([...shown]).toEqual(['morrowind'])
  })

  it('switches a locked set on in place of a Replacement Set', () => {
    const shown = new Set(['overhaul'])
    switchSet(sets, shown, 'morrowind', true)
    expect([...shown]).toEqual(['morrowind'])
  })

  it('starts with a Replacement Set alone when the link names it, and never by default', () => {
    expect([...initialSets(sets, new Set(['tr', 'overhaul']))]).toEqual(['overhaul'])
    expect([...initialSets(sets, null)]).toEqual(['morrowind', 'bloodmoon'])
    expect([...initialSets(sets, new Set(['tr']))]).toEqual(['morrowind', 'tr'])
  })
})

describe('twins in search', () => {
  const places = [
    location('settlement', 'Balmora', 0, 0, { set: morrowind }),
    location('settlement', 'Pelagiad', 0, 0, { set: morrowind }),
    location('settlement', 'Balmora', 0, 0, { set: overhaul }),
    location('settlement', 'Odarnian', 0, 0, { set: overhaul }),
    location('region', 'Balmora', 0, 0, { set: tr }),
  ]
  const offered = (shown: string[]) => places.filter((place) => !hiddenTwin(sets, new Set(shown), places)(place)).map((place) => `${place.set.id}:${place.en}`)

  it('offers of each twin the one of the set that is on', () => {
    expect(offered(['morrowind'])).toEqual(['morrowind:Balmora', 'morrowind:Pelagiad', 'overhaul:Odarnian', 'tr:Balmora'])
    expect(offered(['overhaul'])).toEqual(['morrowind:Pelagiad', 'overhaul:Balmora', 'overhaul:Odarnian', 'tr:Balmora'])
  })
})

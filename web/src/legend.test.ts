import { afterEach, describe, expect, it, vi } from 'vitest'
import { setLang } from './i18n'
import { createLegend, type Shown } from './legend'
import { location, pluginSet } from './test-helpers'
import type { TransportData } from './transport-data'

afterEach(() => {
  document.body.replaceChildren()
  setLang('en')
})

const morrowind = pluginSet('morrowind', { name: 'Morrowind', locked: true })
const tr = pluginSet('tr', { name: 'Tamriel Rebuilt', version: '26.09.27' })
const places = [
  location('settlement', 'Pelagiad', 0, 0, { set: morrowind }),
  location('settlement', 'Balmora', 0, 0, { set: morrowind }),
  location('entrance', 'Balmora, Temple', 0, 0, { set: morrowind }),
  location('settlement', 'Old Ebonheart', 0, 0, { set: tr }),
]

function open(extra: { transport?: TransportData | null; failed?: boolean; intervention?: HTMLElement } = {}) {
  const shown: Shown = { sets: new Set(['morrowind']), kinds: { settlement: true, landmark: true, entrance: false, region: true }, regionColours: false, cellGrid: false, transport: new Set() }
  const onChange = vi.fn()
  const onPick = vi.fn()
  const legend = createLegend([morrowind, tr], places, shown, onChange, onPick, extra.transport ?? null, extra.failed ?? false, undefined, extra.intervention)
  document.body.append(legend.element)
  return { legend, shown, onChange, onPick, element: legend.element }
}
const change = (input: HTMLInputElement) => {
  input.checked = !input.checked
  input.dispatchEvent(new Event('change', { bubbles: true }))
}

describe('the legend', () => {
  it('lists the Plugin Sets, with the Base Set always on', () => {
    const { element } = open()
    const toggles = [...element.querySelectorAll<HTMLInputElement>('.legend-set > input')]
    expect(toggles.map((toggle) => [toggle.checked, toggle.disabled, toggle.title])).toEqual([
      [true, true, 'Morrowind is always shown'],
      [false, false, 'Show Tamriel Rebuilt'],
    ])
    expect(element.querySelectorAll('.legend-set > details > summary')[1].textContent).toBe('Tamriel Rebuilt 26.09.27')
  })

  it('switches a Plugin Set on and off', () => {
    const { element, shown, onChange } = open()
    const toggle = element.querySelectorAll<HTMLInputElement>('.legend-set > input')[1]
    change(toggle)
    expect(shown.sets.has('tr')).toBe(true)
    change(toggle)
    expect(shown.sets.has('tr')).toBe(false)
    expect(onChange).toHaveBeenCalledTimes(2)
  })

  it('shows a Replacement Set alone, and lets the Base Set be switched back on', () => {
    const overhaul = pluginSet('overhaul', { name: 'Overhaul', replaces: ['morrowind'] })
    const shown: Shown = { sets: new Set(['morrowind', 'tr']), kinds: { settlement: true, landmark: true, entrance: true, region: true }, regionColours: false, cellGrid: false, transport: new Set() }
    const onChange = vi.fn()
    const element = createLegend([morrowind, tr, overhaul], places, shown, onChange, vi.fn(), null, false).element
    const toggles = [...element.querySelectorAll<HTMLInputElement>('.legend-set > input')]
    change(toggles[2])
    expect([...shown.sets]).toEqual(['overhaul'])
    expect(toggles.map((toggle) => [toggle.checked, toggle.disabled])).toEqual([[false, false], [false, false], [true, false]])
    change(toggles[0])
    expect([...shown.sets]).toEqual(['morrowind'])
    expect(toggles.map((toggle) => [toggle.checked, toggle.disabled])).toEqual([[true, true], [false, false], [false, false]])
    expect(onChange).toHaveBeenCalledTimes(2)
  })

  it('fills a list of Locations, sorted, the first time it is opened, and picks from it', () => {
    const { element, onPick } = open()
    const lists = element.querySelectorAll<HTMLDetailsElement>('.legend-set details details')
    expect([...lists].map((list) => list.querySelector('summary')!.textContent)).toEqual(['Settlements (2)', 'Interior Entrances (1)', 'Settlements (1)'])
    lists[0].open = true
    lists[0].dispatchEvent(new Event('toggle'))
    lists[0].dispatchEvent(new Event('toggle'))
    expect([...lists[0].querySelectorAll('li')].map((item) => item.textContent)).toEqual(['Balmora', 'Pelagiad'])
    lists[0].querySelector('button')!.click()
    expect(onPick).toHaveBeenCalledWith(places[1])
  })

  it('switches what is drawn and syncs with changes from outside', () => {
    const { legend, element, shown, onChange } = open()
    const options = [...element.querySelectorAll<HTMLInputElement>('.legend-show input')]
    expect(options.map((input) => input.checked)).toEqual([true, false, true, false, false])
    change(options[4])
    expect([shown.cellGrid, onChange.mock.calls.length]).toEqual([true, 1])
    shown.regionColours = true
    shown.sets.add('tr')
    legend.sync()
    expect([options[3].checked, element.querySelectorAll<HTMLInputElement>('.legend-set > input')[1].checked]).toEqual([true, true])
  })

  it('offers to switch Landmarks off only where there are some', () => {
    const labels = (element: HTMLElement) => [...element.querySelectorAll('.legend-show span')].map((span) => span.textContent)
    expect(labels(open().element)).not.toContain('Landmarks')
    const shown: Shown = { sets: new Set(['morrowind']), kinds: { settlement: true, landmark: true, entrance: true, region: true }, regionColours: false, cellGrid: false, transport: new Set() }
    const withLandmarks = [...places, location('landmark', 'Bleak Falls Barrow', 0, 0, { set: morrowind })]
    const { element } = createLegend([morrowind], withLandmarks, shown, vi.fn(), vi.fn(), null, false)
    const option = [...element.querySelectorAll<HTMLLabelElement>('.legend-show label')].find((row) => row.textContent === 'Landmarks')!
    change(option.querySelector('input')!)
    expect(shown.kinds.landmark).toBe(false)
  })

  it('says the Region borders are approximate only where the pipeline guessed them', () => {
    expect(open().element.querySelector('.legend-note')).toBeNull()
    const shown: Shown = { sets: new Set(['morrowind']), kinds: { settlement: true, landmark: true, entrance: true, region: true }, regionColours: false, cellGrid: false, transport: new Set() }
    const holds = [...places, location('region', 'Whiterun Hold', 0, 0, { set: morrowind, approximate: true })]
    const { element } = createLegend([morrowind], holds, shown, vi.fn(), vi.fn(), null, false)
    expect(element.querySelector('.legend-note')?.textContent).toBe('Region borders are approximate')
  })

  it('adds the transport filters, the intervention block and a notice when transport failed', () => {
    const intervention = document.createElement('details')
    intervention.className = 'intervention-options'
    const { element } = open({ transport: { sets: new Map(), anchors: [], items: new Map() }, failed: true, intervention })
    expect([element.querySelector('.transport-options') !== null, element.querySelector('.intervention-options') === intervention]).toEqual([true, true])
    expect(element.querySelector('.transport-notice')!.textContent).toBe('Transport data could not be loaded. Retry')
    expect(open().element.querySelector('.transport-options, .transport-notice')).toBeNull()
  })
})

describe('the legend of a Game of many Worlds', () => {
  const worlds = [
    { id: 'tamriel', name: 'Skyrim', ru: 'Скайрим', root: '' },
    { id: 'solstheim', name: 'Solstheim', ru: 'Солстейм', root: 'worlds/solstheim/' },
  ]

  it('lists the Worlds as modules, the one shown ticked with its Locations, and ticking another opens it', () => {
    setLang('ru')
    const shown: Shown = { sets: new Set(['morrowind']), kinds: { settlement: true, landmark: true, entrance: true, region: true }, regionColours: false, cellGrid: false, transport: new Set() }
    const open = vi.fn()
    const { element } = createLegend([morrowind], places, shown, vi.fn(), vi.fn(), null, false, undefined, undefined, { worlds, current: 'solstheim', open })
    const rows = [...element.querySelectorAll<HTMLElement>('.legend-modules .legend-set')]
    const boxes = rows.map((row) => row.querySelector<HTMLInputElement>('input')!)
    expect(rows.map((row) => row.querySelector('summary, .legend-world')!.textContent)).toEqual(['Скайрим', 'Солстейм'])
    expect(boxes.map((box) => [box.checked, box.disabled])).toEqual([[false, false], [true, true]])
    // The Plugin Sets are not listed besides; the Locations of all of them are the World's.
    const lists = (row: HTMLElement) => [...row.querySelectorAll('details details > summary')].map((summary) => summary.textContent)
    expect(lists(rows[0])).toEqual([])
    expect(lists(rows[1])).toEqual(['Поселения (3)', 'Входы в помещения (1)'])
    change(boxes[0])
    expect(open).toHaveBeenCalledWith('tamriel')
  })
})

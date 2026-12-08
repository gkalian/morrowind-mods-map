import { t } from './i18n'
import { kindPlural, type Kind, type Location } from './locations'
import type { PluginSet } from './manifest'
import { switchSet } from './sets'
import { createTransportControls } from './transport'
import type { TransportData, TransportMode } from './transport-data'

/** What the viewer has switched on. */
export interface Shown {
  sets: Set<string>
  kinds: Record<Kind, boolean>
  regionColours: boolean
  cellGrid: boolean
  transport: Set<TransportMode>
}

export interface Legend {
  element: HTMLElement
  /** Brings the tick boxes in line with `shown` after it was changed from outside. */
  sync(): void
}

const LIST_ORDER: Kind[] = ['settlement', 'landmark', 'region', 'entrance']

function checkbox(label: string, read: () => boolean, write: (on: boolean) => void): { row: HTMLLabelElement; sync: () => void } {
  const row = document.createElement('label')
  row.className = 'check'
  const input = document.createElement('input')
  input.type = 'checkbox'
  input.checked = read()
  input.addEventListener('change', () => write(input.checked))
  const text = document.createElement('span')
  text.textContent = label
  row.append(input, text)
  return { row, sync: () => (input.checked = read()) }
}

/** A collapsed list of Locations that is filled in the first time it is opened. */
function locationList(title: string, locations: Location[], onPick: (location: Location) => void): HTMLDetailsElement {
  const details = document.createElement('details')
  const summary = document.createElement('summary')
  summary.textContent = `${title} (${locations.length})`
  details.append(summary)

  details.addEventListener('toggle', () => {
    if (!details.open || details.childElementCount > 1) return
    const list = document.createElement('ul')
    for (const location of locations) {
      const item = document.createElement('li')
      const button = document.createElement('button')
      button.type = 'button'
      button.textContent = location.name
      button.addEventListener('click', () => onPick(location))
      item.append(button)
      list.append(item)
    }
    details.append(list)
  })
  return details
}

/** The legend: Plugin Sets with their Locations, and what is drawn on the Map. */
export function createLegend(
  sets: PluginSet[],
  locations: Location[],
  shown: Shown,
  onChange: () => void,
  onPick: (location: Location) => void,
  transportData: TransportData | null,
  transportFailed: boolean,
  routePlanner?: HTMLElement,
  intervention?: HTMLElement,
  worlds?: HTMLElement | null,
): Legend {
  const element = document.createElement('div')
  element.className = 'legend'
  if (worlds) element.append(worlds)
  const syncs: (() => void)[] = []
  const modules = document.createElement('details')
  modules.className = 'legend-modules'
  modules.open = true
  const modulesSummary = document.createElement('summary')
  modulesSummary.textContent = t('legendModules')
  modules.append(modulesSummary)

  for (const set of sets) {
    const block = document.createElement('div')
    block.className = 'legend-set'

    const toggle = document.createElement('input')
    toggle.type = 'checkbox'
    // A locked set can be switched off only by a Replacement Set, and is switched back on here.
    const syncToggle = () => {
      toggle.checked = shown.sets.has(set.id)
      toggle.disabled = set.locked && toggle.checked
      toggle.title = t(toggle.disabled ? 'alwaysShown' : 'showSet', { set: set.name })
      toggle.setAttribute('aria-label', toggle.title)
    }
    syncToggle()
    toggle.addEventListener('change', () => {
      switchSet(sets, shown.sets, set.id, toggle.checked)
      syncs.forEach((sync) => sync())
      onChange()
    })
    syncs.push(syncToggle)

    const details = document.createElement('details')
    const summary = document.createElement('summary')
    summary.textContent = set.name
    summary.title = set.version ? `${set.name} ${set.version}` : set.name
    if (set.version) {
      const version = document.createElement('small')
      version.textContent = set.version
      summary.append(' ', version)
    }
    details.append(summary)

    const own = locations.filter((location) => location.set === set)
    for (const kind of LIST_ORDER) {
      const ofKind = own.filter((location) => location.kind === kind).sort((a, b) => a.name.localeCompare(b.name))
      if (ofKind.length > 0) details.append(locationList(kindPlural(kind), ofKind, onPick))
    }

    block.append(toggle, details)
    modules.append(block)
  }
  element.append(modules)

  const display = document.createElement('details')
  display.className = 'legend-display'
  const displaySummary = document.createElement('summary')
  displaySummary.textContent = t('legendDisplay')
  display.append(displaySummary)
  const show = document.createElement('div')
  show.className = 'legend-show'
  const options = [
    checkbox(t('showSettlements'), () => shown.kinds.settlement, (on) => (shown.kinds.settlement = on)),
    // Only Skyrim has Landmarks.
    ...(locations.some((location) => location.kind === 'landmark')
      ? [checkbox(t('showLandmarks'), () => shown.kinds.landmark, (on) => (shown.kinds.landmark = on))]
      : []),
    checkbox(t('showEntrances'), () => shown.kinds.entrance, (on) => (shown.kinds.entrance = on)),
    checkbox(t('showRegionNames'), () => shown.kinds.region, (on) => (shown.kinds.region = on)),
    checkbox(t('showRegionColours'), () => shown.regionColours, (on) => (shown.regionColours = on)),
    checkbox(t('showCellGrid'), () => shown.cellGrid, (on) => (shown.cellGrid = on)),
  ]
  for (const option of options) {
    option.row.addEventListener('change', onChange)
    show.append(option.row)
    syncs.push(option.sync)
  }
  // Skyrim's plugins do not draw the borders of the Holds.
  if (locations.some((location) => location.approximate)) {
    const note = document.createElement('p')
    note.className = 'legend-note'
    note.textContent = t('regionBordersApproximate')
    show.append(note)
  }
  display.append(show)
  element.append(display)
  if (transportData) element.append(createTransportControls(shown.transport, onChange, sets, transportData, routePlanner))
  if (intervention) element.append(intervention)
  if (transportFailed) {
    const error = document.createElement('p')
    error.className = 'transport-notice'
    error.setAttribute('role', 'status')
    error.textContent = t('transportLoadError')
    const retry = document.createElement('button')
    retry.type = 'button'
    retry.textContent = t('transportRetry')
    retry.addEventListener('click', () => window.location.reload())
    error.append(' ', retry)
    element.append(error)
  }

  return { element, sync: () => syncs.forEach((sync) => sync()) }
}

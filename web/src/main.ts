import L from 'leaflet'
import 'leaflet/dist/leaflet.css'
import '@fontsource-variable/montserrat'
import './style.css'
import { createFooter } from './footer'
import { chooseGame, gameAddress, GAMES, initialGame, rememberGame, storedGame } from './game'
import { applyToDocument, lang, onLangChange, setLang, t } from './i18n'
import { createIntervention, type Intervention } from './intervention'
import { LabelLayer } from './labels'
import { createLegend, type Shown } from './legend'
import { closeLegendInfoWithin } from './legend-info'
import { loadLocations, localize, placeKind, type Kind, type Location } from './locations'
import { loadManifest, type Manifest, type PluginSet } from './manifest'
import { cellGrid, regionTint } from './overlays'
import { createSearch } from './search'
import { hiddenTwin, initialSets, switchSet } from './sets'
import { updateUrl } from './url'
import { createRoutePlanner, type RoutePlanner } from './route-planner'
import { createTransportLayer, TRANSPORT_MODES } from './transport'
import { worldAddress, worldName } from './worlds'
import { loadTransport, type TransportMode } from './transport-data'

/** How far past the deepest rendered zoom the Map may be magnified. */
const EXTRA_ZOOM = 1
/** How many levels short of the deepest tiles a World opens at the arrival of a door into it. */
const ARRIVAL_ZOOM_OUT = 3

/** Room the panel takes on the left, kept clear when the Map first frames the land. */
const PANEL_WIDTH = 370

/** Where the choice to fold the panel away is remembered. */
const PANEL_STORAGE_KEY = 'panel'

function panelFolded(): boolean {
  return document.documentElement.dataset.panel === 'folded'
}

/** Zoom the Map moves to when a Location of each kind is picked from far away. */
const PICK_ZOOM: Record<Kind, number> = { region: 4, settlement: 6, landmark: 7, entrance: 8 }

// Map coordinates are in Cells: longitude is the Cell column, latitude the Cell row.
function setBounds(set: PluginSet): L.LatLngBounds {
  const [west, south, east, north] = set.bounds
  return L.latLngBounds([south, west], [north + 1, east + 1])
}

/** Zoom level at which one Cell is exactly one tile. */
const CELL_ZOOM = 8

type TerrainLayerClass = new (url: string, options: L.TileLayerOptions) => L.TileLayer

/**
 * The tiles of one Plugin Set. It asks only for tiles the set has: most of a set's bounding box
 * is sea or another set's land, and those requests would all fail. With `isCovered` given, it
 * also leaves out the tiles whose every Cell that function reports as hidden under other land.
 */
function terrainLayer(manifest: Manifest, set: PluginSet, isCovered?: (x: number, y: number) => boolean): L.TileLayer {
  // Tiles that exist at each zoom level, filled in when a level is first shown.
  const levels = new Map<number, Set<string>>()
  function tilesAt(zoom: number): Set<string> {
    let tiles = levels.get(zoom)
    if (!tiles) {
      tiles = new Set()
      const scale = 2 ** (zoom - CELL_ZOOM)
      for (let i = 0; i < set.land.length; i += 2) {
        // Rows grow southwards on screen and northwards in the game.
        tiles.add(`${Math.floor(set.land[i] * scale)},${Math.floor(-(set.land[i + 1] + 1) * scale)}`)
      }
      levels.set(zoom, tiles)
    }
    return tiles
  }

  const base = L.TileLayer.prototype as unknown as { _isValidTile(coords: L.Coords): boolean }
  const Layer = L.TileLayer.extend({
    _isValidTile(coords: L.Coords): boolean {
      if (!base._isValidTile.call(this, coords)) return false
      // Past the Cell's own zoom every tile inside a Cell with land exists.
      const scale = 2 ** Math.max(0, coords.z - CELL_ZOOM)
      const [x, y] = [Math.floor(coords.x / scale), Math.floor(coords.y / scale)]
      if (!tilesAt(Math.min(coords.z, CELL_ZOOM)).has(`${x},${y}`)) return false
      if (!isCovered) return true

      // The Cells under the tile: one from the Cell's own zoom on, a square block of them before.
      const across = 2 ** Math.max(0, CELL_ZOOM - coords.z)
      const cells = tilesAt(CELL_ZOOM)
      for (let row = y * across; row < (y + 1) * across; row++) {
        for (let column = x * across; column < (x + 1) * across; column++) {
          if (cells.has(`${column},${row}`) && !isCovered(column, -row - 1)) return true
        }
      }
      return false
    },
  }) as unknown as TerrainLayerClass

  return new Layer(`${manifest.root}${set.tiles}/{z}/{x}/{y}.webp?v=${manifest.build}`, {
    tileSize: 256,
    minNativeZoom: manifest.minZoom,
    maxNativeZoom: set.maxNativeZoom,
    maxZoom: manifest.maxNativeZoom + EXTRA_ZOOM,
    bounds: setBounds(set),
    noWrap: true,
    // Tiles of the levels passed through on the way to another zoom are not asked for.
    updateWhenZooming: false,
    // Tiles this far outside the view stay loaded, so panning back shows them at once.
    keepBuffer: 4,
    // Later Plugin Sets cover earlier ones where both define a Cell, whatever order they are switched on in.
    zIndex: manifest.sets.indexOf(set) + 1,
  })
}

/** Reads the view from the URL: position in game units and zoom. */
function viewFromUrl(manifest: Manifest): { center: L.LatLngExpression; zoom: number } | null {
  const params = new URLSearchParams(location.search)
  const [x, y, z] = ['x', 'y', 'z'].map((key) => Number.parseFloat(params.get(key) ?? ''))
  if ([x, y, z].some(Number.isNaN)) return null
  return { center: [y / manifest.cellSize, x / manifest.cellSize], zoom: z }
}

/** Reads which Plugin Sets are on from the URL; without it, each set's own default applies. */
function setsFromUrl(manifest: Manifest): Set<string> {
  const listed = new URLSearchParams(location.search).get('sets')
  return initialSets(manifest.sets, listed === null ? null : new Set(listed.split(',').filter(Boolean)))
}


/** The card of a Location; `world` is the link of an Interior Entrance into another World. */
function locationCard(place: Location, world?: { name: string; href: string }): HTMLElement {
  const card = document.createElement('div')
  card.className = 'card'

  const name = document.createElement('strong')
  name.textContent = place.name
  const kind = document.createElement('div')
  kind.textContent = `${placeKind(place)} · ${place.set.name}`
  const cell = document.createElement('div')
  cell.textContent = t('cell', { x: Math.floor(place.x), y: Math.floor(place.y) })

  const copy = document.createElement('button')
  copy.type = 'button'
  copy.textContent = t('copyLink')
  copy.addEventListener('click', async () => {
    try {
      await navigator.clipboard.writeText(location.href)
      copy.textContent = t('linkCopied')
    } catch {
      copy.textContent = t('couldNotCopy')
    }
  })

  card.append(name, kind, cell, copy)
  if (world) {
    const open = document.createElement('a')
    open.className = 'card-world'
    open.href = world.href
    open.textContent = t('openWorld', { world: world.name })
    card.append(open)
  }
  return card
}

async function start(): Promise<void> {
  applyToDocument()
  // Read first: the Map frames the land clear of the panel only while the panel is open.
  try {
    document.documentElement.dataset.panel = localStorage.getItem(PANEL_STORAGE_KEY) === 'folded' ? 'folded' : 'open'
  } catch {
    // Storage can be blocked; the panel starts open then.
  }
  const game = initialGame(location.search, storedGame()) ?? (await chooseGame())
  rememberGame(game)
  updateUrl((params) => params.set('game', game))
  const manifest = await loadManifest(game, new URLSearchParams(location.search).get('world'))
  updateUrl((params) => (manifest.world ? params.set('world', manifest.world) : params.delete('world')))
  // Transport data loads together with the Locations, not after them.
  let transportFailed = false
  const transportLoading = loadTransport(manifest).catch((error: unknown) => {
    console.error(error)
    transportFailed = true
    return null
  })
  const { all: locations, regionAreas, renamedBy, clearedBy } = await loadLocations(manifest)
  const transportData = await transportLoading
  document.documentElement.style.setProperty('--water', manifest.water)

  const map = L.map('map', {
    crs: L.CRS.Simple,
    minZoom: manifest.minZoom,
    maxZoom: manifest.maxNativeZoom + EXTRA_ZOOM,
    zoomSnap: 0.5,
    // Tiles are shown the moment they arrive.
    fadeAnimation: false,
    attributionControl: false,
  })
  map.zoomControl.setPosition('bottomleft')

  const shown: Shown = {
    sets: setsFromUrl(manifest),
    kinds: { settlement: true, landmark: true, entrance: true, region: true },
    regionColours: new URLSearchParams(location.search).has('colours'),
    cellGrid: new URLSearchParams(location.search).has('grid'),
    transport: new Set(new URLSearchParams(location.search).get('transport')?.split(',').filter((mode): mode is TransportMode => TRANSPORT_MODES.includes(mode as TransportMode)) ?? []),
  }
  let routePlanner: RoutePlanner | undefined
  let intervention: Intervention | undefined
  const transportLayer = transportData ? createTransportLayer(map, transportData, manifest, locations, (stop) => routePlanner?.pickStop(stop) || intervention?.pickPoint(stop) || false) : null

  // Cells that each Plugin Set covers completely: its own, away from the faded edge of its land.
  const alwaysShown = new Set<string>()
  for (const set of manifest.sets) {
    if (set.locked) for (let i = 0; i < set.land.length; i += 2) alwaysShown.add(`${set.land[i]},${set.land[i + 1]}`)
  }
  const solid = new Map<string, Set<string>>()
  for (const set of manifest.sets) {
    if (set.backdropFor) continue
    const own = new Set<string>()
    for (let i = 0; i < set.land.length; i += 2) own.add(`${set.land[i]},${set.land[i + 1]}`)
    const inside = new Set<string>()
    for (let i = 0; i < set.land.length; i += 2) {
      const [x, y] = [set.land[i], set.land[i + 1]]
      let surrounded = true
      for (let dy = -1; dy <= 1 && surrounded; dy++) {
        for (let dx = -1; dx <= 1; dx++) {
          const key = `${x + dx},${y + dy}`
          if (!own.has(key) && !alwaysShown.has(key)) surrounded = false
        }
      }
      if (surrounded) inside.add(`${x},${y}`)
    }
    solid.set(set.id, inside)
  }
  /** Whether a Cell lies wholly under the land of a Plugin Set that is on: a Backdrop Set is not seen there. */
  function isCovered(x: number, y: number): boolean {
    for (const id of shown.sets) if (solid.get(id)?.has(`${x},${y}`)) return true
    return false
  }

  const terrain = new Map(
    manifest.sets.map((set) => [set.id, terrainLayer(manifest, set, set.backdropFor ? isCovered : undefined)]),
  )
  /** The Plugin Sets that were on when the Backdrop Sets were last drawn. */
  let drawnOver = [...shown.sets].sort().join(',')
  const grid = cellGrid(manifest.maxNativeZoom + EXTRA_ZOOM)
  let tint: L.GridLayer | null = null
  /** Cells whose name a shown Plugin Set has changed, with the id of that set. */
  let renamed = new Map<string, string>()
  /** Cells where a shown Plugin Set has deleted or moved doors, with the ids of those sets. */
  let cleared = new Map<string, string[]>()

  function isShown(place: Location): boolean {
    if (!shown.sets.has(place.set.id) || !shown.kinds[place.kind]) return false
    if (place.kind === 'entrance') {
      // An Interior Entrance gives way where another Plugin Set has taken its doors away.
      const by = cleared.get(`${Math.floor(place.x)},${Math.floor(place.y)}`)
      return !by?.some((id) => id !== place.set.id)
    }
    if (place.kind !== 'settlement') return true
    // A Settlement gives way where a later Plugin Set has renamed its Cells.
    return !place.cells?.some(([x, y]) => (renamed.get(`${x},${y}`) ?? place.set.id) !== place.set.id)
  }

  /** Brings the Map in line with what is switched on. */
  function apply(): void {
    for (const set of manifest.sets) {
      const layer = terrain.get(set.id)!
      // A Backdrop Set comes and goes with the sets it lies under.
      const on = set.backdropFor ? set.backdropFor.some((id) => shown.sets.has(id)) : shown.sets.has(set.id)
      if (on) layer.addTo(map)
      else layer.remove()
    }
    // Which tiles a Backdrop Set needs depends on the land above it.
    const over = [...shown.sets].sort().join(',')
    if (over !== drawnOver) {
      drawnOver = over
      for (const set of manifest.sets) {
        const layer = terrain.get(set.id)!
        // Taken off and put back rather than redrawn: Leaflet's redraw goes wrong between whole zoom levels.
        if (set.backdropFor && map.hasLayer(layer)) layer.remove().addTo(map)
      }
    }

    renamed = new Map()
    for (const [id, cells] of renamedBy) {
      if (shown.sets.has(id)) for (const [x, y] of cells) renamed.set(`${x},${y}`, id)
    }
    cleared = new Map()
    for (const [id, cells] of clearedBy) {
      if (!shown.sets.has(id)) continue
      for (const [x, y] of cells) {
        const key = `${x},${y}`
        cleared.set(key, [...(cleared.get(key) ?? []), id])
      }
    }

    tint?.remove()
    tint = null
    if (shown.regionColours) {
      tint = regionTint(regionAreas.filter((area) => shown.sets.has(area.set.id)), manifest.maxNativeZoom + EXTRA_ZOOM)
      tint.addTo(map)
    }

    if (shown.cellGrid) grid.addTo(map)
    else grid.remove()

    labels?.refresh()
    transportLayer?.update(shown.sets, shown.transport)
    intervention?.update()
  }

  function onLegendChange(): void {
    apply()
    routePlanner?.refresh()
    const optional = manifest.sets.filter((set) => !set.locked && shown.sets.has(set.id)).map((set) => set.id)
    updateUrl((params) => {
      params.set('sets', optional.join(','))
      for (const [key, on] of [['colours', shown.regionColours], ['grid', shown.cellGrid]] as const) {
        if (on) params.set(key, '1')
        else params.delete(key)
      }
      if (shown.transport.size) params.set('transport', [...shown.transport].join(','))
      else params.delete('transport')
    })
  }

  /** Frames the land of the given Plugin Sets, clear of the panel. */
  function frame(sets: PluginSet[]): void {
    const bounds = L.latLngBounds([])
    for (const set of sets) bounds.extend(setBounds(set))
    map.fitBounds(bounds, { paddingTopLeft: [panelFolded() ? 0 : Math.min(PANEL_WIDTH, map.getSize().x / 4), 0] })
  }

  const view = viewFromUrl(manifest)
  if (view) {
    map.setView(view.center, view.zoom)
  } else {
    frame([manifest.sets.find((set) => set.locked && shown.sets.has(set.id)) ?? manifest.sets.find((set) => shown.sets.has(set.id)) ?? manifest.sets[0]])
  }
  // The middle mouse button brings everything that is switched on back into view.
  map.getContainer().addEventListener('mousedown', (event) => {
    if (event.button !== 1) return
    // Otherwise the browser starts its own scrolling mode.
    event.preventDefault()
    frame(manifest.sets.filter((set) => shown.sets.has(set.id)))
  })
  map.on('moveend', () => {
    const center = map.getCenter()
    updateUrl((params) => {
      params.set('x', Math.round(center.lng * manifest.cellSize).toString())
      params.set('y', Math.round(center.lat * manifest.cellSize).toString())
      params.set('z', map.getZoom().toString())
    })
  })

  /** The card of a Location, with the link of an Interior Entrance into another World the Map shows. */
  function cardOf(place: Location): HTMLElement {
    const to = place.to
    const target = to && manifest.worlds?.find((world) => world.id === to.world)
    if (!to || !target) return locationCard(place)
    // Opened close enough to see the surroundings of the arrival.
    const view = { x: to.x * manifest.cellSize, y: to.y * manifest.cellSize, z: manifest.maxNativeZoom - ARRIVAL_ZOOM_OUT }
    return locationCard(place, { name: worldName(target), href: worldAddress(game, target.id, view) })
  }

  let selected: Location | null = null
  let popup: L.Popup | null = null

  function select(place: Location, move: boolean): void {
    // A Location found in a Plugin Set that is off switches that set on.
    if (!shown.sets.has(place.set.id)) {
      switchSet(manifest.sets, shown.sets, place.set.id, true)
      legend.sync()
      onLegendChange()
    }

    const card = L.popup({ offset: [0, -6], autoPan: !move }).setLatLng([place.y, place.x]).setContent(cardOf(place))
    card.on('remove', () => {
      if (selected !== place) return
      selected = null
      labels?.select(null)
      updateUrl((params) => params.delete('loc'))
    })
    // Opening the new card closes the previous one, so the selection changes only afterwards.
    card.openOn(map)
    popup = card
    selected = place
    intervention?.select(place)
    labels?.select(place)
    updateUrl((params) => params.set('loc', place.id))
    if (move) map.flyTo([place.y, place.x], Math.max(map.getZoom(), PICK_ZOOM[place.kind]))
  }

  let labels: LabelLayer | undefined
  apply()
  labels = new LabelLayer(map, locations, isShown, (place) => {
    if (!routePlanner?.pickLocation(place) && !intervention?.pickLocation(place)) select(place, false)
  })

  if (transportLayer && transportData) {
    routePlanner = createRoutePlanner(map, locations, () => transportLayer.routingNetwork(), () => shown.sets, () => shown.transport, (active) => transportLayer.setRouteFocus(active), () => intervention?.cancelPicking())
    intervention = createIntervention(map, transportData, manifest, locations, () => shown.sets, () => routePlanner?.cancelPicking())
  }
  const makeLegend = () => {
    return createLegend(
      manifest.sets.filter((set) => !set.backdropFor),
      locations,
      shown,
      onLegendChange,
      (place) => select(place, true),
      transportData,
      transportFailed,
      routePlanner?.element,
      intervention?.element,
      manifest.worlds && manifest.world
        ? { worlds: manifest.worlds, current: manifest.world, open: (id: string) => location.assign(worldAddress(game, id)) }
        : undefined,
    )
  }
  let legend = makeLegend()

  const panel = document.createElement('div')
  panel.className = 'panel'
  panel.id = 'panel'
  // A tab on the panel's right edge folds the whole panel away to the left edge of the page.
  const fold = document.createElement('button')
  fold.type = 'button'
  fold.className = 'panel-fold'
  fold.setAttribute('aria-controls', panel.id)
  const chevron = document.createElement('span')
  chevron.className = 'panel-fold__chevron'
  chevron.setAttribute('aria-hidden', 'true')
  fold.append(chevron)
  function setFolded(folded: boolean): void {
    document.documentElement.dataset.panel = folded ? 'folded' : 'open'
    fold.setAttribute('aria-expanded', String(!folded))
    // Folded away, the panel keeps its controls out of the tab order.
    panel.inert = folded
    const label = t(folded ? 'showPanel' : 'hidePanel')
    fold.title = label
    fold.setAttribute('aria-label', label)
  }
  fold.addEventListener('click', () => {
    const folded = !panelFolded()
    setFolded(folded)
    try {
      localStorage.setItem(PANEL_STORAGE_KEY, folded ? 'folded' : 'open')
    } catch {
      // Remembering the choice is only a convenience.
    }
  })
  const top = document.createElement('div')
  top.className = 'panel-top'
  // Another Game is another page: its Map shares nothing with this one.
  const switcher = document.createElement('button')
  switcher.type = 'button'
  switcher.className = 'icon-btn game-switch'
  const gameName = GAMES.find((candidate) => candidate.id === game)?.name ?? game
  switcher.textContent = `${gameName} ▾`
  switcher.addEventListener('click', async () => {
    const next = await chooseGame(game)
    if (next === game) return
    rememberGame(next)
    location.assign(gameAddress(next))
  })
  const language = document.createElement('button')
  language.type = 'button'
  language.className = 'icon-btn language'
  language.addEventListener('click', () => setLang(lang() === 'ru' ? 'en' : 'ru'))
  const menu = document.createElement('button')
  menu.type = 'button'
  menu.className = 'icon-btn menu'
  menu.textContent = '☰'
  menu.setAttribute('aria-expanded', 'true')
  menu.addEventListener('click', () => {
    const hidden = legend.element.toggleAttribute('hidden')
    menu.setAttribute('aria-expanded', String(!hidden))
  })
  function labelButtons(): void {
    switcher.title = t('switchGame')
    switcher.setAttribute('aria-label', `${t('switchGame')}: ${gameName}`)
    language.textContent = lang().toUpperCase()
    language.title = t('language')
    language.setAttribute('aria-label', t('language'))
    menu.title = t('legend')
    menu.setAttribute('aria-label', t('legend'))
    setFolded(panelFolded())
  }
  labelButtons()
  top.append(createSearch(locations, (place) => select(place, true), hiddenTwin(manifest.sets, shown.sets, locations)), switcher, language, menu)
  panel.append(top, legend.element)
  document.body.append(panel, fold, createFooter(manifest))

  onLangChange(() => {
    closeLegendInfoWithin(legend.element)
    localize(locations)
    localize(regionAreas)
    labelButtons()
    routePlanner?.localize()
    intervention?.localize()
    const transportOpen = legend.element.querySelector<HTMLDetailsElement>('.transport-options')?.open
    const filtersOpen = legend.element.querySelector<HTMLDetailsElement>('.transport-filters')?.open
    const modulesOpen = legend.element.querySelector<HTMLDetailsElement>('.legend-modules')?.open
    const displayOpen = legend.element.querySelector<HTMLDetailsElement>('.legend-display')?.open
    // The legend is built anew in the other language and keeps whether it was folded away.
    const next = makeLegend()
    next.element.hidden = legend.element.hidden
    const transport = next.element.querySelector<HTMLDetailsElement>('.transport-options')
    const filters = next.element.querySelector<HTMLDetailsElement>('.transport-filters')
    const modules = next.element.querySelector<HTMLDetailsElement>('.legend-modules')
    const display = next.element.querySelector<HTMLDetailsElement>('.legend-display')
    if (transport && transportOpen !== undefined) transport.open = transportOpen
    if (filters && filtersOpen !== undefined) filters.open = filtersOpen
    if (modules && modulesOpen !== undefined) modules.open = modulesOpen
    if (display && displayOpen !== undefined) display.open = displayOpen
    legend.element.replaceWith(next.element)
    legend = next
    labels?.refresh()
    transportLayer?.refresh()
    if (selected && popup?.isOpen()) popup.setContent(cardOf(selected))
    updateUrl((params) => params.set('lang', lang()))
  })

  const linked = new URLSearchParams(location.search).get('loc')
  const place = linked ? locations.find((candidate) => candidate.id === linked) : undefined
  if (place) select(place, view === null)

  const cursor = document.getElementById('cursor')!
  map.on('mousemove', (event: L.LeafletMouseEvent) => {
    const { lat, lng } = event.latlng
    cursor.textContent = t('cell', { x: Math.floor(lng), y: Math.floor(lat) })
  })
  map.on('mouseout', () => {
    cursor.textContent = ''
  })
}

start().catch((error: unknown) => {
  document.body.textContent = error instanceof Error ? error.message : String(error)
})

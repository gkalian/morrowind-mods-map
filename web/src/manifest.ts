import { gameRoot, type GameId } from './game'

/** What the pipeline writes to `data/<game>/manifest.json`, with the folder it was read from. */
export interface Manifest {
  /** Folder of the Game's data, relative to the page; set by the site, not the pipeline. */
  root: string
  /** Changes with every build of the map data. */
  build: number
  /** Side of a Cell in game units. */
  cellSize: number
  minZoom: number
  maxNativeZoom: number
  water: string
  transport?: string | null
  sets: PluginSet[]
  /** For a Game of many Worlds: every World the Map can show, the first World first. */
  worlds?: World[]
  /** For a Game of many Worlds: the id of the World this manifest is of; set by the site. */
  world?: string
}

/** A World of a Game, as the World selector lists it. */
export interface World {
  id: string
  name: string
  ru?: string
  /** Folder of its data, relative to the Game's folder: empty for the first World. */
  root: string
}

export interface PluginSet {
  id: string
  name: string
  /** Release of the mod, when it has one. */
  version?: string
  defaultOn: boolean
  locked: boolean
  /**
   * Set on a Backdrop Set: the Plugin Sets it lies under. It is shown while any of them is on,
   * has no Locations and is not listed in the legend.
   */
  backdropFor?: string[]
  /**
   * Set on a Replacement Set: the Plugin Sets it is drawn and read together with. It is shown
   * alone, in place of every other set, the locked ones included.
   */
  replaces?: string[]
  /** Tile folder, relative to the Game's folder. */
  tiles: string
  /** Deepest zoom level this set has tiles for. */
  maxNativeZoom: number
  /** Locations file, relative to the Game's folder. */
  locations?: string
  cells: number
  /** Cell grid extent, inclusive: west, south, east, north. */
  bounds: [number, number, number, number]
  /** The Cells this set has tiles for, as x, y, x, y, ... */
  land: number[]
}

async function fetchManifest(root: string): Promise<Omit<Manifest, 'root'>> {
  // The manifest names the build the tiles belong to, so it alone is never taken from the cache.
  const response = await fetch(`${root}manifest.json`, { cache: 'no-cache' })
  if (!response.ok) {
    throw new Error(`Could not load the map data (${response.status}). Run the pipeline first.`)
  }
  return (await response.json()) as Omit<Manifest, 'root'>
}

/**
 * Loads the manifest of a Game, or of the World `world` of it. The Game's manifest is that of
 * its first World and lists the others; a World it does not list is the first one.
 */
export async function loadManifest(game: GameId, world: string | null = null): Promise<Manifest> {
  const root = gameRoot(game)
  // The file is the pipeline's own output; the site adds only where it came from and which World it is.
  const first = await fetchManifest(root)
  const wanted = first.worlds?.find((candidate) => candidate.id === world) ?? first.worlds?.[0]
  if (!wanted?.root) return { ...first, root, ...(wanted && { world: wanted.id }) }
  const own = await fetchManifest(`${root}${wanted.root}`)
  return { ...own, root: `${root}${wanted.root}`, worlds: first.worlds, world: wanted.id }
}

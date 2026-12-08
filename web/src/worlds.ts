import type { GameId } from './game'
import { lang, t } from './i18n'
import type { Manifest, World } from './manifest'

/** The name of a World in the current language. */
export function worldName(world: World): string {
  return (lang() === 'ru' && world.ru) || world.name
}

/** A place in a World to open it at: position in game units and zoom, as in the address. */
export interface View {
  x: number
  y: number
  z: number
}

/** The address that opens a World of a Game, at `view` or else framed whole, in the current language. */
export function worldAddress(game: GameId, world: string, view?: View): string {
  const params = new URLSearchParams({ game, lang: lang(), world })
  if (view) {
    params.set('x', Math.round(view.x).toString())
    params.set('y', Math.round(view.y).toString())
    params.set('z', view.z.toString())
  }
  return `?${params}`
}

/**
 * The World selector of the legend: a link to each World of the Game, the one shown marked.
 * None for a Game of one World.
 */
export function createWorldSelector(manifest: Manifest, game: GameId): HTMLElement | null {
  const worlds = manifest.worlds ?? []
  if (worlds.length < 2) return null
  const details = document.createElement('details')
  details.className = 'legend-worlds'
  details.open = true
  const summary = document.createElement('summary')
  summary.textContent = t('legendWorlds')
  const list = document.createElement('nav')
  list.className = 'world-list'
  list.setAttribute('aria-label', t('legendWorlds'))
  for (const world of worlds) {
    const link = document.createElement('a')
    link.href = worldAddress(game, world.id)
    link.textContent = worldName(world)
    if (world.id === manifest.world) link.setAttribute('aria-current', 'page')
    list.append(link)
  }
  details.append(summary, list)
  return details
}

import type { GameId } from './game'
import { lang } from './i18n'
import type { World } from './manifest'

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

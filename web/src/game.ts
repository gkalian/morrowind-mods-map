import { lang, t } from './i18n'

export type GameId = 'morrowind' | 'skyrim'

export interface Game {
  id: GameId
  name: string
  /** Whether the site has the Game's data yet; until then its card is shown but cannot be picked. */
  ready: boolean
}

export const GAMES: Game[] = [
  { id: 'morrowind', name: 'Morrowind', ready: true },
  { id: 'skyrim', name: 'Skyrim', ready: false },
]

/** Where the Game chosen last time is remembered. */
const STORAGE_KEY = 'game'

/** Query keys that links made before the site had more than one Game carry: such a link is Morrowind's. */
const MORROWIND_KEYS = ['x', 'y', 'z', 'sets', 'loc', 'colours', 'grid', 'transport']

function readyGame(id: string | null): GameId | null {
  return GAMES.find((game) => game.ready && game.id === id)?.id ?? null
}

/** The folder of a Game's data, relative to the page. */
export function gameRoot(id: GameId): string {
  return `data/${id}/`
}

/**
 * The Game the page opens with: the one in the link, then Morrowind for an older link to a place
 * on its map, then the one chosen last time. Null means the visitor has to choose.
 */
export function initialGame(search: string, stored: string | null): GameId | null {
  const params = new URLSearchParams(search)
  const linked = readyGame(params.get('game'))
  if (linked) return linked
  if (!params.has('game') && MORROWIND_KEYS.some((key) => params.has(key))) return 'morrowind'
  return readyGame(stored)
}

/** The Game chosen last time in this browser, if storage can be read. */
export function storedGame(): string | null {
  try {
    return localStorage.getItem(STORAGE_KEY)
  } catch {
    // Storage can be blocked; the visitor chooses every time then.
    return null
  }
}

export function rememberGame(id: GameId): void {
  try {
    localStorage.setItem(STORAGE_KEY, id)
  } catch {
    // Remembering the choice is only a convenience.
  }
}

/** The address that opens a Game from its start, in the current language. */
export function gameAddress(id: GameId): string {
  return `?${new URLSearchParams({ game: id, lang: lang() })}`
}

/**
 * Shows the start screen with a card for every Game and resolves with the one picked. With
 * `current` given, the screen can be closed again, which resolves with `current`.
 */
export function chooseGame(current: GameId | null = null): Promise<GameId> {
  return new Promise((resolve) => {
    const screen = document.createElement('div')
    screen.className = 'start'
    screen.setAttribute('role', 'dialog')
    screen.setAttribute('aria-modal', 'true')
    screen.setAttribute('aria-labelledby', 'start-title')

    const title = document.createElement('h1')
    title.id = 'start-title'
    title.textContent = t('chooseGame')

    function close(id: GameId): void {
      document.removeEventListener('keydown', onKey)
      screen.remove()
      resolve(id)
    }
    function onKey(event: KeyboardEvent): void {
      if (event.key === 'Escape' && current) close(current)
    }

    const cards = document.createElement('div')
    cards.className = 'start__games'
    for (const game of GAMES) {
      const card = document.createElement('button')
      card.type = 'button'
      card.className = 'game-card'
      card.disabled = !game.ready
      if (game.id === current) card.setAttribute('aria-current', 'true')
      const picture = document.createElement('span')
      picture.className = 'game-card__picture'
      if (game.ready) {
        const image = document.createElement('img')
        image.src = `${gameRoot(game.id)}thumbnail.webp`
        image.alt = ''
        // Without its picture the card keeps the plain background.
        image.addEventListener('error', () => image.remove())
        picture.append(image)
      }
      const name = document.createElement('span')
      name.className = 'game-card__name'
      name.textContent = game.name
      card.append(picture, name)
      if (!game.ready) {
        const soon = document.createElement('span')
        soon.className = 'game-card__soon'
        soon.textContent = t('gameSoon')
        card.append(soon)
      }
      card.addEventListener('click', () => close(game.id))
      cards.append(card)
    }

    screen.append(title, cards)
    if (current) {
      const back = document.createElement('button')
      back.type = 'button'
      back.className = 'icon-btn start__close'
      back.textContent = '×'
      back.title = t('close')
      back.setAttribute('aria-label', t('close'))
      back.addEventListener('click', () => close(current))
      screen.append(back)
    }
    document.addEventListener('keydown', onKey)
    document.body.append(screen)
    screen.querySelector<HTMLButtonElement>('.game-card:not(:disabled)')?.focus()
  })
}

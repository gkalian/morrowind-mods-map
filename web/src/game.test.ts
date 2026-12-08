import { afterEach, describe, expect, it } from 'vitest'
import { gameAddress, initialGame, rememberGame, storedGame } from './game'

afterEach(() => localStorage.clear())

describe('initialGame', () => {
  it('takes the Game from the link first, then the one chosen last time', () => {
    expect(initialGame('?game=morrowind', null)).toBe('morrowind')
    expect(initialGame('?lang=ru', 'morrowind')).toBe('morrowind')
    expect(initialGame('', null), 'the visitor chooses').toBeNull()
  })

  it('opens Morrowind for a link made before there was a choice', () => {
    for (const search of ['?x=1&y=2&z=3', '?sets=tr', '?loc=morrowind:s:0,0:Balmora', '?transport=land', '?grid=1']) {
      expect(initialGame(search, null), search).toBe('morrowind')
    }
  })

  it('opens Skyrim from the link or from the last choice', () => {
    expect(initialGame('?game=skyrim', null)).toBe('skyrim')
    expect(initialGame('', 'skyrim')).toBe('skyrim')
  })

  it('passes over a Game that is not there', () => {
    expect(initialGame('?game=oblivion', 'morrowind')).toBe('morrowind')
    expect(initialGame('', 'oblivion')).toBeNull()
  })
})

describe('the remembered Game', () => {
  it('is kept in the browser', () => {
    expect(storedGame()).toBeNull()
    rememberGame('morrowind')
    expect(storedGame()).toBe('morrowind')
  })

  it('opens from the start, in the current language', () => {
    expect(gameAddress('skyrim')).toMatch(/^\?game=skyrim&lang=(en|ru)$/)
  })
})

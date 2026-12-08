import { afterEach, describe, expect, it, vi } from 'vitest'
import { loadManifest } from './manifest'
import { fakeFetch, manifest } from './test-helpers'

afterEach(() => vi.unstubAllGlobals())

describe('loadManifest', () => {
  it('always asks the server, as it names the build of the tiles', async () => {
    const { root: _root, ...written } = manifest(['morrowind'])
    const fetch = vi.fn(fakeFetch({ 'data/skyrim/manifest.json': written }))
    vi.stubGlobal('fetch', fetch)
    const loaded = await loadManifest('skyrim')
    expect([loaded.sets[0].id, loaded.root]).toEqual(['morrowind', 'data/skyrim/'])
    expect(fetch).toHaveBeenCalledWith('data/skyrim/manifest.json', { cache: 'no-cache' })
  })

  it('loads a World from its own folder, keeping the list of Worlds of the Game', async () => {
    const worlds = [
      { id: 'tamriel', name: 'Skyrim', root: '' },
      { id: 'solstheim', name: 'Solstheim', ru: 'Солстхейм', root: 'worlds/solstheim/' },
    ]
    const { root: _first, ...main } = manifest(['skyrim'], { worlds })
    const { root: _own, ...own } = manifest(['solstheim'])
    vi.stubGlobal('fetch', fakeFetch({ 'data/skyrim/manifest.json': main, 'data/skyrim/worlds/solstheim/manifest.json': own }))
    const loaded = await loadManifest('skyrim', 'solstheim')
    expect([loaded.sets[0].id, loaded.root, loaded.world, loaded.worlds]).toEqual(['solstheim', 'data/skyrim/worlds/solstheim/', 'solstheim', worlds])
    const first = await loadManifest('skyrim', 'no-such-world')
    expect([first.sets[0].id, first.root, first.world]).toEqual(['skyrim', 'data/skyrim/', 'tamriel'])
  })

  it('names no World for a Game of one', async () => {
    const { root: _root, ...written } = manifest(['morrowind'])
    vi.stubGlobal('fetch', fakeFetch({ 'data/morrowind/manifest.json': written }))
    expect((await loadManifest('morrowind', 'solstheim')).world).toBeUndefined()
  })

  it('tells to run the pipeline when there is no map data', async () => {
    vi.stubGlobal('fetch', fakeFetch({}))
    await expect(loadManifest('morrowind')).rejects.toThrow('Could not load the map data (404). Run the pipeline first.')
  })
})

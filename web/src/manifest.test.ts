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

  it('tells to run the pipeline when there is no map data', async () => {
    vi.stubGlobal('fetch', fakeFetch({}))
    await expect(loadManifest('morrowind')).rejects.toThrow('Could not load the map data (404). Run the pipeline first.')
  })
})

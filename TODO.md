# TODO

## Skyrim (ADR 0005)

- [x] Start screen with Game cards (thumbnail from the Base Set's tiles), Game selector in the panel header, `?game=` and `localStorage` (`game`); old links with Morrowind parameters open Morrowind.
- [ ] Skyrim's card is marked "Coming soon" (`ready: false` in `web/src/game.ts`): set it to `true` once its data is built.
- [x] Data in `data/<game>/` (`--game`, default `morrowind`); `plugin-sets.toml` → `games/morrowind.toml`.
- [x] Local data rebuilt into `web/public/data/morrowind/`.
- [x] Tile caching follows the new path `/data/<game>/tiles/` in `web/vite.config.ts` (`cacheTiles`) and `deploy/nginx.conf`.
- [ ] Move the Morrowind data on the server to `data/morrowind/` with the first release.
- [ ] Look at the panel header with the "Morrowind ▾" button on a narrow screen: the search field gets less room.
- [x] `tes5` crate in the workspace: plugins (compressed records, LAND), BSA v104/v105, SSE models, DDS, strings files; `flate2`, `lz4_flex`, `bcdec_rs`; tests on made-up data. Checked on the real `Skyrim.esm` and archives: every LAND and REFR, all SSE models of `Meshes0` but one Legendary Edition mesh from Creation Club, 3000 textures.
- [ ] Models of Legendary Edition (Bethesda version 83) that some mods still ship: `tes5::nif` refuses them; read them too if mods turn out to need it.
- [ ] `--game skyrim`: Terrain of Tamriel at 512 px per Cell with the Overlay Worlds from `overlay` in `games/skyrim.toml`.
- [ ] Locations: map markers (Settlement/Landmark, type table in `skyrim.toml`), icons from `map.swf` as SVG via the `swf` crate, Interior Entrances, doors into other Worlds.
- [ ] Holds as Regions with approximate tint; legend note that borders are approximate.
- [ ] English and Russian names from the strings files in `Skyrim - Interface.bsa`.
- [ ] Hide transport, route planner and Intervention Markers on the Skyrim Map.

## Later

- [ ] World selector in the legend: Solstheim, Blackreach, Sovngarde, Forgotten Vale, Soul Cairn and others; a door into another World switches to it.
- [ ] Skyrim mods: Legacy of Orsinium (three Worlds of its own), Beyond Skyrim: Bruma (the user will provide the archive; check whether its World lies on Tamriel's grid).
- [ ] Skyrim transport: carriages, boats.

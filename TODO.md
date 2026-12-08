# TODO

## Skyrim (ADR 0005)

- [x] Start screen with Game cards (thumbnail from the Base Set's tiles), Game selector in the panel header, `?game=` and `localStorage` (`game`); old links with Morrowind parameters open Morrowind.
- [x] Skyrim's card is ready to pick (`ready: true` in `web/src/game.ts`).
- [x] Data in `data/<game>/` (`--game`, default `morrowind`); `plugin-sets.toml` → `games/morrowind.toml`.
- [x] Local data rebuilt into `web/public/data/morrowind/`.
- [x] Tile caching follows the new path `/data/<game>/tiles/` in `web/vite.config.ts` (`cacheTiles`) and `deploy/nginx.conf`.
- [ ] Move the Morrowind data on the server to `data/morrowind/` with the first release.
- [ ] Look at the panel header with the "Morrowind ▾" button on a narrow screen: the search field gets less room.
- [x] `tes5` crate in the workspace: plugins (compressed records, LAND), BSA v104/v105, SSE models, DDS, strings files; `flate2`, `lz4_flex`, `bcdec_rs`; tests on made-up data. Checked on the real `Skyrim.esm` and archives: every LAND and REFR, all SSE models of `Meshes0` but one Legendary Edition mesh from Creation Club, 3000 textures.
- [ ] Models of Legendary Edition (Bethesda version 83) that some mods still ship: `tes5::nif` refuses them; read them too if mods turn out to need it.
- [x] `--game skyrim`: Terrain of Tamriel at 512 px per Cell with the Overlay Worlds from `overlay` in `games/skyrim.toml`; the data folder under `[games]` in `paths.local.toml`.
- [ ] Skyrim Terrain: grass is not drawn, so quarters without a base texture show the game's default `dirt02.dds` as dark squares where the game hides them under grass; maybe tint them from the grass of the landscape texture (LTEX `GNAM`).
- [ ] Skyrim Terrain looks darker than the game: check vertex colours and shading against a screenshot; `TEXTURE_REPEATS` in `skyrim.rs` is also a guess.
- [ ] Skyrim Plugin Sets beyond the Base Set: Backdrop and Replacement Sets are refused for `tes5`.
- [x] Locations: map markers as Settlements and Landmarks (`[markers]` in `skyrim.toml`), icons from `map.swf` as SVG via the `swf` crate, Interior Entrances, doors into other Worlds. Markers and doors that start disabled, or that are enabled with a reference that starts disabled (civil war camps, quest entrances), are left out; doors into the placeholder interiors in `ignored_interiors` too.
- [ ] Landmarks: name the marker type (cave, fort, ruin…) in the tooltip and in search, as `CONTEXT.md` says; needs English and Russian names for about 60 types.
- [ ] An enable parent is followed one step only: a parent that is itself enabled with another is taken as its own flag says.
- [ ] An Interior Entrance with the name of a Landmark next to it (Pelagia Farm) repeats that name on the Map; maybe leave such entrances out.
- [ ] Skyrim Locations that a later Plugin Set removes (`renamed`, `cleared`) are not worked out yet: only the Base Set exists.
- [ ] Solstheim and the Dawnguard Worlds have markers too: they wait for the World selector (Later).
- [x] Holds as Regions with approximate tint (each dry Cell goes to the Hold of the nearest Cell with a location, or location centre, whose chain reaches a Hold); the name stands at the capital marker (`capitals` in `skyrim.toml`); the legend says the borders are approximate.
- [ ] Hold tint leaves small islands of one Hold inside another, where a single Cell names a location of a neighbouring Hold; the Cells beyond Skyrim's border (Cyrodiil, Morrowind, High Rock) go to the nearest Hold too. Maybe smooth the areas or cut them at the border mountains.
- [ ] Hold colours are a fixed palette in `skyrim/locations.rs`, given in the order of editor IDs; a mod that adds a Hold shifts them.
- [x] English and Russian names from the strings files in `Skyrim - Interface.bsa`; a name only the Russian strings have is the English one too.
- [x] Hide transport, route planner and Intervention Markers on the Skyrim Map: its manifest has `transport: null`.

## Later

- [ ] World selector in the legend: Solstheim, Blackreach, Sovngarde, Forgotten Vale, Soul Cairn and others; a door into another World switches to it.
- [ ] Skyrim mods: Legacy of Orsinium (three Worlds of its own), Beyond Skyrim: Bruma (the user will provide the archive; check whether its World lies on Tamriel's grid).
- [ ] Skyrim transport: carriages, boats.

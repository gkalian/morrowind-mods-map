# TODO

## Skyrim (ADR 0005)

- [x] Start screen with Game cards (thumbnail from the Base Set's tiles), Game selector in the panel header, `?game=` and `localStorage` (`game`); old links with Morrowind parameters open Morrowind.
- [x] Skyrim's card is ready to pick (`ready: true` in `web/src/game.ts`).
- [x] Data in `data/<game>/` (`--game`, default `morrowind`); `plugin-sets.toml` → `games/morrowind.toml`.
- [x] Local data rebuilt into `web/public/data/morrowind/`.
- [x] Tile caching follows the new path `/data/<game>/tiles/` in `web/vite.config.ts` (`cacheTiles`) and `deploy/nginx.conf`.
- [ ] Move the Morrowind data on the server to `data/morrowind/` with the first release (the user does it).
- [x] On a screen narrower than 420px the search field takes a row of its own above the Game, language and menu buttons.
- [x] `tes5` crate in the workspace: plugins (compressed records, LAND), BSA v104/v105, SSE models, DDS, strings files; `flate2`, `lz4_flex`, `bcdec_rs`; tests on made-up data. Checked on the real `Skyrim.esm` and archives: every LAND and REFR, all SSE models of `Meshes0` but one Legendary Edition mesh from Creation Club, 3000 textures.
- [ ] Models of Legendary Edition (Bethesda version 83) that some mods still ship: `tes5::nif` refuses them; read them too if mods turn out to need it.
- [x] `--game skyrim`: Terrain of Tamriel at 512 px per Cell with the Overlay Worlds from `overlay` in `games/skyrim.toml`; the data folder under `[games]` in `paths.local.toml`.
- [ ] Skyrim Terrain: grass is not drawn, so quarters without a base texture show the game's default `dirt02.dds` as dark squares where the game hides them under grass; maybe tint them from the grass of the landscape texture (LTEX `GNAM`).
- [ ] Skyrim Terrain looks darker and greener than the game: the user's screenshots of Whiterun Hold show the tundra warm and light (ochre grass, beige ground). Check vertex colours and shading against them; `TEXTURE_REPEATS` in `skyrim.rs` is also a guess.
- [ ] Skyrim Plugin Sets beyond the Base Set: Backdrop and Replacement Sets are refused for `tes5`; waits for the first Skyrim mods (Later).
- [x] Locations: map markers as Settlements and Landmarks (`[markers]` in `skyrim.toml`), icons from `map.swf` as SVG via the `swf` crate, Interior Entrances, doors into other Worlds. Markers and doors that start disabled, or that are enabled with a reference that starts disabled (civil war camps, quest entrances), are left out; doors into the placeholder interiors in `ignored_interiors` too.
- [x] Landmarks: the type is the marker's symbol in `map.swf` (`type` in the locations file); the Map names it in the card, tooltip, search and route planner from `type.<symbol>` strings in English and Russian. The game names no types, so the names are ours; `landmark` itself has none and shows the kind.
- [x] Enable parents are followed along the whole chain (XESP of every reference, interiors included).
- [x] An Interior Entrance within one Cell of a map marker with the same name (Pelagia Farm) is left out.
- [ ] Skyrim Locations that a later Plugin Set removes (`renamed`, `cleared`) are not worked out yet: only the Base Set exists.
- [x] Solstheim and the Dawnguard Worlds have markers too: drawn on their own Maps through the World selector.
- [x] Holds as Regions with approximate tint (each inland Cell goes to the Hold of the nearest Cell with a location, or location centre, whose chain reaches a Hold); the name stands at the capital marker (`capitals` in `skyrim.toml`); the legend says the borders are approximate.
- [x] Hold tint: lakes closed in by land are tinted too (only the sea reaching the World's edge is not); a piece of a Hold cut off from its largest part and touching other Holds goes to the Hold it touches most (Purewater Run's Cell names a Reach location amid Falkreath).
- [x] The Hold tint stops at the area of the region `BorderRegionSkyrim` (`[holds] border` in `skyrim.toml`): Cyrodiil, Morrowind and High Rock are not tinted.
- [x] Hold colours come from `[holds.colours]` in `skyrim.toml` by editor ID; a Hold not listed gets a palette colour picked by its editor ID alone, so a new Hold shifts no other.
- [x] English and Russian names from the strings files in `Skyrim - Interface.bsa`; a name only the Russian strings have is the English one too.
- [x] Hide transport, route planner and Intervention Markers on the Skyrim Map: its manifest has `transport: null`.

## Later

- [x] World selector in the legend: Solstheim (DLC2SolstheimWorld), Apocrypha, Blackreach, Sovngarde, Forgotten Vale, Soul Cairn (`[[worlds]]` in `skyrim.toml`, data in `data/skyrim/worlds/<id>/`, `?world=`); no dungeon Worlds. An Interior Entrance into one of them has a link in its card to where its door brings the player.
- [ ] Doors into the other Worlds stand mostly in interiors (Blackreach from Alftand, Mzinchaleft, Raldbthar; Sovngarde from Skuldafn): only 4 exterior doors of Tamriel lead into them. Linking those interiors would need the interior's own Entrance, followed back to the exterior.
- [ ] Blackreach (and other cave Worlds) is drawn from above, so the cave's ceiling models hide its floor: leave out the roof models (by bounds above the land, or by a list in `skyrim.toml`).
- [ ] Solstheim has LAND in 34 383 Cells, almost all open sea (x -64..127, y -64..127): the render takes 7 minutes and the first view frames mostly water. Frame the World by its markers or by land above water level, and leave out Cells that are only sea.
- [ ] Skyrim mods: Legacy of Orsinium (three Worlds of its own), Beyond Skyrim: Bruma (the user will provide the archive; check whether its World lies on Tamriel's grid).
- [ ] Skyrim transport: carriages, boats.

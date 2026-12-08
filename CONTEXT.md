# Elderscrolls Morrowind Mods Map

An interactive web map of the Morrowind and Skyrim game worlds and their large landmass mods, generated from the games' own plugin files.

## Language

### World

**Game**:
One of the games the site shows, Morrowind or Skyrim Special Edition, with its own Plugin Sets, Maps and data. The viewer picks it on the start screen or with the selector in the panel header, and the choice is remembered.
_Avoid_: Edition, version, site

**World**:
A worldspace of a Game: a cell grid of its own, such as Tamriel, Solstheim or Blackreach in Skyrim. Morrowind and its landmass mods have a single World. Two Worlds may use the same Cell coordinates for unrelated places.
_Avoid_: Worldspace (in prose), map, level

**Overlay World**:
A World that stands where its parent World would show it, such as the city of Whiterun inside Tamriel, and is therefore drawn into its parent's Map. Which Worlds overlay their parent is set in the Game's configuration, because the plugins do not tell it.
_Avoid_: Child world, city world, sub-world

**Map**:
The view of one World with every Overlay World drawn into it. For Morrowind it is the single shared view of every landmass, laid out on the one cell grid that Morrowind and its landmass mods all use.
_Avoid_: World (a World is the game's grid, the Map is our picture of it)

**Cell**:
One square of the exterior grid, addressed by integer grid coordinates.
_Avoid_: Tile (a Tile is an image, not a piece of the game world)

**Terrain**:
The textured top-down picture of the land and of what stands on it: the landscape with its textures, vertex colour and relief shading, the models placed in the exterior (buildings, rocks, trees), and water over both.
_Avoid_: Base map, background, imagery

**Plugin Set**:
A group of plugin files that the viewer switches on or off as one unit in the legend, such as Tamriel Rebuilt. A Plugin Set brings both its Terrain and its Locations; where it is off, the Map shows open water.
_Avoid_: Mod, addon, world, layer

**Base Set**:
The Plugin Set of the Game itself, which is always on and cannot be switched off: Morrowind with Tribunal, or Skyrim with Update and its three DLC.
_Avoid_: Vanilla, MTB (Bloodmoon is its own Plugin Set and can be switched off)

**Backdrop Set**:
A Plugin Set that only fills in Terrain where other sets have none, such as the old landmass of the whole continent. It has no Locations and no switch of its own: it is shown while any of the Plugin Sets it lies under is on, and always beneath every other set.
_Avoid_: Background, base map, filler

**Replacement Set**:
A Plugin Set that remakes the game it is built on, such as Chaos Heart. It is drawn and read as one world together with the Plugin Sets it replaces, and is shown alone: switching it on switches every other set off, the Base Set included, and switching any other set on switches it off again.
_Avoid_: Total conversion, overhaul set, exclusive set

### Locations

**Location**:
A named place shown on the Map and found by search, whether or not its Plugin Set is currently on. A Location belongs to the Plugin Set that added it or last changed it.
_Avoid_: Marker, POI, place

**Settlement**:
A Location that is a town or village: in Morrowind a named exterior Cell, in Skyrim a map marker of the city, town or settlement type.
_Avoid_: City, town

**Landmark**:
A Skyrim Location that is a map marker of any other type, such as a cave, fort or ruin. Its type is shown with the game's own map icon and named in its tooltip and in search.
_Avoid_: Marker, POI, dungeon

**Interior Entrance**:
A Location that marks where an interior is entered from the exterior, named after that interior. Doors of one interior that stand close together are a single Interior Entrance. The interior itself is never drawn. A door into another World that is not an Overlay World, such as Blackreach, is an Interior Entrance named after that World; a door into an Overlay World, such as a city gate, is none.
_Avoid_: Door, dungeon, interior

**Region**:
A Location that is a named area of the exterior spanning many Cells. It is shown by its name when the Map is zoomed far out, and as a colour tint over its Cells when the viewer switches that tint on in the legend.
In Skyrim the Regions are the Holds; the plugins do not draw their borders, so their tint is approximate.
_Avoid_: Zone, area, biome

### Transport

**Carrier**:
A character or creature that takes the player to other places for money: it has travel destinations in its plugin, or offers transport in a configured dialogue topic. Its transport mode comes from its class, set in `games/morrowind.toml`.
_Avoid_: Provider, NPC, service

**Route**:
One way from a Stop to another by one Carrier or Gate. A Route has a direction; the way back is a Route of its own, and the Map shows it only where the plugins have one.
_Avoid_: Connection, link, path

**Stop**:
A point on the Map where Routes begin or end. A Carrier inside an interior has its Stop where the doors of that interior lead out; the guild guides of one hall share one Stop.
_Avoid_: Station, node

**Gate**:
An activator that moves the player while the player carries a certain item, such as a propylon and its index.
_Avoid_: Portal, teleport

**Anchor**:
The one point on the Map that stands for a place made only of interiors, such as Mournhold; its Stops are approximate.
_Avoid_: Fake location, placeholder

**Intervention Marker**:
The point that Almsivi or Divine Intervention takes the player to, as the plugins place it in the exterior.
_Avoid_: Temple marker, shrine

The legend calls Plugin Sets "map modules" ("модули карты"); in code and documents they stay Plugin Sets.

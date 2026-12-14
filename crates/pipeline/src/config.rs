use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Deserialize;

/// The Game the pipeline builds when none is named.
pub const DEFAULT_GAME: &str = "morrowind";

/// The config file of a Game: its Plugin Sets and transport rules, `games/<game>.toml` under the root.
pub fn game_file(root: &Path, game: &str) -> PathBuf {
    root.join("games").join(format!("{game}.toml"))
}

/// Contents of a Game's config file, `games/<game>.toml`.
#[derive(Debug, Deserialize)]
pub struct SetsFile {
    /// Which game's files the plugins are: `tes3`, the default, for Morrowind, `tes5` for Skyrim.
    #[serde(default)]
    pub format: Format,
    /// For a Game of many Worlds: the editor ID of the World the Map shows.
    pub world: Option<String>,
    /// Editor IDs of the Overlay Worlds, drawn into the tiles of `world` where they stand.
    #[serde(default)]
    pub overlay: Vec<String>,
    /// The other Worlds the Map can switch to, in the order the legend lists them.
    #[serde(default)]
    pub worlds: Vec<WorldConfig>,
    pub cell_pixels: u32,
    pub min_zoom: u8,
    pub water: [u8; 3],
    #[serde(rename = "set")]
    pub sets: Vec<PluginSet>,
    #[serde(default)]
    pub transport: TransportConfig,
    #[serde(default)]
    pub markers: MarkersConfig,
    #[serde(default)]
    pub holds: HoldsConfig,
}

/// A World the Map can switch to besides `world`: a `[[worlds]]` table.
#[derive(Debug, Deserialize)]
pub struct WorldConfig {
    /// Its id on the site, in links and in the name of its data folder under `worlds/`.
    pub id: String,
    /// Its editor ID in the plugins.
    pub world: String,
    /// Whether only the Cells within the bounds of its navmeshes are drawn: the land beyond is
    /// there to be seen from afar, such as the coasts of Skyrim and Vvardenfell from Solstheim.
    #[serde(default)]
    pub navmesh_bounds: bool,
}

/// How the Holds of a `tes5` Game are drawn: the `[holds]` table.
#[derive(Debug, Default, Deserialize)]
pub struct HoldsConfig {
    /// The editor ID of the region whose area is the border of the land the Holds share: past
    /// it the Map tints no Hold.
    pub border: Option<String>,
    /// Colours of the Holds by the editor IDs of their locations. A Hold not listed gets one
    /// from a fixed set, picked by its editor ID.
    #[serde(default)]
    pub colours: std::collections::BTreeMap<String, [u8; 3]>,
}

/// How the map markers of a `tes5` Game become Locations: the `[markers]` table.
#[derive(Debug, Default, Deserialize)]
pub struct MarkersConfig {
    /// The marker types, by the number a marker's `TNAM` holds, that are Settlements; the
    /// markers of every other type are Landmarks.
    #[serde(default)]
    pub settlements: Vec<u16>,
    /// English names of interiors that only the game's makers use, such as the placeholders
    /// Creation Club content replaces: doors into them are no Interior Entrances.
    #[serde(default)]
    pub ignored_interiors: Vec<String>,
    /// The marker types of the hold capitals: a Hold's name stands at its capital.
    #[serde(default)]
    pub capitals: Vec<u16>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Tes3,
    Tes5,
}

impl Format {
    /// Side of a Cell in game units.
    pub fn cell_size(self) -> u32 {
        match self {
            Self::Tes3 => 8192,
            Self::Tes5 => 4096,
        }
    }
}

/// Kinds of transport the Map tells apart.
pub const TRANSPORT_MODES: [&str; 6] = ["land", "water", "air", "guild", "magic", "propylon"];

/// What the transport data needs and the plugins do not say: the `[transport]` table.
/// Keys are matched without regard to case.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransportConfig {
    /// Transport mode of a carrier by its class id.
    #[serde(default)]
    pub classes: BTreeMap<String, String>,
    /// Transport mode of a carrier by its own id, where its class does not tell.
    #[serde(default)]
    pub actors: BTreeMap<String, String>,
    /// Transport mode of an activator that moves the player only while the player carries an
    /// item, by the id of that item; a trailing `*` matches any ending.
    #[serde(default)]
    pub gates: BTreeMap<String, String>,
    /// Dialogue topics whose answers move the player as a transport service, with their mode.
    #[serde(default)]
    pub topics: BTreeMap<String, String>,
    /// Doors that a carrier of the same mode standing in the same interior opens as its service,
    /// by the id of the door; a trailing `*` matches any ending.
    #[serde(default)]
    pub portals: BTreeMap<String, String>,
    /// Places that exist only as interiors, shown at one point on the Map.
    #[serde(default, rename = "anchor")]
    pub anchors: Vec<Anchor>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Anchor {
    /// The interior Cells of the place: every Cell whose name starts with this.
    pub cells: String,
    /// Where the place is shown, in Cells, east and north.
    pub position: [f32; 2],
}

impl TransportConfig {
    fn validate(&self) -> Result<()> {
        let tables = [("classes", &self.classes), ("actors", &self.actors), ("gates", &self.gates), ("topics", &self.topics), ("portals", &self.portals)];
        for (table, entries) in tables {
            for (key, mode) in entries {
                if !TRANSPORT_MODES.contains(&mode.as_str()) {
                    bail!("transport.{table}: {key} has the mode {mode}, expected one of {}", TRANSPORT_MODES.join(", "));
                }
            }
        }
        for anchor in &self.anchors {
            if anchor.cells.trim().is_empty() {
                bail!("transport.anchor: cells must name the interior Cells of a place");
            }
        }
        Ok(())
    }

    fn lookup<'a>(table: &'a BTreeMap<String, String>, key: &str) -> Option<&'a str> {
        table.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_, mode)| mode.as_str())
    }

    /// The mode of a carrier: its own entry first, then its class.
    pub fn carrier_mode(&self, id: &str, class: &str) -> Option<&str> {
        Self::lookup(&self.actors, id).or_else(|| Self::lookup(&self.classes, class))
    }

    pub fn topic_mode(&self, topic: &str) -> Option<&str> {
        Self::lookup(&self.topics, topic)
    }

    pub fn gate_mode(&self, item: &str) -> Option<&str> {
        Self::matching(&self.gates, item)
    }

    pub fn portal_mode(&self, door: &str) -> Option<&str> {
        Self::matching(&self.portals, door)
    }

    fn matching<'a>(table: &'a BTreeMap<String, String>, item: &str) -> Option<&'a str> {
        let item = item.to_ascii_lowercase();
        table.iter().find_map(|(pattern, mode)| {
            let pattern = pattern.to_ascii_lowercase();
            let matched = match pattern.strip_suffix('*') {
                Some(prefix) => item.starts_with(prefix),
                None => item == pattern,
            };
            matched.then_some(mode.as_str())
        })
    }
}

#[derive(Debug, Deserialize)]
pub struct PluginSet {
    pub id: String,
    pub name: String,
    /// Release of the mod, shown in the legend.
    pub version: Option<String>,
    pub plugins: Vec<String>,
    #[serde(default)]
    pub archives: Vec<String>,
    #[serde(default)]
    pub default_on: bool,
    #[serde(default)]
    pub locked: bool,
    /// Ids of the Plugin Sets this one is a Backdrop Set for; empty for an ordinary set.
    #[serde(default)]
    pub backdrop_for: Vec<String>,
    /// Pixels per Cell for this set alone, when it differs from the rest.
    pub cell_pixels: Option<u32>,
    /// Exterior Cells that this set names by mistake, as `[x, y]`: they give no Settlement.
    #[serde(default)]
    pub ignore_cell_names: Vec<(i32, i32)>,
    /// Ids of the Plugin Sets this one is a Replacement Set for: it is built on their plugins,
    /// is drawn and read as one world with them, and is shown instead of every other set.
    #[serde(default)]
    pub replaces: Vec<String>,
    /// Language of the texts in the set's own plugins: `en`, the default, or `ru`.
    pub language: Option<String>,
}

impl PluginSet {
    pub fn is_backdrop(&self) -> bool {
        !self.backdrop_for.is_empty()
    }

    pub fn is_replacement(&self) -> bool {
        !self.replaces.is_empty()
    }

    /// Whether the names in the set's own plugins are in Russian.
    pub fn is_russian(&self) -> bool {
        self.language.as_deref() == Some("ru")
    }
}

/// Contents of `paths.local.toml`.
#[derive(Debug, Deserialize)]
pub struct LocalPaths {
    /// Morrowind's data files.
    pub game_data_files: PathBuf,
    /// The data folder of each other Game, by the name of its config: `skyrim = '...'`.
    #[serde(default)]
    pub games: BTreeMap<String, PathBuf>,
    #[serde(default)]
    pub mod_data_files: BTreeMap<String, PathBuf>,
    /// Folders of the Russian releases of the game and the mods, for the Russian names of the Locations.
    #[serde(default)]
    pub russian_data_files: Vec<PathBuf>,
}

impl SetsFile {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("parsing {}", path.display()))
    }

    fn parse(text: &str) -> Result<Self> {
        let file: Self = toml::from_str(text)?;
        file.transport.validate()?;
        if file.format == Format::Tes5 {
            if file.world.is_none() {
                bail!("a tes5 Game needs world, the editor ID of the World the Map shows");
            }
            if let Some(set) = file.sets.iter().find(|set| set.is_backdrop() || set.is_replacement()) {
                bail!("{}: backdrop and replacement sets are not supported for tes5 yet", set.id);
            }
        }
        if !matches!(file.cell_pixels, 256 | 512 | 1024 | 2048) {
            bail!("cell_pixels must be 256, 512, 1024 or 2048, got {}", file.cell_pixels);
        }
        for set in &file.sets {
            if let Some(pixels) = set.cell_pixels {
                if !matches!(pixels, 128 | 256 | 512 | 1024 | 2048) || pixels > file.cell_pixels {
                    bail!("cell_pixels of {} must be 128, 256, 512, 1024 or 2048 and at most {}", set.id, file.cell_pixels);
                }
            }
            for id in &set.backdrop_for {
                if !file.sets.iter().any(|other| &other.id == id && !other.is_backdrop() && !other.is_replacement()) {
                    bail!("{} is a backdrop for {id}, which is not a Plugin Set of its own", set.id);
                }
            }
            if !matches!(set.language.as_deref(), None | Some("en" | "ru")) {
                bail!("language of {} must be en or ru", set.id);
            }
            if set.is_replacement() && (set.is_backdrop() || set.locked) {
                bail!("{} replaces other sets, so it can be neither a backdrop nor locked", set.id);
            }
            for id in &set.replaces {
                if !file.sets.iter().any(|other| &other.id == id && other.id != set.id && !other.is_backdrop() && !other.is_replacement()) {
                    bail!("{} replaces {id}, which is not an ordinary Plugin Set", set.id);
                }
            }
        }
        Ok(file)
    }

    /// The plugins a set is drawn and read from, in load order: for a Replacement Set, those of
    /// the sets it replaces first, then its own.
    pub fn plugins_of(&self, set: &PluginSet) -> Vec<String> {
        let replaced = self.sets.iter().filter(|other| set.replaces.contains(&other.id));
        replaced.flat_map(|other| other.plugins.iter().cloned()).chain(set.plugins.iter().cloned()).collect()
    }

    /// The archives a Replacement Set is drawn with: those of the sets it replaces, then its own.
    pub fn archives_of(&self, set: &PluginSet) -> Vec<String> {
        let replaced = self.sets.iter().filter(|other| set.replaces.contains(&other.id));
        let mut archives: Vec<String> = Vec::new();
        for archive in replaced.flat_map(|other| &other.archives).chain(&set.archives) {
            if !archives.iter().any(|known| known.eq_ignore_ascii_case(archive)) {
                archives.push(archive.clone());
            }
        }
        archives
    }

    /// Zoom level at which one tile pixel is one rendered pixel.
    pub fn max_zoom(&self) -> u8 {
        self.cell_pixels.ilog2() as u8
    }

    pub fn cell_pixels_of(&self, set: &PluginSet) -> u32 {
        set.cell_pixels.unwrap_or(self.cell_pixels)
    }
}

impl LocalPaths {
    pub fn load(path: &Path) -> Result<Self> {
        let text = fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))
    }

    /// The data folder of a Game other than Morrowind.
    pub fn game_dir(&self, game: &str) -> Result<PathBuf> {
        match self.games.get(game) {
            Some(dir) => Ok(dir.clone()),
            None => bail!("paths.local.toml has no data folder for {game}: add it under [games] as {game} = '...'"),
        }
    }

    /// Data directories in lookup order: the game first, then each mod.
    pub fn data_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = vec![self.game_data_files.clone()];
        dirs.extend(self.mod_data_files.values().cloned());
        dirs
    }
}

/// Finds a plugin or archive by file name in the data directories, also where the case of its
/// name differs on disk: plugins name their masters in any case, and Linux tells case apart.
pub fn find_file(dirs: &[PathBuf], name: &str) -> Result<PathBuf> {
    for dir in dirs {
        let path = dir.join(name);
        if path.is_file() {
            return Ok(path);
        }
    }
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else { continue };
        let mut matches: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_file() && path.file_name().is_some_and(|file| file.to_string_lossy().eq_ignore_ascii_case(name)))
            .collect();
        matches.sort();
        if matches.len() > 1 {
            bail!("More than one file matches {name} in {}", dir.display());
        }
        if let Some(path) = matches.pop() {
            return Ok(path);
        }
    }
    bail!("{name} was not found in any data directory")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(text: &str) -> TransportConfig {
        toml::from_str(text).unwrap()
    }

    #[test]
    fn finds_carrier_modes_by_actor_before_class() {
        let config = config("classes = { Shipmaster = \"water\" }
actors = { \"Blatta Hateria\" = \"water\", skipper = \"air\" }");
        assert_eq!(config.carrier_mode("someone", "shipmaster"), Some("water"));
        assert_eq!(config.carrier_mode("SKIPPER", "shipmaster"), Some("air"));
        assert_eq!(config.carrier_mode("blatta hateria", "pauper"), Some("water"));
        assert_eq!(config.carrier_mode("someone", "pauper"), None);
    }

    #[test]
    fn matches_gate_items_by_prefix_and_reads_anchors() {
        let config = config("gates = { \"index_*\" = \"propylon\", key_exact = \"magic\" }
[[anchor]]
cells = \"Mournhold\"
position = [23.5, -27.5]");
        assert_eq!(config.gate_mode("Index_Andra"), Some("propylon"));
        assert_eq!(config.gate_mode("key_exact"), Some("magic"));
        assert_eq!(config.gate_mode("key_exact_2"), None);
        assert_eq!(config.anchors[0].cells, "Mournhold");
        assert_eq!(config.anchors[0].position, [23.5, -27.5]);
    }

    #[test]
    fn rejects_unknown_modes() {
        assert!(config("classes = { shipmaster = \"boat\" }").validate().is_err());
    }

    /// The file the build reads, so that a mistake in it shows on a pull request, not hours into a build.
    #[test]
    fn the_morrowind_file_of_the_repository_is_valid() {
        let sets = SetsFile::load(&game_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), DEFAULT_GAME)).unwrap();
        assert_eq!(sets.sets.iter().filter(|set| set.locked).count(), 1, "one Base Set");
        assert!(!sets.transport.classes.is_empty());
        assert_eq!(sets.format, Format::Tes3);
    }

    #[test]
    fn the_skyrim_file_of_the_repository_is_valid() {
        let sets = SetsFile::load(&game_file(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), "skyrim")).unwrap();
        assert_eq!(sets.format, Format::Tes5);
        assert_eq!(sets.format.cell_size(), 4096);
        assert_eq!(sets.world.as_deref(), Some("Tamriel"));
        assert!(sets.overlay.iter().any(|world| world == "MarkarthWorld"));
        assert_eq!(sets.sets.iter().filter(|set| set.locked).count(), 1, "one Base Set");
    }

    #[test]
    fn a_tes5_game_names_its_world_and_has_only_ordinary_sets() {
        let tes5 = |lines: &str| SetsFile::parse(&format!("format = \"tes5\"\n{lines}{TWO_SETS}"));
        assert!(tes5("").is_err(), "no world");
        assert!(tes5("world = \"Tamriel\"\n").is_ok());
        assert!(tes5("world = \"Tamriel\"\n").is_ok_and(|file| file.overlay.is_empty()));
        assert!(SetsFile::parse(&format!("format = \"tes5\"\nworld = \"Tamriel\"\n{TWO_SETS}replaces = [\"base\"]\n")).is_err());
        assert!(SetsFile::parse(&format!("format = \"tes4\"\n{TWO_SETS}")).is_err());
    }

    #[test]
    fn finds_the_data_folder_of_another_game() {
        let paths: LocalPaths = toml::from_str("game_data_files = 'mw'\n[games]\nskyrim = 'sk'").unwrap();
        assert_eq!(paths.game_dir("skyrim").unwrap(), PathBuf::from("sk"));
        assert!(paths.game_dir("oblivion").is_err());
    }

    const TWO_SETS: &str = r#"
cell_pixels = 256
min_zoom = 2
water = [0, 0, 0]

[[set]]
id = "base"
name = "Base"
plugins = ["Base.esm", "Expansion.esm"]
archives = ["Base.bsa"]
locked = true

[[set]]
id = "more"
name = "More"
plugins = ["More.esm"]
archives = ["base.bsa", "More.bsa"]

[[set]]
id = "overhaul"
name = "Overhaul"
plugins = ["Overhaul.esm"]
"#;

    fn with_overhaul(lines: &str) -> Result<SetsFile> {
        SetsFile::parse(&format!("{TWO_SETS}{lines}\n"))
    }

    #[test]
    fn a_replacement_set_is_built_on_the_plugins_and_archives_of_the_sets_it_replaces() {
        let file = with_overhaul("archives = [\"Overhaul.bsa\"]\nreplaces = [\"base\", \"more\"]\nlanguage = \"ru\"").unwrap();
        let overhaul = &file.sets[2];
        assert!(overhaul.is_replacement() && overhaul.is_russian() && !file.sets[0].is_russian());
        assert_eq!(file.plugins_of(overhaul), ["Base.esm", "Expansion.esm", "More.esm", "Overhaul.esm"]);
        assert_eq!(file.archives_of(overhaul), ["Base.bsa", "More.bsa", "Overhaul.bsa"]);
        assert_eq!(file.plugins_of(&file.sets[1]), ["More.esm"]);
    }

    #[test]
    fn rejects_replacing_what_is_not_an_ordinary_set_and_unknown_languages() {
        assert!(with_overhaul("replaces = [\"base\"]").is_ok());
        assert!(with_overhaul("replaces = [\"missing\"]").is_err());
        assert!(with_overhaul("replaces = [\"overhaul\"]").is_err());
        assert!(with_overhaul("replaces = [\"base\"]\nlocked = true").is_err());
        assert!(with_overhaul("replaces = [\"base\"]\nbackdrop_for = [\"more\"]").is_err());
        assert!(with_overhaul("language = \"de\"").is_err());
    }
}


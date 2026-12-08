mod config;
#[cfg(test)]
mod fixtures;
mod locations;
mod objects;
mod render;
mod russian;
mod skyrim;
mod tiles;
mod transport;
mod transport_audit;

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use rayon::prelude::*;
use serde::Serialize;

use tes3::assets::Assets;
use crate::config::{find_file, game_file, Format, LocalPaths, PluginSet, SetsFile, DEFAULT_GAME};
use tes3::land::{Grid, World, TEX_SQUARES};
use crate::locations::{Collector, Locations};
use crate::objects::Objects;
use crate::render::Ground;
use crate::russian::Russian;
use crate::tiles::{Quarter, TileXY, CELL_ZOOM};

#[derive(Parser)]
#[command(about = "Builds map tiles and location data from the plugin files of a Game")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Builds the Terrain tiles and the Locations of every Plugin Set.
    Build {
        /// Repository root, holding games/<game>.toml and paths.local.toml.
        #[arg(long, default_value = ".")]
        root: PathBuf,
        /// The Game to build, by the name of its config in games/.
        #[arg(long, default_value = DEFAULT_GAME)]
        game: String,
        /// Output directory, relative to the root; web/public/data/<game> when not given.
        #[arg(long)]
        out: Option<PathBuf>,
        /// Rebuild the Locations and leave the existing Terrain tiles as they are.
        #[arg(long)]
        locations_only: bool,
        /// Render the Terrain of these Plugin Sets only, by id; the rest keep their tiles.
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
        /// For trying things out: render only the Cells inside west,south,east,north.
        #[arg(long, value_delimiter = ',', allow_hyphen_values = true)]
        area: Vec<i32>,
        /// For a Game of many Worlds: render the Terrain of these Worlds only, by id; the rest
        /// keep their tiles. Every World's Locations are rebuilt.
        #[arg(long, value_delimiter = ',')]
        worlds: Vec<String>,
    },
    Transport {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long, default_value = DEFAULT_GAME)]
        game: String,
        /// Output directory, relative to the root; web/public/data/<game>/transport when not given.
        #[arg(long)]
        out: Option<PathBuf>,
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
    },
    /// Writes a report of the plugin records that transport data is derived from, for checking.
    TransportAudit {
        #[arg(long, default_value = ".")]
        root: PathBuf,
        #[arg(long, default_value = DEFAULT_GAME)]
        game: String,
        #[arg(long)]
        out: PathBuf,
    },
}

/// The picture of a Game's map on the start screen, in its data folder.
const THUMBNAIL: &str = "thumbnail.webp";

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    /// Changes with every build, so that browsers drop the tiles they cached from the previous one.
    build: u64,
    /// Side of a Cell in game units.
    cell_size: u32,
    min_zoom: u8,
    max_native_zoom: u8,
    water: String,
    transport: Option<String>,
    sets: Vec<ManifestSet>,
    /// The Worlds the Map can switch between, the one of this manifest first; empty for a Game
    /// of one World, and in the manifests of the other Worlds.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    worlds: Vec<ManifestWorld>,
}

/// A World of the Game, as the World selector lists it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManifestWorld {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ru: Option<String>,
    /// The folder of its data, relative to the Game's folder: empty for the first World.
    root: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ManifestSet {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<String>,
    default_on: bool,
    locked: bool,
    /// The Plugin Sets this one lies under as their Backdrop Set.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    backdrop_for: Vec<String>,
    /// The Plugin Sets this one is a Replacement Set for: it is shown instead of all others.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    replaces: Vec<String>,
    tiles: String,
    /// Deepest zoom level this set has tiles for.
    max_native_zoom: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    locations: Option<String>,
    cells: usize,
    /// Cell grid extent, inclusive: west, south, east, north.
    bounds: [i32; 4],
    /// The Cells this set has tiles for, as x, y, x, y, ...
    land: Vec<i32>,
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Build { root, game, out, locations_only, only, area, worlds } => {
            let out = root.join(out.unwrap_or_else(|| data_dir(&game)));
            build(&root, &game, &out, locations_only, &only, &area, &worlds)
        }
        Command::Transport { root, game, out, only } => {
            let sets = SetsFile::load(&game_file(&root, &game))?;
            let paths = LocalPaths::load(&root.join("paths.local.toml"))?;
            let russian = Russian::load(&paths.russian_data_files, &sets)?;
            let out = root.join(out.unwrap_or_else(|| data_dir(&game).join("transport")));
            transport::build(&root, &game, &out, &only, &russian)
        }
        Command::TransportAudit { root, game, out } => transport_audit::run(&root, &game, &out),
    }
}

/// Where the site looks for the data of a Game, relative to the root.
fn data_dir(game: &str) -> PathBuf {
    Path::new("web/public/data").join(game)
}

fn build(root: &Path, game: &str, out: &Path, locations_only: bool, only: &[String], area: &[i32], worlds: &[String]) -> Result<()> {
    let in_area = |grid: &Grid| match area {
        [west, south, east, north] => (*west..=*east).contains(&grid.0) && (*south..=*north).contains(&grid.1),
        _ => true,
    };
    let sets = SetsFile::load(&game_file(root, game))?;
    let paths = LocalPaths::load(&root.join("paths.local.toml"))?;
    if sets.format == Format::Tes5 {
        return skyrim::build(game, out, &sets, &paths, &skyrim::Choice { locations_only, only, worlds }, in_area);
    }
    let dirs = paths.data_dirs();
    let total = Instant::now();
    println!("{} Plugin Sets, {} pixels per Cell, zoom {}..{}", sets.sets.len(), sets.cell_pixels, sets.min_zoom, sets.max_zoom());
    for dir in &dirs {
        println!("data files: {}", dir.display());
    }

    // A Replacement Set draws with archives of its own, which must not change how the others look.
    let mut assets = Assets::new(dirs.clone());
    for archive in sets.sets.iter().filter(|set| !set.is_replacement()).flat_map(|set| &set.archives) {
        let path = find_file(&dirs, archive)?;
        println!("archive: {}", path.display());
        assets.add_archive(&path)?;
    }

    let mut manifest = Manifest {
        build: SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs(),
        cell_size: sets.format.cell_size(),
        min_zoom: sets.min_zoom,
        max_native_zoom: sets.max_zoom(),
        water: format!("#{:02x}{:02x}{:02x}", sets.water[0], sets.water[1], sets.water[2]),
        transport: None,
        sets: Vec::new(),
        worlds: Vec::new(),
    };
    let mut entries: Vec<Option<ManifestSet>> = sets.sets.iter().map(|_| None).collect();
    let mut missing_textures: Vec<String> = Vec::new();
    let mut step = 0;
    let wanted = |set: &PluginSet| !locations_only && (only.is_empty() || only.contains(&set.id));

    let russian = Russian::load(&paths.russian_data_files, &sets)?;

    let mut world = World::new(sets.cell_pixels / TEX_SQUARES as u32);
    let mut collector = Collector::default();
    let mut objects = Objects::default();
    // Cells of the sets that cannot be switched off.
    let mut always_shown: HashSet<Grid> = HashSet::new();
    for (index, set) in sets.sets.iter().enumerate() {
        if set.is_backdrop() || set.is_replacement() {
            continue;
        }
        let started = Instant::now();
        step += 1;
        println!("\n[{step}/{}] {}", sets.sets.len(), set.name);
        let defined = load_land(&mut world, &set.plugins, &dirs, &assets)?;
        if set.locked {
            always_shown.extend(&defined);
        }
        if wanted(set) {
            for plugin in &set.plugins {
                objects.load_plugin(&find_file(&dirs, plugin)?, &dirs, &assets)?;
            }
            // The set's Terrain shows what it and the plugins it is built on place, not what other sets do.
            objects.show_only(&set.plugins);
            println!("  {} models placed {} times so far", objects.models(), objects.placed());
        }

        let written = if wanted(set) {
            // Land that is there whenever this set is shown; towards anything else its edge fades out.
            let solid: HashSet<Grid> = always_shown.iter().chain(&defined).copied().collect();
            let cells: Vec<Grid> = defined.iter().copied().filter(in_area).collect();
            render_terrain(&world, Some(&objects), &cells, Some(&solid), &out.join("tiles").join(&set.id), &sets, sets.cell_pixels, started)?
        } else {
            println!("  Terrain tiles kept as they are");
            0
        };
        let bounds = bounds_of(&defined);
        println!(
            "  {} cells, {} tiles written, x {}..{}, y {}..{}, {:.1}s",
            defined.len(),
            written,
            bounds[0],
            bounds[2],
            bounds[1],
            bounds[3],
            started.elapsed().as_secs_f32()
        );

        for plugin in &set.plugins {
            collector.load_plugin(&find_file(&dirs, plugin)?)?;
        }
        let land: HashSet<Grid> = world.cells.keys().copied().collect();
        let mut locations = collector.finish_set(&land);
        locations
            .settlements
            .retain(|settlement| !settlement.cells.iter().all(|cell| set.ignore_cell_names.contains(cell)));
        russian.translate(&mut locations);
        println!(
            "  {} settlements, {} interior entrances, {} regions and {} extended from earlier sets, {} without a Russian name",
            locations.settlements.len(),
            locations.entrances.len(),
            locations.regions.iter().filter(|region| !region.continues).count(),
            locations.regions.iter().filter(|region| region.continues).count(),
            Russian::untranslated(&locations)
        );
        write_locations(out, set, &locations)?;

        entries[index] = Some(manifest_set(set, sets.max_zoom(), &defined, Some(format!("locations/{}.json", set.id))));
    }
    missing_textures.append(&mut world.missing_textures);
    drop(world);
    report_missing_models(objects);

    // A Replacement Set is drawn and read as one world with the sets it replaces, on its own.
    for (index, set) in sets.sets.iter().enumerate() {
        if !set.is_replacement() {
            continue;
        }
        let started = Instant::now();
        step += 1;
        println!("\n[{step}/{}] {} (replaces {})", sets.sets.len(), set.name, set.replaces.join(", "));
        let plugins = sets.plugins_of(set);
        let mut assets = Assets::new(dirs.clone());
        for archive in sets.archives_of(set) {
            let path = find_file(&dirs, &archive)?;
            println!("  archive: {}", path.display());
            assets.add_archive(&path)?;
        }
        let mut world = World::new(sets.cell_pixels / TEX_SQUARES as u32);
        let defined = load_land(&mut world, &plugins, &dirs, &assets)?;
        let written = if wanted(set) {
            let mut objects = Objects::default();
            for plugin in &plugins {
                objects.load_plugin(&find_file(&dirs, plugin)?, &dirs, &assets)?;
            }
            objects.show_only(&plugins);
            println!("  {} models placed {} times", objects.models(), objects.placed());
            let solid: HashSet<Grid> = defined.iter().copied().collect();
            let cells: Vec<Grid> = defined.iter().copied().filter(in_area).collect();
            let written = render_terrain(&world, Some(&objects), &cells, Some(&solid), &out.join("tiles").join(&set.id), &sets, sets.cell_pixels, started)?;
            report_missing_models(objects);
            written
        } else {
            println!("  Terrain tiles kept as they are");
            0
        };
        let bounds = bounds_of(&defined);
        println!("  {} cells, {written} tiles written, x {}..{}, y {}..{}, {:.1}s", defined.len(), bounds[0], bounds[2], bounds[1], bounds[3], started.elapsed().as_secs_f32());

        let mut collector = Collector::default();
        let own: Vec<String> = set.plugins.iter().map(|plugin| plugin.to_ascii_lowercase()).collect();
        for plugin in &plugins {
            collector.russian = set.is_russian() && own.contains(&plugin.to_ascii_lowercase());
            collector.load_plugin(&find_file(&dirs, plugin)?)?;
        }
        let land: HashSet<Grid> = world.cells.keys().copied().collect();
        let mut locations = collector.finish_set(&land);
        let ignored: Vec<&(i32, i32)> =
            sets.sets.iter().filter(|other| other.id == set.id || set.replaces.contains(&other.id)).flat_map(|other| &other.ignore_cell_names).collect();
        locations.settlements.retain(|settlement| !settlement.cells.iter().all(|cell| ignored.contains(&cell)));
        russian.translate(&mut locations);
        println!(
            "  {} settlements, {} interior entrances, {} regions, {} without a Russian name",
            locations.settlements.len(),
            locations.entrances.len(),
            locations.regions.len(),
            Russian::untranslated(&locations)
        );
        write_locations(out, set, &locations)?;
        entries[index] = Some(manifest_set(set, sets.max_zoom(), &defined, Some(format!("locations/{}.json", set.id))));
        missing_textures.append(&mut world.missing_textures);
    }

    // A Backdrop Set is rendered on its own, so that it changes nothing in the sets it lies under.
    for (index, set) in sets.sets.iter().enumerate() {
        if !set.is_backdrop() {
            continue;
        }
        let started = Instant::now();
        step += 1;
        println!("\n[{step}/{}] {} (backdrop for {})", sets.sets.len(), set.name, set.backdrop_for.join(", "));
        let pixels = sets.cell_pixels_of(set);
        let mut world = World::new(pixels / TEX_SQUARES as u32);
        let defined = load_land(&mut world, &set.plugins, &dirs, &assets)?;

        let written = if wanted(set) {
            render_terrain(&world, None, &defined, None, &out.join("tiles").join(&set.id), &sets, pixels, started)?
        } else {
            println!("  Terrain tiles kept as they are");
            0
        };
        let bounds = bounds_of(&defined);
        println!(
            "  {} cells at {pixels} pixels each, {} tiles written, x {}..{}, y {}..{}, {:.1}s",
            defined.len(),
            written,
            bounds[0],
            bounds[2],
            bounds[1],
            bounds[3],
            started.elapsed().as_secs_f32()
        );
        entries[index] = Some(manifest_set(set, pixels.ilog2() as u8, &defined, None));
        missing_textures.append(&mut world.missing_textures);
    }
    // Transport is an extra: when it fails, the Map is still written, without it.
    match transport::build(root, game, &out.join("transport"), &[], &russian) {
        Ok(()) => manifest.transport = Some("transport/index.json".to_string()),
        Err(error) => println!("warning: transport data was not written: {error:#}"),
    }
    write_manifest(out, manifest, entries, &sets, missing_textures, true)?;
    println!("done in {:.1}s", total.elapsed().as_secs_f32());
    Ok(())
}

/// Writes the manifest of a Game or of one of its Worlds, with the Plugin Sets that have tiles,
/// and, with `thumbnail`, the Game's thumbnail, after warning of the textures that could not be loaded.
fn write_manifest(out: &Path, mut manifest: Manifest, mut entries: Vec<Option<ManifestSet>>, sets: &SetsFile, mut missing_textures: Vec<String>, thumbnail: bool) -> Result<()> {
    // The Map shows a Plugin Set only where its tiles are: kept tiles may be missing or partial.
    for entry in entries.iter_mut() {
        let Some(set) = entry else { continue };
        let drawn = with_tiles(&out.join(&set.tiles), &set.land, set.max_native_zoom);
        if drawn.is_empty() {
            println!("warning: {} has no tiles in {}, left off the Map with its Locations", set.name, out.join(&set.tiles).display());
            *entry = None;
        } else if drawn.len() < set.cells {
            println!("warning: {} has tiles for {} of its {} cells, the rest are left off the Map", set.name, drawn.len(), set.cells);
            set.cells = drawn.len();
            set.bounds = bounds_of(&drawn);
            set.land = drawn.iter().flat_map(|grid| [grid.0, grid.1]).collect();
        }
    }
    manifest.sets = entries.into_iter().flatten().collect();

    println!();
    missing_textures.sort();
    missing_textures.dedup();
    for name in &missing_textures {
        println!("warning: texture {name} could not be loaded, drawn grey");
    }

    fs::create_dir_all(out).with_context(|| format!("creating {}", out.display()))?;
    // The start screen shows each Game by its Base Set; without the picture the card is still there.
    if let Some(base) = manifest.sets.iter().find(|set| set.locked).filter(|_| thumbnail) {
        let thumbnail = out.join(THUMBNAIL);
        match tiles::write_thumbnail(&out.join(&base.tiles), base.bounds, sets.min_zoom, base.max_native_zoom, &thumbnail) {
            Ok(()) => println!("wrote {}", thumbnail.display()),
            Err(error) => println!("warning: the thumbnail was not written: {error:#}"),
        }
    }
    let manifest_path = out.join("manifest.json");
    fs::write(&manifest_path, serde_json::to_string(&manifest)?)
        .with_context(|| format!("writing {}", manifest_path.display()))?;
    println!("wrote {}", manifest_path.display());
    Ok(())
}

fn report_missing_models(mut objects: Objects) {
    objects.missing_models.sort();
    println!("\n{} models could not be read", objects.missing_models.len());
    for name in objects.missing_models.iter().take(20) {
        println!("  {name}");
    }
}

fn write_locations(out: &Path, set: &PluginSet, locations: &Locations) -> Result<()> {
    let locations_dir = out.join("locations");
    fs::create_dir_all(&locations_dir).with_context(|| format!("creating {}", locations_dir.display()))?;
    let locations_path = locations_dir.join(format!("{}.json", set.id));
    fs::write(&locations_path, serde_json::to_string(locations)?).with_context(|| format!("writing {}", locations_path.display()))?;
    println!("  wrote {}", locations_path.display());
    Ok(())
}

/// Loads the landscape of plugins into the world and returns the Cells they define.
fn load_land(world: &mut World, plugins: &[String], dirs: &[PathBuf], assets: &Assets) -> Result<Vec<Grid>> {
    let mut defined: Vec<Grid> = Vec::new();
    for plugin in plugins {
        let path = find_file(dirs, plugin)?;
        let cells = world.load_plugin(&path, assets)?;
        println!("  {}: {} cells with landscape, {} textures so far", path.display(), cells.len(), world.textures.len());
        defined.extend(cells);
    }
    defined.sort_unstable();
    defined.dedup();
    Ok(defined)
}

/// Renders the Terrain of the given Cells into a tile folder, replacing what was there,
/// and returns how many tiles it wrote. With `solid` given, land fades out towards Cells outside it.
fn render_terrain(
    ground: &impl Ground,
    objects: Option<&Objects>,
    cells: &[Grid],
    solid: Option<&HashSet<Grid>>,
    tiles_dir: &Path,
    sets: &SetsFile,
    pixels: u32,
    started: Instant,
) -> Result<usize> {
    if tiles_dir.exists() {
        fs::remove_dir_all(tiles_dir).with_context(|| format!("clearing {}", tiles_dir.display()))?;
    }
    let max_zoom = pixels.ilog2() as u8;
    println!("  rendering {} cells into {}", cells.len(), tiles_dir.display());
    let done = AtomicUsize::new(0);
    let step = (cells.len() / 10).max(1);
    let rendered: Vec<(TileXY, Quarter, usize)> = cells
        .par_iter()
        .map(|&grid| {
            let image = render::render_cell(ground, objects, grid, pixels, sets.water, solid);
            let cell = tiles::write_cell(tiles_dir, grid, image, max_zoom);
            let count = done.fetch_add(1, Ordering::Relaxed) + 1;
            if count % step == 0 || count == cells.len() {
                println!("  rendered {count}/{} cells ({}%), {:.1}s", cells.len(), count * 100 / cells.len(), started.elapsed().as_secs_f32());
            }
            cell
        })
        .collect::<Result<_>>()?;

    let mut written: usize = rendered.iter().map(|cell| cell.2).sum();
    let quarters: HashMap<TileXY, Quarter> = rendered.into_iter().map(|(xy, quarter, _)| (xy, quarter)).collect();
    println!("  {written} tiles at zoom {CELL_ZOOM}..{max_zoom}, building zoom {}..{}", sets.min_zoom, CELL_ZOOM - 1);
    written += tiles::build_levels(tiles_dir, quarters, CELL_ZOOM - 1, sets.min_zoom)?;
    Ok(written)
}

/// The Cells, given as x, y, x, y, ..., that have a tile in the tile folder: at the zoom where a
/// Cell is one tile, or at the deepest zoom of a set drawn coarser than that, where a tile holds several.
fn with_tiles(tiles_dir: &Path, land: &[i32], max_native_zoom: u8) -> Vec<Grid> {
    let level = max_native_zoom.min(CELL_ZOOM);
    let zoom = tiles_dir.join(level.to_string());
    let shift = CELL_ZOOM - level;
    land.chunks_exact(2)
        .map(|pair| (pair[0], pair[1]))
        .filter(|&(x, y)| zoom.join((x >> shift).to_string()).join(format!("{}.webp", (-(y + 1)) >> shift)).is_file())
        .collect()
}

/// Cell grid extent, inclusive: west, south, east, north.
fn bounds_of(cells: &[Grid]) -> [i32; 4] {
    [
        cells.iter().map(|g| g.0).min().unwrap_or(0),
        cells.iter().map(|g| g.1).min().unwrap_or(0),
        cells.iter().map(|g| g.0).max().unwrap_or(0),
        cells.iter().map(|g| g.1).max().unwrap_or(0),
    ]
}

fn manifest_set(set: &PluginSet, max_native_zoom: u8, cells: &[Grid], locations: Option<String>) -> ManifestSet {
    ManifestSet {
        id: set.id.clone(),
        name: set.name.clone(),
        version: set.version.clone(),
        default_on: set.default_on,
        locked: set.locked,
        backdrop_for: set.backdrop_for.clone(),
        replaces: set.replaces.clone(),
        tiles: format!("tiles/{}", set.id),
        max_native_zoom,
        locations,
        cells: cells.len(),
        bounds: bounds_of(cells),
        land: cells.iter().flat_map(|grid| [grid.0, grid.1]).collect(),
    }
}

#[cfg(test)]
#[path = "tests/main.rs"]
mod tests;

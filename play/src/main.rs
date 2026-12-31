//! Plateau, played (POC_PLAN.md, steps 2, 7, 8, and 9): one or more areas stitched side by side,
//! walked at two sizes (tiny and person), the player seen from behind (`figure`) or through their own eyes, with
//! live multi-scale SDF sculpting (`B`), composable standalone `.wasm` element placement (`P`),
//! and physical chopping (`K`) & carrying (`G`).
//!
//! `cargo run --release -p plateau-play [-- area.wasm] [--north|--east|--south|--west area.wasm] [--tile gx,gz:area.wasm ...] [--landscape file.landscape [--wild area.wasm]] [--seed N] [--save file.plateau [--accept-changed-modules]] [--log actions.jsonl] [--trace trace.json] [--element elem.wasm ...] [--tour folder [--behind]] [--vehicles-tour folder [--behind]] [--far-tour folder] [--land-tour folder] [--size-tour folder]`;
//! the walled garden (`areas/modules/garden.wasm`) unless another module is given, or the areas the
//! save names. The world itself (`plateau_engine::live::World`) is the engine's: this crate asks it
//! for changes (`World::apply`) and shows what changed.
//!
//! `plateau-play --trial made/elements/NAME` sets a thing just made out in a world of its own, to be
//! walked about before it is placed or published (`trial`).
//!
//! `plateau-play --connect host[:port] --player name [--password word]` comes in to a server's world
//! instead (`plateau-server`), shared with whoever else is in it (`shared`).

mod beside;
mod bounds;
mod build;
mod drawing;
mod ghost;
mod carry;
mod chunks;
mod drive_tour;
mod far;
mod figure;
mod flags;
mod flames;
mod joins;
mod hang;
mod place;
mod refine;
mod replay;
mod scene;
mod sculpt;
mod shared;
mod sides;
mod surface;
mod trace;
mod trial;
mod workshop;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bevy::asset::embedded_asset;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::ecs::system::SystemParam;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::log::LogPlugin;
use bevy::light::{CascadeShadowConfig, CascadeShadowConfigBuilder, GlobalAmbientLight};
use bevy::pbr::{DistanceFog, FogFalloff, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use bevy::window::{CursorGrabMode, CursorOptions, PresentMode, PrimaryWindow};
use carry::{CarriedItem, CarryGhost, CarryState, HeldVisual};
use chunks::Chunks;
use place::{ElementGhost, FittedSnap, PlaceMode, PreviewAssets};
use plateau_engine::atlas::{CompiledAtlas, Side};
use plateau_engine::body::{self, Body, Intent};
use plateau_engine::cut::format_mass;
use plateau_engine::edit::{Op, SavedTile, WorldSave, surface_normal};
use plateau_engine::fit::{fit_to_site, wall_fit};
use plateau_engine::graph::Opening;
use plateau_engine::laws::length;
use plateau_engine::live::{self, ActionLog, Actor, Gaze, LayerChange, Outcome, SculptTarget, World};
use plateau_engine::modules::{self, ModuleCheck};
use plateau_engine::physics::WorldMode;
use plateau_engine::scene::{Applied, SceneWorld};
use plateau_engine::site::{SiteContext, SiteProbe};
use plateau_engine::{Limits, PlayerState, Region, SIZES, START, Scene, WIDTH, rings};
use scene::SceneVisuals;
use sculpt::{BrushGhost, Sculpt};
use shared::{Held, Shared};
use surface::{Materials, SurfaceMaterial};

/// Who plays in this window, unless told otherwise (`--player`).
const LOCAL_PLAYER: &str = "local";

/// The physics' steps a second.
const HZ: f32 = 120.0;
/// A person's height: the world is drawn scaled so the player is always this tall.
const DRAWN_AS: f32 = 1.7;
/// Renderer units (a person's height is 1.7 of them) the eye goes from what the world is drawn
/// about before it is drawn about the eye again (`Player::recentre`).
const RECENTRE: f64 = 64.0;
/// How long what is said to the player stays.
const SAID_FOR: Duration = Duration::from_secs(4);
/// How far ahead, in seconds, the chunks where the player is going are made.
const AHEAD: f32 = 1.25;
/// How long a size asked for waits at most for its chunks to be made before it begins (phase W):
/// the rest are made while it changes, and swapped in as they come.
const GATHER_AT_MOST: Duration = Duration::from_millis(2500);
/// Seen from behind: camera pivot & arm length in person-scaled renderer units.
const PIVOT: f32 = 0.35;
const BEHIND: f32 = 3.4;
/// How far the camera keeps from every surface, in person-scaled renderer units: the ball it is
/// kept clear as (`body::clear_along`), wider than what its near plane cuts.
const CLEAR: f32 = 0.2;
/// How far a person sees (`seen_to`): until phase Y, 300 m of fog over 48 m of ground.
const SEEN: f32 = 800.0;
/// How far a person sees on a landscape, past the rings (`far`): mountains three kilometres off
/// stand clear, the landscape's edge (four kilometres from its middle) fades.
const SEEN_FAR: f32 = 9000.0;
pub const SKY: Color = Color::srgb(0.62, 0.72, 0.84);

#[derive(Debug, PartialEq)]
struct CliArgs {
    module: PathBuf,
    module_given: bool,
    seed: u64,
    tour: Option<PathBuf>,
    behind: bool,
    save_arg: Option<PathBuf>,
    player_id: String,
    extra_elements: Vec<PathBuf>,
    extra_characters: Vec<PathBuf>,
    extra_tiles: Vec<([i32; 2], PathBuf)>,
    characters_tour: bool,
    seats_tour: bool,
    far_tour: bool,
    land_tour: bool,
    vehicles_tour: bool,
    size_tour: bool,
    module_check: ModuleCheck,
    mode_arg: Option<WorldMode>,
    log_arg: Option<PathBuf>,
    replay_arg: Option<PathBuf>,
    replay_until: Option<u64>,
    trace_arg: Option<PathBuf>,
    landscape_arg: Option<PathBuf>,
    wild_arg: Option<PathBuf>,
    /// A thing just made, to be walked about in a world of its own (`trial`).
    trial_arg: Option<PathBuf>,
    /// A server whose world is played in (`shared`), and the word it asks for.
    connect: Option<String>,
    password: String,
}

impl CliArgs {
    /// What was asked for that a server's world does not take, if anything.
    fn not_shared(&self) -> Option<&'static str> {
        let asked = [
            (self.module_given || !self.extra_tiles.is_empty() || self.landscape_arg.is_some() || self.wild_arg.is_some(), "an area: the server has its own"),
            (self.save_arg.is_some(), "--save: the server keeps its world"),
            (self.trial_arg.is_some(), "--trial: a thing is tried in a world of its own"),
            (self.mode_arg.is_some(), "--mode: U changes it, for everyone"),
            (!self.extra_elements.is_empty() || !self.extra_characters.is_empty(), "--element or --character: what may be placed is the server's"),
            (self.log_arg.is_some() || self.replay_arg.is_some(), "--log or --replay: plateau-server --log keeps one"),
            (self.vehicles_tour || self.seats_tour || self.land_tour || self.far_tour || self.characters_tour || self.size_tour, "a tour but --tour"),
        ];
        asked.into_iter().find_map(|(is, what)| is.then_some(what))
    }
}

fn parse_cli(args: impl IntoIterator<Item = String>, default_module: PathBuf) -> Result<CliArgs, String> {
    let mut args = args.into_iter().collect::<Vec<_>>().into_iter();
    let mut cli = CliArgs {
        module: default_module,
        module_given: false,
        seed: 7,
        tour: None,
        behind: false,
        save_arg: None,
        player_id: LOCAL_PLAYER.to_string(),
        extra_elements: Vec::new(),
        extra_characters: Vec::new(),
        extra_tiles: Vec::new(),
        characters_tour: false,
        seats_tour: false,
        far_tour: false,
        land_tour: false,
        vehicles_tour: false,
        size_tour: false,
        module_check: ModuleCheck::Strict,
        mode_arg: None,
        log_arg: None,
        replay_arg: None,
        replay_until: None,
        trace_arg: None,
        landscape_arg: None,
        wild_arg: None,
        trial_arg: None,
        connect: None,
        password: String::new(),
    };
    while let Some(arg) = args.next() {
        let need = |args: &mut std::vec::IntoIter<String>, msg: &str| args.next().ok_or_else(|| msg.to_string());
        match arg.as_str() {
            "--seed" => cli.seed = need(&mut args, "--seed takes a number")?.parse().map_err(|_| "--seed takes a number".to_string())?,
            "--player" => cli.player_id = need(&mut args, "--player takes a player id")?,
            "--connect" => cli.connect = Some(need(&mut args, "--connect takes a server: host or host:port")?),
            "--password" => cli.password = need(&mut args, "--password takes the server's word")?,
            "--mode" => {
                let name = need(&mut args, "--mode takes `world` or `workshop`")?;
                cli.mode_arg = Some(WorldMode::from_name(&name).ok_or_else(|| format!("unknown --mode `{name}` (use `world` or `workshop`)"))?);
            }
            "--workshop" => cli.mode_arg = Some(WorldMode::Workshop),
            "--tour" => cli.tour = Some(PathBuf::from(need(&mut args, "--tour takes a folder")?)),
            "--vehicles-tour" => {
                cli.tour = Some(PathBuf::from(need(&mut args, "--vehicles-tour takes a folder")?));
                cli.vehicles_tour = true;
            }
            "--seats-tour" => {
                cli.tour = Some(PathBuf::from(need(&mut args, "--seats-tour takes a folder")?));
                cli.seats_tour = true;
                cli.behind = true;
            }
            "--land-tour" => {
                cli.tour = Some(PathBuf::from(need(&mut args, "--land-tour takes a folder")?));
                cli.land_tour = true;
            }
            "--far-tour" => {
                cli.tour = Some(PathBuf::from(need(&mut args, "--far-tour takes a folder")?));
                cli.far_tour = true;
                cli.behind = true;
            }
            "--size-tour" => {
                cli.tour = Some(PathBuf::from(need(&mut args, "--size-tour takes a folder")?));
                cli.size_tour = true;
            }
            "--characters-tour" => {
                cli.tour = Some(PathBuf::from(need(&mut args, "--characters-tour takes a folder")?));
                cli.characters_tour = true;
                cli.behind = true;
            }
            "--behind" => cli.behind = true,
            "--save" => cli.save_arg = Some(PathBuf::from(need(&mut args, "--save takes a file path")?)),
            "--accept-changed-modules" => cli.module_check = ModuleCheck::AcceptChanged,
            "--log" => cli.log_arg = Some(PathBuf::from(need(&mut args, "--log takes a file path")?)),
            "--replay" => cli.replay_arg = Some(PathBuf::from(need(&mut args, "--replay takes a log file")?)),
            "--replay-until" => cli.replay_until = Some(need(&mut args, "--replay-until takes an action number")?.parse().map_err(|_| "--replay-until takes an action number".to_string())?),
            "--trace" => cli.trace_arg = Some(PathBuf::from(need(&mut args, "--trace takes a file path")?)),
            "--landscape" => cli.landscape_arg = Some(PathBuf::from(need(&mut args, "--landscape takes a .landscape file (plateau landscape)")?)),
            "--wild" => cli.wild_arg = Some(PathBuf::from(need(&mut args, "--wild takes the .wasm the wilderness is made of")?)),
            "--trial" => cli.trial_arg = Some(PathBuf::from(need(&mut args, "--trial takes a made folder or a .wasm path")?)),
            "--element" => cli.extra_elements.push(PathBuf::from(need(&mut args, "--element takes a .wasm path")?)),
            "--character" => cli.extra_characters.push(PathBuf::from(need(&mut args, "--character takes a .wasm path")?)),
            "--north" => cli.extra_tiles.push((Side::North.step(), PathBuf::from(need(&mut args, "--north takes a .wasm path")?))),
            "--east" => cli.extra_tiles.push((Side::East.step(), PathBuf::from(need(&mut args, "--east takes a .wasm path")?))),
            "--south" => cli.extra_tiles.push((Side::South.step(), PathBuf::from(need(&mut args, "--south takes a .wasm path")?))),
            "--west" => cli.extra_tiles.push((Side::West.step(), PathBuf::from(need(&mut args, "--west takes a .wasm path")?))),
            "--tile" => {
                let spec = need(&mut args, "--tile takes GX,GZ:PATH")?;
                let (coord, path) = spec.split_once(':').ok_or_else(|| "--tile expects GX,GZ:PATH".to_string())?;
                let (gx_s, gz_s) = coord.split_once(',').ok_or_else(|| "--tile expects GX,GZ:PATH".to_string())?;
                let gx: i32 = gx_s.parse().map_err(|_| "bad tile gx".to_string())?;
                let gz: i32 = gz_s.parse().map_err(|_| "bad tile gz".to_string())?;
                cli.extra_tiles.push(([gx, gz], PathBuf::from(path)));
            }
            other if other.starts_with('-') => return Err(format!("unknown option `{other}`")),
            _ => {
                cli.module = PathBuf::from(arg);
                cli.module_given = true;
            }
        }
    }
    if cli.connect.is_some() {
        if let Some(what) = cli.not_shared() {
            return Err(format!("--connect does not take {what}"));
        }
        if cli.player_id == LOCAL_PLAYER {
            return Err("--connect needs --player <name>: what the others call you".into());
        }
    } else if !cli.password.is_empty() {
        return Err("--password is for --connect".into());
    }
    if cli.trial_arg.is_some() && (cli.module_given || cli.save_arg.is_some() || cli.landscape_arg.is_some() || !cli.extra_tiles.is_empty()) {
        return Err("--trial sets the thing out in a world of its own: it takes no area, landscape or --save".into());
    }
    Ok(cli)
}

/// Ends the program, saying why.
fn give_up(why: &str, code: i32) -> ! {
    eprintln!("plateau-play: {why}");
    std::process::exit(code);
}

/// Opens the world the options name, the module and seed it is of put in them: the world, its tiles'
/// scenes, and the landscape it is on, if it was named here.
fn open_own(cli: &mut CliArgs, here: &Path) -> (World, Vec<(u32, Scene)>, Option<plateau_engine::landscape::Landscape>) {
    let CliArgs { module, module_given, seed, save_arg, extra_tiles, module_check, mode_arg, landscape_arg, wild_arg, .. } = cli;
    let loaded = match &*save_arg {
        Some(path) if path.exists() => Some((path.clone(), WorldSave::load(path).unwrap_or_else(|e| give_up(&format!("{} is not opened: {e}", path.display()), 2)))),
        _ => None,
    };
    if let Some((path, loaded)) = &loaded
        && loaded.seed != *seed
    {
        eprintln!("note: save {} uses seed {} (overriding --seed {seed})", path.display(), loaded.seed);
        *seed = loaded.seed;
    }
    let mut save = loaded.as_ref().map_or_else(
        || {
            let mut s = WorldSave::new("", *seed, Vec::new());
            // Fresh play sessions start in `world` mode (restrictions on unless switched off).
            s.mode = WorldMode::World;
            s
        },
        |(_, l)| l.clone(),
    );
    if let Some(m) = *mode_arg {
        save.mode = m;
    }
    // On a landscape (phase T): every tile no one made is wilderness, made of the ground.
    let mut toured_land = None;
    if let Some(path) = landscape_arg {
        let bytes = std::fs::read(&*path).unwrap_or_else(|e| panic!("{}: {e} (plateau landscape makes one)", path.display()));
        let made = plateau_engine::landscape::Landscape::decode(&bytes).unwrap_or_else(|e| panic!("{}: {e:#}", path.display()));
        let wild = wild_arg.clone().unwrap_or_else(|| here.join("areas/modules/ground.wasm"));
        save.landscape = Some(plateau_engine::edit::SavedLandscape {
            path: path.to_string_lossy().into_owned(),
            sha256: modules::sha256_hex(&bytes),
            spec: made.spec,
            wild: wild.to_string_lossy().into_owned(),
        });
        toured_land = Some(made);
    }
    // The areas the save was played on, unless others are named.
    let save_tiles = !*module_given && extra_tiles.is_empty() && save.tiles.iter().any(|t| t.at == [0, 0]);
    let tiles = (!save_tiles).then(|| {
        let mut tiles = vec![SavedTile { at: [0, 0], module: module.to_string_lossy().into_owned(), seed: *seed }];
        tiles.extend(extra_tiles.iter().map(|(at, p)| SavedTile { at: *at, module: p.to_string_lossy().into_owned(), seed: *seed }));
        tiles
    });
    if save_tiles && let Some(t) = save.tiles.iter().find(|t| t.at == [0, 0]) {
        // Where it lies, or (its folder renamed) the Gallery's entry with the bytes the save recorded.
        *module = save.read_module(&t.module, here, *module_check).map(|read| read.path).unwrap_or_else(|e| panic!("{e:#}"));
    }
    let what = loaded.as_ref().map_or_else(|| module.display().to_string(), |(p, _)| p.display().to_string());
    let (world, area_scenes) =
        World::open(save, tiles, here, Limits::default(), *module_check, SIZES[1].1).unwrap_or_else(|e| panic!("{what}: {e:#} (areas/build.sh builds the areas)"));
    if !world.changed_modules.is_empty() {
        eprintln!("warning: changed since {what} was saved, loaded anyway: {}", world.changed_modules.join(", "));
    }
    (world, area_scenes, toured_land)
}

/// A server's world, its tiles' scenes, and the player's body in it.
type CameIn = (Shared, Vec<(u32, Scene)>, Body);

/// Comes in to the server the options name.
fn come_in(cli: &CliArgs, server: &str) -> Result<CameIn, String> {
    let options = plateau_net::client::Options { password: cli.password.clone(), ..plateau_net::client::Options::new(server, &cli.player_id)? };
    let (mut shared, body) = Shared::join(options)?;
    let areas = shared.online.replica.world.draw_all().map_err(|e| format!("{e:#}"))?;
    Ok((shared, areas, body))
}

fn main() {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut cli = parse_cli(std::env::args().skip(1), here.join("areas/modules/garden.wasm")).unwrap_or_else(|e| give_up(&e, 2));
    if let Some(path) = cli.trace_arg.take() {
        let _ = trace::TRACE_TO.set(path);
    }
    let trial = cli.trial_arg.take().map(|path| {
        let here = here.canonicalize().unwrap_or_else(|_| here.clone());
        let (trial, save, character) = trial::set_out(&here, &path, &cli.player_id).unwrap_or_else(|e| give_up(&e, 1));
        cli.save_arg = Some(save);
        cli.extra_characters.extend(character);
        trial
    });
    let (mut world, area_scenes, came_in, toured_land) = match cli.connect.clone() {
        Some(server) => {
            let (shared, areas, body) = come_in(&cli, &server).unwrap_or_else(|e| give_up(&e, 1));
            cli.module = PathBuf::from(&shared.online.world);
            (Held::Shared(Box::new(shared)), areas, Some(body), None)
        }
        None => {
            let (world, areas, land) = open_own(&mut cli, &here);
            (Held::Own(Box::new(world)), areas, None, land)
        }
    };
    let CliArgs {
        module,
        seed,
        tour,
        behind,
        save_arg,
        player_id,
        extra_elements,
        extra_characters,
        extra_tiles,
        characters_tour,
        seats_tour,
        far_tour,
        land_tour,
        vehicles_tour,
        size_tour,
        log_arg,
        replay_arg,
        replay_until,
        ..
    } = cli;
    // Where the world's modules are: a server's are its own, fetched.
    let root = world.root.clone();
    // Carved elements are drawn on a thread of their own: a stroke or a cut never waits for them.
    world.carve_in_background(true);
    if let Some(path) = &log_arg {
        // A log already there is a session played before: kept, this one written beside it.
        let path = &unused_name(path);
        world.set_log(Some(ActionLog::create(path).unwrap_or_else(|e| panic!("{}: {e:#}", path.display()))));
        eprintln!("logging actions to {}", path.display());
    }
    let stem = module
        .parent()
        .and_then(|p| p.file_name())
        .filter(|n| *n != "modules")
        .or_else(|| module.file_stem())
        .and_then(|s| s.to_str())
        .unwrap_or("area");
    let save_path = save_arg.unwrap_or_else(|| here.join("target/saves").join(format!("{stem}-seed{seed}.plateau")));

    let mut place_mode = PlaceMode::new(extra_elements, &mut world);
    place_mode.rows = world.shared().map(|s| s.online.rows.clone());
    // Asked of a copy: a shared world's own scripts run only as its server's do.
    let mut asked = world.atlas.instantiate().expect("the areas, opened once already");
    let tile_names: Vec<([i32; 2], String)> = asked.describe_tiles().expect("the areas described").into_iter().map(|(at, d)| (at, d.name)).collect();
    let described = asked.describe().expect("the area described");
    if world.shared().is_none() {
        world.area_name = described.name.clone();
    }
    let flags: Vec<_> = {
        let mut combined = world.combined();
        described.places.iter().filter(|p| flags::flagged(p.size)).map(|p| (p.size, flags::foot(&mut combined, p.at.map(|c| c as f64)))).collect()
    };
    let spawn_y = toured_land
        .as_ref()
        .map(|l| l.height(START[0] as f32, START[1] as f32).max(l.sea) as f64 + 10.0)
        .or_else(|| world.atlas.land().map(|l| l.landscape.height(START[0] as f32, START[1] as f32).max(l.landscape.sea) as f64 + 10.0))
        .or_else(|| described.places.iter().map(|p| p.at[1] as f64 + 10.0).reduce(f64::max))
        .unwrap_or(40.0)
        .max(40.0);
    // Alone too one is where one was last; a tour, a trial and a picture begin where they always do.
    let by_hand = tour.is_none() && trial.is_none() && replay_arg.is_none();
    let back = if came_in.is_none() && by_hand { world.back_where_they_stood(&player_id) } else { None };
    let mut body = came_in.or(back).unwrap_or_else(|| Body::standing(&mut world.combined(), [START[0], spawn_y, START[1]], SIZES[1].1).expect("the area asked"));
    let mut char_palette = CharacterPalette::discover(&root, &extra_characters);
    if let Some(shared) = world.shared() {
        let may = &shared.online.placed;
        place_mode.palette.retain(|e| may.contains(&e.module));
        char_palette.modules.retain(|m| may.contains(m));
    }
    let char_modules = char_palette.modules.clone();
    if let Some(first_char) = extra_characters.first() {
        let rel = modules::relative_to_root(&first_char.to_string_lossy(), &here);
        let outcome = world.apply(
            Actor { id: &player_id, body: &mut body },
            live::Action::Become { module: rel, params: Vec::new(), seed: None },
        );
        if !outcome.is_done() {
            eprintln!("warning: --character {}: {:?}", first_char.display(), outcome);
        }
    } else if let Some(active) = world.active_character(&player_id).cloned() {
        body.apply_character(&active.spec);
    }
    let came_to = world.shared_mut().map(|s| match s.taken_up.take() {
        Some(said) => (said, Instant::now() + Duration::from_secs(20)),
        None => (s.standing(), Instant::now() + Duration::from_secs(6)),
    });
    let changed_note = came_to.or_else(|| (!world.changed_modules.is_empty())
        .then(|| (format!("changed since saved, loaded anyway: {}", world.changed_modules.join(", ")), Instant::now() + Duration::from_secs(10))));

    let present_mode = if tour.is_some() || std::env::var_os("PLATEAU_NO_VSYNC").is_some() { PresentMode::AutoNoVsync } else { PresentMode::AutoVsync };
    let title = match world.shared() {
        Some(_) => format!("Plateau: {} ({player_id})", described.name),
        None => format!("Plateau: {}", described.name),
    };
    let window = Window { title, present_mode, resolution: (1600, 900).into(), ..default() };
    // The first place a tile's join breaks, for the land tour to look at (phase T).
    let first_break = world.broken_joins.first().and_then(|t| Some((t.at, *t.broken.first()?.places.first()?)));
    let world_is_shared = world.shared().is_some();
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins.set(WindowPlugin { primary_window: Some(window), ..default() }).set(LogPlugin { custom_layer: trace::layer, ..default() }),
    );
    embedded_asset!(app, "play/src", "surface.wesl");
    embedded_asset!(app, "play/src", "surface_prepass.wesl");
    embedded_asset!(app, "play/src", "figure.glb");
    app.add_plugins(FrameTimeDiagnosticsPlugin::default())
        .add_plugins(MaterialPlugin::<SurfaceMaterial>::default())
        .insert_resource(ClearColor(SKY))
        .insert_resource(bevy::light::DirectionalLightShadowMap { size: 4096 })
        .insert_resource(GlobalAmbientLight { brightness: 500.0, ..default() })
        .insert_resource(Area {
            atlas: world.atlas.clone(),
            tile_names,
            places: described.places.iter().map(|p| (p.name.clone(), p.size, p.at.map(|c| c as f64))).collect(),
            flags,
            initial_area_scenes: area_scenes,
        })
        .insert_resource(Sculpt::new(player_id, save_path, world.mode))
        .insert_resource(place_mode)
        .insert_resource(refine::Refine::default())
        .insert_resource(build::Build::default())
        .insert_resource(char_palette)
        .insert_resource(CarryState::default())
        .insert_resource(beside::Talk::default())
        .insert_resource(LiveScene { elapsed: 0.0, interact_pressed: false, switch_presses: Vec::new(), holding_use: false, working: None, worked_axes: Vec::new() })
        .insert_resource(Player {
            body,
            pitch: -0.15,
            eye: None,
            focus: None,
            said: changed_note,
            noted: None,
            intent: Intent::default(),
            owed: 0.0,
            third: tour.is_none() || behind || world_is_shared,
            back: 0.0,
            lift: PIVOT,
            flags: tour.is_none() || behind,
            posts: true,
            origin: [0.0; 3],
            origin_scale: 0.0,
            riding: None,
            gathering: None,
            held: None,
            lets_go: None,
        })
        .insert_non_send(Live(world))
        .add_systems(Startup, setup)
        .add_systems(PreUpdate, beside::type_words.after(bevy::input::InputSystems))
        .add_systems(First, || hang::at("between frames (Bevy: windows, input, rendering the last)"))
        .add_systems(
            Update,
            (look_and_ask, step, show_world_changes, frame, (draw, scene::hang).chain(), far::place, sculpt::place_ghost, (place::place_ghost, refine::show).chain(), figure::animate, carry::sync_visuals, (beside::show, beside::hands, beside::plots, beside::reserves, beside::sayings, bounds::show, ghost::show, flames::show).chain(), figure::names, figure::tiny_marks, flags::place, joins::place, hud, after_hud).chain(),
        );
    if let Some(trial) = trial {
        app.insert_resource(trial).add_systems(Update, trial::watch.after(step).before(hud));
    }
    if let Some(folder) = tour {
        std::fs::create_dir_all(&folder).expect("the tour's folder");
        if world_is_shared {
            app.insert_resource(shared::Watch::new(folder)).add_systems(Update, shared::watch);
        } else if vehicles_tour {
            app.insert_resource(drive_tour::DriveTour::new(folder)).add_systems(Update, drive_tour::drive_tour.after(look_and_ask).before(step));
        } else {
            let t = if seats_tour {
                Tour::seats(folder)
            } else if far_tour {
                Tour::far(folder)
            } else if land_tour {
                Tour::land(folder, toured_land.as_ref().expect("--land-tour needs --landscape"), first_break, &extra_tiles.iter().map(|t| t.0).collect::<Vec<_>>())
            } else if characters_tour {
                Tour::characters(folder, &char_modules)
            } else if size_tour {
                Tour::sizes(folder)
            } else {
                Tour::new(folder)
            };
            app.insert_resource(t).add_systems(Update, go_on_tour.before(step));
        }
    } else {
        app.add_systems(Update, (grab_the_mouse.after(look_and_ask), screenshot));
    }
    if let Some(path) = replay_arg {
        let log = ActionLog::read(&path).unwrap_or_else(|e| panic!("{}: {e:#}", path.display()));
        eprintln!("replaying {} actions from {}", log.len(), path.display());
        app.insert_resource(replay::Replay::new(log, replay_until)).add_systems(Update, replay::replay_log.before(step));
    }
    if world_is_shared {
        app.add_systems(Update, shared::seek_again.after(hud)).add_systems(Last, shared::leave.after(bevy::window::ExitSystems));
    }
    hang::watch();
    let _ = app.run();
    if shared::AGAIN.load(std::sync::atomic::Ordering::Relaxed) {
        shared::come_in_again();
    }
}

/// `path`, or if a file is there, the first of `name-2.ext`, `name-3.ext`… that is not.
fn unused_name(path: &std::path::Path) -> PathBuf {
    if !path.exists() {
        return path.to_path_buf();
    }
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("log");
    let ext = path.extension().and_then(|s| s.to_str()).map_or(String::new(), |e| format!(".{e}"));
    (2..).map(|k| path.with_file_name(format!("{stem}-{k}{ext}"))).find(|p| !p.exists()).expect("a free name")
}

/// The loaded area atlas: compiled tiles for chunk worker threads, tile names, and world-space places.
#[derive(Resource)]
struct Area {
    atlas: Arc<CompiledAtlas>,
    tile_names: Vec<([i32; 2], String)>,
    places: Vec<(String, plateau_engine::Size, [f64; 3])>,
    /// Where each flagged place's flag stands (`flags::flagged`), in the places' order.
    flags: Vec<(plateau_engine::Size, [f64; 3])>,
    /// Initial world-space procedural scenes for each base area tile `(owner, scene)`, taken once in `setup`.
    initial_area_scenes: Vec<(u32, Scene)>,
}

/// Time in the world and the use key's state, for the procedural scenes' `tick` and `interact`.
#[derive(Resource)]
struct LiveScene {
    elapsed: f32,
    interact_pressed: bool,
    switch_presses: Vec<Gaze>,
    holding_use: bool,
    /// A control taken hold of standing (`F` at a handcart's handle; phase M): worked with W A S D
    /// until let go (`F`, `Space`) or out of reach.
    working: Option<(u32, u32)>,
    /// The axes last worked (phase N): a body of parts keeps what its parts were asked, so letting
    /// go of the keys works it once more with nothing held.
    worked_axes: Vec<f32>,
}

/// The live world (`plateau_engine::live::World`): its areas, sculpting, elements and their
/// sandboxed runtimes, scenes, rules and history. Every change to it is made by the engine.
struct Live(Held);

#[derive(Resource)]
struct Player {
    body: Body,
    pitch: f32,
    eye: Option<[f64; 3]>,
    focus: Option<[f64; 3]>,
    said: Option<(String, Instant)>,
    /// What is said below that (`Player::note`).
    noted: Option<(String, Instant)>,
    intent: Intent,
    owed: f32,
    third: bool,
    back: f32,
    lift: f32,
    flags: bool,
    /// Whether the posts where joins break are shown (`joins.rs`): on, also on a tour; M hides
    /// them with the flags.
    posts: bool,
    /// Where the world is drawn about (`recentre`): everything is placed at `(p - origin) × scale`
    /// and the camera moves within it, so the world stands still under the sun's shadow maps.
    origin: [f64; 3],
    /// The scale `origin` was set for.
    origin_scale: f64,
    /// What the world's clock moves that the body goes with, as it is drawn moved (`riding`): the
    /// body is drawn, and seen from, where that puts it.
    riding: Option<scene::Shift>,
    /// A size asked for and not yet begun: every chunk of it is made first, so it is shown at once
    /// and not level by level as the body passes through the sizes between (phase W).
    gathering: Option<Gathering>,
    /// While the body changes size, the size the chunks are shown for and the eye they are about,
    /// as they were when it began (`seen`).
    held: Option<(f32, [f64; 3])>,
    /// When they were told that a plot of theirs, held for good, is let go by the same key again.
    lets_go: Option<Instant>,
}

#[derive(Clone, Copy)]
struct Gathering {
    to: f32,
    since: Instant,
}

impl Player {
    fn say(&mut self, what: impl Into<String>) {
        self.said = Some((what.into(), Instant::now() + SAID_FOR));
    }

    /// Said below what was, which stays.
    fn note(&mut self, what: impl Into<String>) {
        self.noted = Some((what.into(), Instant::now() + SAID_FOR));
    }

    /// Draws the world about the eye again once the eye has gone `RECENTRE` renderer units from
    /// where it is drawn about, or the viewer's size changed. Drawn about the eye itself every
    /// frame, the world slid under the shadow maps' texels as one walked, and every shadow's edge
    /// crawled; Bevy keeps each cascade on whole texels, which holds only while the world stands
    /// still in the renderer (played by hand, 2026-11-29).
    fn recentre(&mut self) {
        let eye = self.eye.unwrap_or(self.body.eye());
        let scale = (DRAWN_AS / self.body.size) as f64;
        let far = (0..3).map(|a| ((eye[a] - self.origin[a]) * scale).powi(2)).sum::<f64>().sqrt();
        if scale != self.origin_scale || far > RECENTRE {
            self.origin = eye;
            self.origin_scale = scale;
        }
    }

    /// Where the eye is in the renderer: from what the world is drawn about.
    fn eye_drawn(&self) -> Vec3 {
        let eye = self.eye.unwrap_or(self.body.eye());
        let s = self.origin_scale;
        Vec3::new(((eye[0] - self.origin[0]) * s) as f32, ((eye[1] - self.origin[1]) * s) as f32, ((eye[2] - self.origin[2]) * s) as f32)
    }

    /// Where the eye is when the body is `size` tall, where it stands (or sits) now.
    fn eye_at(&self, size: f32) -> [f64; 3] {
        let (eye, feet) = (self.body.eye(), self.body.seat.map_or(self.body.feet, |s| s.at));
        let k = (size / self.body.size) as f64;
        [0, 1, 2].map(|a| feet[a] + (eye[a] - feet[a]) * k)
    }

    /// The size the chunks are made and shown for, and the eye they are about (phase W): while the
    /// body grows or shrinks, the smaller of the two sizes it goes between, whose chunks were made
    /// before it began, so one set is shown throughout and the other faded to once, where the
    /// smaller begins or ends; the eye where it was at that size when it began. (Following the
    /// body, the tiny's chunks went with it as it was moved growing out of the crack, and were
    /// swapped in fifteen frames.)
    fn seen(&self) -> (f32, [f64; 3]) {
        match (self.body.change, self.held) {
            (Some(_), Some(held)) => held,
            _ => (self.body.size, self.eye.unwrap_or(self.body.eye())),
        }
    }

    /// Begins growing or shrinking to `to`, the chunks held as they are shown (`seen`); if there is no
    /// room for it any more, it is said (`step`).
    fn begin_change(&mut self, area: &mut dyn Region, to: f32) {
        let s = self.body.size.min(to);
        // Growing, the chunks shown until now, about the eye they are shown about.
        self.held = Some(if s == self.body.size { (s, self.eye.unwrap_or(self.body.eye())) } else { (s, self.eye_at(s)) });
        self.body.grow_to(area, to).expect("the area asked");
    }

    fn looking(&self) -> Vec3 {
        let rotation = look(self.body.yaw, self.pitch);
        rotation * Vec3::NEG_Z
    }

    /// Where the crosshair's ray starts: the eyes, or seen from behind the point above them the
    /// camera turns about (the camera sits back along the look from it, so the ray through the
    /// middle of the view passes through it). Everything aimed (tools, `F`, what an element is
    /// told is targeted) is asked from here, so it is what the `+` is on.
    fn pivot(&self) -> [f64; 3] {
        let eye = self.eye.unwrap_or(self.body.eye());
        if self.third {
            let per = (self.body.size / DRAWN_AS) as f64;
            [eye[0], eye[1] + self.lift as f64 * per, eye[2]]
        } else {
            eye
        }
    }
}

#[derive(Component)]
struct Hud;

#[derive(Component)]
struct Sun;

fn look(yaw: f32, pitch: f32) -> Quat {
    Quat::from_euler(EulerRot::YXZ, yaw, pitch, 0.0)
}

fn setup(
    mut commands: Commands,
    assets: Res<AssetServer>,
    mut area: ResMut<Area>,
    mut world: NonSendMut<Live>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut surface_materials: ResMut<Assets<SurfaceMaterial>>,
) {
    let surface = Materials::new(&mut surface_materials);
    let area_scenes = std::mem::take(&mut area.initial_area_scenes);
    let paced = world.0.shared().is_some().then(scene::Paced::default);
    let me = world.0.shared().map(|s| s.online.replica.me().to_string());
    let world: &mut World = &mut world.0;
    let mut visuals = scene::spawn_areas(&mut commands, &mut meshes, surface.clone(), &area_scenes, &world.scene);
    // The elements the save placed; the chunks are made from the SDF as it now is.
    let changes = world.take_changes();
    show_layers(&mut commands, &mut meshes, &mut visuals, &world.scene, changes.layers);
    visuals.paced = paced;
    commands.insert_resource(visuals);
    let composed = world.composed();
    let surface_opaque = surface.opaque.clone();
    far::spawn_sky(&mut commands, &mut meshes, &mut materials);
    if let Some(land) = area.atlas.land() {
        far::spawn(&mut commands, &mut meshes, &mut materials, surface_opaque.clone(), &land.landscape);
    }
    commands.insert_resource(Chunks::new(area.atlas.clone(), composed, surface, world.scatters.clone()));
    figure::spawn(&mut commands, &assets, &mut materials, me.as_deref());
    flags::spawn(&mut commands, &mut meshes, &mut materials, &area.flags);
    joins::spawn(&mut commands, &mut meshes, &mut materials, &world.broken_joins);
    sculpt::spawn_ghost(&mut commands, &mut meshes, &mut materials);
    place::spawn_ghost(&mut commands, &mut meshes, &mut materials);
    commands.insert_resource(beside::Beside::new(surface_opaque.clone()));
    carry::spawn_visuals(&mut commands, &mut meshes, &mut materials, surface_opaque);
    let sun = Vec3::new(0.48, 0.70, 0.53).normalize();
    commands.spawn((
        // Biased less than Bevy's defaults. The normal bias is in texels of each cascade (times √2),
        // and at 3.2 it moved what was asked 15 cm off a wall 20 to 66 m away: past the 10 cm its
        // coping stands out, whose shadow then showed only nearer than 20 m, the line moving with
        // the camera (played by hand, 2026-11-29). It had been raised for blotches on far walls that
        // were the chunks' own shading (`chunk::shade`), since fixed. Gaussian filtering keeps the
        // edges soft and free of acne at this bias.
        DirectionalLight { illuminance: 9000.0, shadow_maps_enabled: true, shadow_depth_bias: 0.015, shadow_normal_bias: 0.8, ..default() },
        Transform::default().looking_to(-sun, Vec3::Y),
        CascadeShadowConfigBuilder { num_cascades: 4, minimum_distance: 0.05, first_cascade_far_bound: 6.0, maximum_distance: 220.0, ..default() }.build(),
        Sun,
    ));
    commands.spawn((
        Camera3d::default(),
        // Far enough for the coarsest ring at the tiny's scale (1.5 km drawn 100 times larger); the
        // depth is reverse and infinite, so the far plane only culls.
        Projection::Perspective(PerspectiveProjection { fov: 75f32.to_radians(), near: 0.02, far: 400_000.0, ..default() }),
        DistanceFog { color: SKY, falloff: FogFalloff::from_visibility(400.0), ..default() },
        bevy::light::ShadowFilteringMethod::Gaussian,
        // Contact shading, the same at every level of detail and, as the world is drawn at the
        // viewer's size, at every size (the chunks' own shading reaches further, for hollows:
        // `chunk::shade`). It needs MSAA off; FXAA smooths the edges instead.
        bevy::pbr::ScreenSpaceAmbientOcclusion { quality_level: bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel::Low, ..default() },
        Msaa::Off,
        bevy::anti_alias::fxaa::Fxaa::default(),
        Transform::default(),
    ));
    let text = |size: f32| TextFont { font_size: bevy::text::FontSize::Px(size), ..default() };
    commands.spawn((Text::new(""), text(18.0), TextColor(Color::WHITE), Node { position_type: PositionType::Absolute, top: px(6.0), left: px(6.0), padding: UiRect::axes(px(6.0), px(4.0)), ..default() }, legible(), Hud));
    let help = (
        Text::new(
            "W A S D walk  /  Shift run  /  Space jump  /  F interact  /  K chop (Shift+K a loose thing into the pack, or wood out of it into an engine)  /  G grab & carry (H flat, R/T turn, Wheel tilt; LMB works with a tool; Shift+G fits pieces together)  /  B sculpt  /  P place (O fit cavity)  /  I measure site  /  Shift+I read element  /  L give it another version (Shift+L yourself)  /  0 retry a failed wake (Shift+0 pause it)\n\
             1 2 tiny, person  /  Q E shrink, grow  /  J character  /  X shove  /  C sit (W/S A/D work its oars)  /  F take a handle  /  3 tie (Shift+3 untie)  /  Z/Y undo/redo  /  Ctrl+S save  /  Ctrl+L load  /  N tool  /  U mode  /  V view  /  M flags  /  F2 build by a design, or ask for one in words (Shift+F2 keep what you built as one)  /  F12 shot\n\
             shared worlds: 4 hold a plot (Shift+4 for good, again twice let go)  /  5 let someone build in it  /  6 lock what is yours  /  7 give building on your tile (Shift+7 open it to all)  /  Shift+Z take back  /  Enter talk",
        ),
        text(14.0),
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.9)),
        Node { padding: UiRect::axes(px(6.0), px(4.0)), ..default() },
        legible(),
    );
    let corner = Node { position_type: PositionType::Absolute, bottom: px(10.0), left: px(12.0), flex_direction: FlexDirection::Column, row_gap: px(8.0), ..default() };
    commands.spawn((corner, children![beside::sayings_text(), help]));
    // A mark at the middle of the view.
    commands.spawn((Text::new("+"), text(22.0), TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6)), Node { position_type: PositionType::Absolute, top: percent(50.0), left: percent(50.0), margin: UiRect { left: px(-6.0), top: px(-14.0), ..default() }, ..default() }));
}

fn grab_the_mouse(mut cursor: Query<&mut CursorOptions, With<PrimaryWindow>>, buttons: Res<ButtonInput<MouseButton>>, keys: Res<ButtonInput<KeyCode>>) {
    let Ok(mut cursor) = cursor.single_mut() else { return };
    if buttons.just_pressed(MouseButton::Left) {
        cursor.grab_mode = CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if keys.just_pressed(KeyCode::Escape) {
        cursor.grab_mode = CursorGrabMode::None;
        cursor.visible = true;
    }
}

/// The two sizes, smallest first.
fn sizes() -> [f32; 2] {
    SIZES.map(|(_, h)| h)
}

/// Bundled resources for world editing (`B` sculpt, `P` place element, `K` chop, `G` carry) to keep
/// Bevy's system parameter count compact.
/// Available player-made character `.wasm` modules (`WORLD_PLAN.md`, phase L) cycled with `J`:
/// yourself, then each module in turn, then yourself again.
#[derive(Resource, Default)]
struct CharacterPalette {
    modules: Vec<String>,
    /// The place in the ring (0 yourself, `i + 1` the `i`th module) last refused, and what the
    /// player was then: the next `J` goes on from it rather than asking it again.
    refused: Option<(usize, Option<String>)>,
}

impl CharacterPalette {
    /// The place in the ring after the player's, who is `current` (a module, or yourself).
    fn next(&self, current: Option<&str>) -> usize {
        let ring = self.modules.len() + 1;
        let here = match current {
            None => 0,
            Some(m) => self.modules.iter().position(|x| x == m).map_or(ring - 1, |i| i + 1),
        };
        let from = match &self.refused {
            Some((at, was)) if was.as_deref() == current => *at,
            _ => here,
        };
        (from + 1) % ring
    }
}

impl CharacterPalette {
    fn discover(root: &Path, extra: &[PathBuf]) -> CharacterPalette {
        let mut modules = Vec::new();
        let mut push_path = |p: &Path| {
            let rel = modules::relative_to_root(&p.to_string_lossy(), root);
            if !modules.contains(&rel) {
                modules.push(rel);
            }
        };
        for p in extra {
            if p.is_file() {
                push_path(p);
            }
        }
        if let Ok(rd) = std::fs::read_dir(root.join("characters/modules")) {
            let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.extension().and_then(|e| e.to_str()) == Some("wasm")).collect();
            entries.sort();
            for p in entries {
                push_path(&p);
            }
        }
        if let Ok(rd) = std::fs::read_dir(root.join("made/characters")) {
            let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path().join("character.wasm")).filter(|p| p.is_file()).collect();
            entries.sort();
            for p in entries {
                push_path(&p);
            }
        }
        CharacterPalette { modules, refused: None }
    }
}

#[derive(SystemParam)]
struct EditCtx<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    preview: ResMut<'w, PreviewAssets>,
    sculpt: ResMut<'w, Sculpt>,
    place: ResMut<'w, PlaceMode>,
    refine: ResMut<'w, refine::Refine>,
    build: ResMut<'w, build::Build>,
    characters: ResMut<'w, CharacterPalette>,
    carry: ResMut<'w, CarryState>,
    live: ResMut<'w, LiveScene>,
    world: NonSendMut<'w, Live>,
    trial: Option<ResMut<'w, trial::Trial>>,
}

impl EditCtx<'_> {
    /// Asks the world for `action` as the player; what came of it is said.
    fn apply(&mut self, player: &mut Player, action: live::Action) -> Outcome {
        let id = self.sculpt.player_id.clone();
        let outcome = self.world.0.apply(Actor { id: &id, body: &mut player.body }, action);
        if let Some(said) = outcome.said()
            && !said.is_empty()
        {
            player.say(said);
        }
        outcome
    }

    /// Shows the element `id`, which the world has the player carry, in their hands, to be aimed.
    fn take_up(&mut self, player: &Player, id: u32) {
        let world: &World = &self.world.0;
        let (Some(pl), Some(phys)) = (world.find(id), world.physics_of(id)) else { return };
        let physics = world.carry_physics(id).map_or(phys, |whole| plateau_engine::cut::ObjectPhysics { world_mass_kg: whole.world_mass_kg, ..phys });
        let posed = world.whole_scene(id).and_then(|sc| scene::Posed::new(&sc, pl.transform().rot, &mut self.meshes));
        let held = world.held_by(&self.sculpt.player_id);
        let hold = held.as_ref().and_then(|h| h.hold);
        // Changed in the hand, it is held as it was.
        let was = self.carry.held.as_ref();
        let working = hold.is_some() && !world.edges_in_hand(&self.sculpt.player_id).is_empty() && was.is_none_or(|w| w.working || w.hold.is_none());
        self.carry.held = Some(CarriedItem {
            name: world.element_name(id),
            scale: pl.scale,
            physics,
            speed_factor: world.carry_speed_factor(&self.sculpt.player_id, player.body.size),
            yaw: player.body.yaw,
            pitch: 0.0,
            flat: CarriedItem::is_rot_horizontal(pl.transform().rot),
            aim: None,
            there: Ok(Vec3::ZERO),
            asked: None,
            posed,
            with: held.map_or_else(Vec::new, |h| h.with),
            hold,
            working,
        });
    }

    /// Puts the carried object back where it was picked up (saying so if `say`).
    fn cancel_carry(&mut self, player: &mut Player, say: bool) {
        if self.carry.held.take().is_none() {
            return;
        }
        let id = self.sculpt.player_id.clone();
        let outcome = self.world.0.apply(Actor { id: &id, body: &mut player.body }, live::Action::Return);
        if say && let Some(said) = outcome.said() {
            player.say(said);
        }
    }

    /// Sets the carried object down at `aim_world` as it is held (turned, tilted, flat or upright),
    /// as solid walkable geometry. Whether it was.
    fn drop_carried_at(&mut self, aim_world: [f64; 3], player: &mut Player) -> bool {
        let Some(item) = &self.carry.held else { return false };
        let tf = item.target_transform(aim_world);
        let done = self.apply(player, live::Action::Drop { pos: tf.pos, rot: tf.rot }).is_done();
        if done {
            self.carry.held = None;
        }
        done
    }
}

/// Shows a placed element's scene layer changes (`World::take_changes`): every layer is drawn
/// whole (a promoted element's solid is in it, carved; the chunks do not draw it).
fn show_layers(commands: &mut Commands, meshes: &mut Assets<Mesh>, visuals: &mut SceneVisuals, world: &SceneWorld, layers: Vec<LayerChange>) {
    // Where each stood as it was made: moved since, that says from where.
    let since: Vec<_> = (0..layers.len())
        .map(|k| match &layers[k] {
            LayerChange::Spawn { owner, .. } => layers[k + 1..].iter().find_map(|c| match c {
                LayerChange::Moved { owner: o, from, .. } if o == owner => Some(*from),
                _ => None,
            }),
            _ => None,
        })
        .collect();
    for (change, since) in layers.into_iter().zip(since) {
        match change {
            LayerChange::Spawn { owner, scene } => {
                scene::spawn_layer(commands, meshes, visuals, owner, &scene, world, since.or_else(|| world.layer_at(owner)));
            }
            LayerChange::Despawn { owner } => scene::despawn_layer(commands, visuals, owner),
            LayerChange::DespawnAllPlaced => scene::despawn_placed_layers(commands, visuals),
            LayerChange::Moved { owner, from, to, ticked } => visuals.set_layer_reloc(owner, from, to, ticked),
        }
    }
}

/// Shows what the world changed this frame, after its clock ran (`step`): the new SDF to the
/// chunks, the elements' layers, and what the player is told. What the clock moved is drawn between
/// its last two ticks (`scene::Motion`), and so is who rides it, and the eye of who sits in it.
#[allow(clippy::too_many_arguments)]
fn show_world_changes(
    mut commands: Commands,
    time: Res<Time>,
    mut live: ResMut<LiveScene>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut visuals: ResMut<SceneVisuals>,
    mut chunks: ResMut<Chunks>,
    mut world: NonSendMut<Live>,
    mut player: ResMut<Player>,
    sculpt: Res<Sculpt>,
) {
    hang::at("showing changes (show_world_changes)");
    visuals.go_on(time.delta_secs());
    if let Some(shared) = world.0.shared_mut() {
        let (said, let_go) = shared.news();
        for said in said {
            player.say(said);
        }
        if let_go {
            live.working = None;
            live.worked_axes.clear();
        }
    }
    let world: &mut World = &mut world.0;
    let changes = world.take_changes();
    for (composed, inv) in changes.composed {
        chunks.set_composed(composed, &inv);
    }
    show_layers(&mut commands, &mut meshes, &mut visuals, &world.scene, changes.layers);
    for said in changes.said {
        player.say(said);
    }
    // What the scripts of a shared world did to players: to this one, here.
    for told in changes.told.into_iter().filter(|t| t.player == sculpt.player_id) {
        apply_side_effects(&mut player, &Applied { impulse: told.impulse, said: told.said, ..Applied::default() });
    }
    visuals.falls_shown(changes.falls, &world.falling, &|id| world.find(id).map(|pl| pl.transform()));
    visuals.moves_shown(world.clock, world.tick_fraction());
    visuals.oars = world.oars_aside(player.body.feet.map(|c| c as f32), OARS_SEEN);
    // Riding what is drawn moving, the eye goes with it as it is drawn, not eased (an eye eased up a
    // step at a time fell behind a climbing quadcopter and caught up by jumps).
    player.riding = riding(world, &sculpt.player_id, &player.body, &visuals);
    if let Some(shift) = player.riding {
        player.eye = Some(shift.point(player.body.eye()));
    }
}

/// What `body` goes with (sits in, works on foot, or stands on) where that is drawn elsewhere than
/// the world has it (between the clock's ticks, falling, bobbing), and how it is drawn moved.
fn riding(world: &World, player: &str, body: &Body, visuals: &SceneVisuals) -> Option<scene::Shift> {
    if let Some((on, _)) = world.seat_of(player).or_else(|| world.work_of(player)) {
        return visuals.shown_from(on, world.find(on)?.transform());
    }
    if body.seat.is_some() || body.on.is_none() || !visuals.any_moved() {
        return None;
    }
    match world.standing_on(body.feet, body.size) {
        // Who stands on what bobs has been carried up and down with it already (`animate`): only from
        // there are they drawn moved (hand test, G4: a tiny's figure bobbed twice as far as the log).
        Some(live::Mover::Element(id)) => visuals.shown_from(id, world.bobbed(id)?),
        _ => None,
    }
}

/// How far off an oar in something is seen to be.
const OARS_SEEN: f32 = 40.0;

/// What the player asks this frame, and from where they look: for the modes' handlers.
#[derive(Clone, Copy)]
struct Asking<'a> {
    keys: &'a ButtonInput<KeyCode>,
    buttons: &'a ButtonInput<MouseButton>,
    scroll: &'a AccumulatedMouseScroll,
    time: &'a Time,
    /// The mouse is held by the window.
    grabbed: bool,
    ctrl: bool,
    /// Where rays from the crosshair start, and their way.
    pivot: [f64; 3],
    dir: [f32; 3],
    psize: f32,
    /// How far the player reaches, in the units a plain body's height is (`Body::reach_distance`
    /// over three): a made character with a long reach sculpts, places, chops and grabs further.
    reach: f32,
    /// Sculpting, placing or carrying.
    tool_active: bool,
}

/// What the Gallery (ISLAND_PLAN.md, I4) says of the element `id` is made of: its entry by the
/// hash of its module's bytes, its author, license and where it came from; or that it is in none.
fn gallery_line(world: &World, id: u32) -> String {
    use plateau_engine::gallery::Gallery;
    let Some(pl) = world.find(id) else { return format!("#{id} is gone") };
    let Some(sha) = world.catalog.sha256_of(&pl.module) else { return format!("{} is not loaded", pl.module) };
    match Gallery::at(&world.root).manifest(sha) {
        Ok(m) => {
            let from = match &m.lineage.parent {
                Some(p) => {
                    let parent = Gallery::at(&world.root).manifest(p).map_or_else(|_| p[..12].to_string(), |pm| pm.authored.name);
                    format!(", a {} of {parent}", m.lineage.relation.name())
                }
                None => String::new(),
            };
            format!(
                "Gallery: {} ({}) by {}, {}, reuse: {}{from}; `plateau gallery inspect {}`",
                m.authored.name,
                &sha[..12],
                m.authored.author,
                m.authored.license,
                m.authored.reuse.name(),
                &sha[..12]
            )
        }
        Err(_) => format!("{} ({}) is not in the Gallery: `plateau gallery publish {}` keeps it", world.element_name(id), &sha[..12], pl.module),
    }
}

/// Read the committed form without waking the element or interpreting its private state,
/// and what the wake it waits for would do to the world as it is, `solo` (the window's player,
/// where they stand) counted as the scheduler counts them (`World::reading`).
fn element_reading(world: &mut World, id: u32, solo: Option<(&str, &plateau_engine::body::Body)>) -> Option<String> {
    use plateau_engine::live::lives::Next;
    let r = world.reading(id, solo)?;
    let record = world.life(id)?;
    let next = match r.next {
        Next::Retry(t) => format!("retry at {t}"),
        Next::Stopped => "stopped".into(),
        Next::Wake(t) => format!("next wake at {t}"),
        Next::Paused(t) => format!("paused since tick {t}: Shift+0 lets it go on"),
        Next::Watching => "watching water".into(),
        Next::Asleep => "asleep".into(),
    };
    // Its stage and age, then a later callback that kept the stage, if any.
    let age = world.clock.saturating_sub(r.born);
    let mut reading = format!("{} - {} since tick {}, {age} ticks old", world.element_name(id), r.stage, r.since);
    if r.updated != r.since {
        let ago = world.clock.saturating_sub(r.updated);
        reading.push_str(&format!(", updated {ago} ticks ago (tick {})", r.updated));
    }
    reading.push_str(&format!(", {next}"));
    // What its probes sense now, by kind: water, then occupied space.
    for (occupied, yes, no) in [(false, "wet", "dry"), (true, "space taken", "space clear")] {
        let read: Vec<bool> = r.probes.iter().filter(|p| p.0 == occupied).filter_map(|p| p.1).collect();
        let n = read.iter().filter(|v| **v).count();
        match (read.len(), n) {
            (0, _) => {}
            (all, n) if n == all => reading.push_str(&format!(", now {yes}")),
            (_, 0) => reading.push_str(&format!(", now {no}")),
            (all, n) => reading.push_str(&format!(", now {n} of {all} {yes}")),
        }
    }
    let unread = r.probes.iter().filter(|p| p.1.is_none()).count();
    if unread > 0 {
        reading.push_str(&format!(", {unread} unread"));
    }
    if let Some(site) = record.immersion {
        reading.push_str(if site.wet { ", last reading wet" } else { ", last reading dry" });
        if let Some(at) = site.check_at {
            reading.push_str(&format!(", water check at {at}"));
        }
    }
    match &r.then {
        Some(Ok(_)) if r.thirsts => reading.push_str(&r.held().map_or(String::new(), |why| format!(", {why}"))),
        Some(Ok(stage)) if *stage == r.stage => reading.push_str(&format!(", then stays {stage}")),
        Some(Ok(stage)) => reading.push_str(&format!(", then {stage}")),
        // Parked, it waits for nothing: a step out of its room, or a second failure.
        Some(Err(why)) if r.next == Next::Stopped => reading.push_str(&format!(", refused: {}", why.trim_end_matches('.'))),
        Some(Err(why)) => reading.push_str(&format!(", waits: {}", why.trim_end_matches('.'))),
        None => {}
    }
    if let Ok(anchors) = world.body_anchors(id) {
        match anchors.len() {
            0 => {}
            1 => {
                let (&key, at) = anchors.first_key_value()?;
                reading.push_str(&format!(", anchor #{key} at y = {}", length(at[1])));
            }
            n => reading.push_str(&format!(", {n} anchors")),
        }
    }
    if let Some(bounds) = world.bounds(id) {
        reading.push_str(&format!(", {}", bounds.told()));
    }
    Some(reading)
}

/// `I` measures a site and saves it. `Shift+I` only reads the element at the crosshair: its state,
/// and its Gallery entry.
fn measure_site(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let Asking { keys, ctrl, pivot, dir, psize, .. } = *a;
    if !ctrl && keys.just_pressed(KeyCode::KeyI) {
        if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
            let me = ctx.sculpt.player_id.clone();
            let Some((id, _)) = aimed_element(ctx, a, a.reach * 10.0) else { return player.say("aim at an element to read it (Shift+I)") };
            let reading = element_reading(&mut ctx.world.0, id, Some((&me, &player.body)));
            let entry = gallery_line(&ctx.world.0, id);
            return player.say(reading.map_or(entry.clone(), |r| format!("{r}\n{entry}")));
        }
        ctx.world.0.finish_all_falls(None);
        let reach = a.reach * 45.0;
        let measured = {
            let mut combined = ctx.world.0.combined();
            match body::look(&mut combined, pivot, dir, psize, reach).ok().flatten() {
                Some(hit) => {
                    let normal = surface_normal(&mut combined, hit, psize).unwrap_or([0.0, 1.0, 0.0]);
                    let probe = SiteProbe {
                        target: [hit[0] as f32, hit[1] as f32, hit[2] as f32],
                        normal,
                        from: Some([pivot[0] as f32, pivot[1] as f32, pivot[2] as f32]),
                        size: psize,
                    };
                    Some(SiteContext::measure(&mut combined, &probe))
                }
                None => None,
            }
        };
        match measured {
            None => player.say("aim at a surface or opening to measure a site (I)"),
            Some(Err(e)) => player.say(format!("site measure failed: {e}")),
            Some(Ok(mut site)) => {
                site.area = ctx.world.0.area_name.clone();
                site.near = ctx.world.0.neighbourhood(&site);
                let summary = site.summary();
                ctx.place.last_site = Some(site.clone());
                let stem = ctx
                    .sculpt
                    .save_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("world");
                let since = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let sites_dir = ctx
                    .sculpt
                    .save_path
                    .parent()
                    .and_then(|p| p.parent())
                    .unwrap_or_else(|| std::path::Path::new("target"))
                    .join("sites");
                let site_path = sites_dir.join(format!("{stem}-{since}.site"));
                let world_path = site_path.with_extension("plateau");
                let snapshot = ctx.world.0.sealed_save().and_then(|save| save.save(&world_path));
                match (site.save(&site_path), snapshot) {
                    (Ok(()), Ok(())) => {
                        println!("site: {summary}");
                        for line in &site.near {
                            println!("  near: {line}");
                        }
                        println!("saved: {} (+ {})", site_path.display(), world_path.display());
                        println!(
                            "make an element for it:\n  cargo run --release -p plateau-make --bin plateau -- make-element \"<words>\" --site {} --save {} --place",
                            site_path.display(),
                            ctx.sculpt.save_path.display()
                        );
                        let short = site_path.file_name().and_then(|s| s.to_str()).unwrap_or("site");
                        player.say(format!("site: {summary} (saved {short})"));
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        eprintln!("site save failed: {e}");
                        player.say(format!("site: {summary} (save failed: {e})"));
                    }
                }
            }
        }
    }

}

/// `B` mode: brush shape, material and size; strokes on the terrain or on a placed element.
fn sculpt_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let Asking { keys, buttons, scroll, time, grabbed, ctrl, pivot, dir, psize, .. } = *a;
    if ctx.sculpt.active {
        if keys.just_pressed(KeyCode::Tab) {
            ctx.sculpt.preset = ctx.sculpt.preset.next();
            player.say(format!("brush: {}", ctx.sculpt.preset.name()));
        }
        if !ctrl && keys.just_pressed(KeyCode::KeyR) {
            ctx.sculpt.next_material();
            player.say(format!("material: {}", ctx.sculpt.material().name()));
        }
        if scroll.delta.y > 0.0 || keys.just_pressed(KeyCode::BracketRight) {
            ctx.sculpt.adjust_radius(1.18);
        } else if scroll.delta.y < 0.0 || keys.just_pressed(KeyCode::BracketLeft) {
            ctx.sculpt.adjust_radius(1.0 / 1.18);
        }
        let reach = a.reach * 40.0;
        let (hit, normal) = {
            let mut combined = ctx.world.0.combined();
            let hit = body::look(&mut combined, pivot, dir, psize, reach).ok().flatten();
            let normal = hit.map(|h| surface_normal(&mut combined, h, psize).unwrap_or([0.0, 1.0, 0.0]));
            (hit, normal)
        };
        ctx.sculpt.aim = hit.zip(normal);
        // Sculpting straight onto a placed scene element (promoted or not) keeps the stroke in its own
        // frame, so a carved tunnel travels with it when it is chopped or carried; anything else goes on
        // the terrain. Ask the exact surface at the point hit so a nearby piece's wider AABB (e.g. a
        // fallen trunk behind a stump) never hijacks a stroke aimed at the stump or the grass beside it.
        let h32 = hit.unwrap_or_default().map(|c| c as f32);
        let target = match ctx.world.0.scene_element_at(h32, psize) {
            Some(id) if hit.is_some() => SculptTarget::Element(id),
            _ => SculptTarget::Terrain { aimed: None },
        };
        ctx.sculpt.carved = ctx.sculpt.aim.and_then(|(h, n)| {
            let edit = ctx.sculpt.edit_on(target, Op::Carve, psize, h, n);
            ctx.world.0.stroke_shown(&ctx.sculpt.player_id, psize, &edit, h32, ctx.sculpt.tool, target)
        });
        let add_just = buttons.just_pressed(MouseButton::Left);
        let carve_just = buttons.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::KeyX);
        let add_held = buttons.pressed(MouseButton::Left);
        let carve_held = buttons.pressed(MouseButton::Right) || keys.pressed(KeyCode::KeyX);
        if !add_held && !carve_held {
            ctx.sculpt.hold_timer = 0.0;
            ctx.sculpt.last_stamp = None;
        } else {
            ctx.sculpt.hold_timer = (ctx.sculpt.hold_timer - time.delta_secs()).max(0.0);
        }
        if grabbed && let Some((h, n)) = ctx.sculpt.aim {
            let click_op = if add_just {
                Some(Op::Add)
            } else if carve_just {
                Some(Op::Carve)
            } else {
                None
            };
            let hold_op = if click_op.is_none() && ctx.sculpt.hold_timer <= 0.0 {
                if add_held {
                    Some(Op::Add)
                } else if carve_held {
                    Some(Op::Carve)
                } else {
                    None
                }
            } else {
                None
            };
            if let Some(op) = click_op.or(hold_op) {
                let edit = ctx.sculpt.make_edit(op, psize, h, n);
                let spacing_ok = click_op.is_some()
                    || ctx.sculpt.last_stamp.is_none_or(|prev| {
                        let d2 = (0..3).map(|a| (edit.center[a] - prev[a]).powi(2)).sum::<f32>();
                        let min_step = ctx.sculpt.radius(psize) * 0.45;
                        d2 >= min_step * min_step
                    });
                if spacing_ok {
                    let edit = ctx.sculpt.edit_on(target, op, psize, h, n);
                    let tool = ctx.sculpt.tool;
                    match ctx.apply(player, live::Action::Sculpt { edit, hit: h32, tool, target }) {
                        Outcome::Done(_) => {
                            ctx.sculpt.last_stamp = Some(edit.center);
                            ctx.sculpt.hold_timer = if click_op.is_some() { 0.25 } else { 0.14 };
                        }
                        Outcome::Denied(_) => ctx.sculpt.hold_timer = 0.35,
                        Outcome::Unchanged(_) => {}
                    }
                }
            }
        }
    }

}

/// `P` mode: the palette, turning and scaling, fitting to an opening (`O`), placing and removing.
fn place_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let Asking { keys, buttons, scroll, grabbed, ctrl, pivot, dir, psize, .. } = *a;
    if ctx.place.active {
        if keys.just_pressed(KeyCode::Tab) {
            ctx.place.next_element();
            if let Some(el) = ctx.place.current() {
                let kind = if el.is_sdf() { "SDF" } else { "Scene" };
                player.say(format!("element: {} [{kind}]", el.name));
            }
        }
        if !ctrl && keys.just_pressed(KeyCode::KeyR) {
            ctx.place.turn(-std::f32::consts::FRAC_PI_6 * 0.5); // -15 deg
        }
        if keys.just_pressed(KeyCode::KeyT) {
            ctx.place.turn(std::f32::consts::FRAC_PI_6 * 0.5); // +15 deg
        }
        if scroll.delta.y > 0.0 || keys.just_pressed(KeyCode::BracketRight) {
            ctx.place.adjust_scale(1.15, psize);
        } else if scroll.delta.y < 0.0 || keys.just_pressed(KeyCode::BracketLeft) {
            ctx.place.adjust_scale(1.0 / 1.15, psize);
        }
        ctx.place.ask_most(&ctx.world.0);
        let reach = a.reach * 45.0;
        let aim_hit = ctx.place.current().cloned().and_then(|el| ctx.world.0.aimed_for(&el, pivot, dir, psize, reach));
        ctx.place.aim = aim_hit;
        ctx.place.ask_stand(&mut ctx.world.0, psize, false);

        // `O`: auto-fit / snap selected element to aimed carved opening (or its authored `element.site`).
        if !ctrl && keys.just_pressed(KeyCode::KeyO)
            && let Some(elem) = ctx.place.current().cloned()
        {
            if elem.kinds.iter().any(|d| d.mounts_at_anchor()) {
                ctx.place.fitted = aimed_element(ctx, a, reach).and_then(|(id, hit)| {
                    place::anchor_snap(&ctx.world.0, id, hit, &elem.module, ctx.place.yaw, ctx.place.placement_scale(psize))
                });
                return match &ctx.place.fitted {
                    Some(snap) => player.say(format!("{} — click to place, then press 3 on the deck and 3 on its support", snap.summary)),
                    None => player.say("aim at an intact element with an anchor (O)"),
                };
            }
            let cavity_attempt = aim_hit.map(|(h, n)| {
                let probe = SiteProbe {
                    target: [h[0] as f32, h[1] as f32, h[2] as f32],
                    normal: n,
                    from: Some([pivot[0] as f32, pivot[1] as f32, pivot[2] as f32]),
                    size: psize,
                };
                let world: &mut World = &mut ctx.world.0;
                let site = SiteContext::measure(&mut world.combined(), &probe);
                site.and_then(|s| {
                    let fitted = fit_to_site(&mut world.region, &world.scene, &s, &elem, 1)?;
                    Ok((s, fitted))
                })
            });
            match cavity_attempt {
                Some(Ok((site, Ok(fitted)))) => {
                    let summary = site.summary();
                    let opening = Opening { target: site.target, normal: site.normal, size: site.size };
                    let rim = fitted.rim;
                    ctx.place.last_site = Some(site);
                    ctx.place.fitted = Some(FittedSnap {
                        module: elem.module.clone(),
                        transform: fitted.tf,
                        summary: summary.clone(),
                        opening: Some(opening),
                        params: fitted.params,
                        turns: false,
                    });
                    player.say(format!(
                        "fitted {} ({} to {} into rim) — LMB to place",
                        elem.name,
                        length(rim.least),
                        length(rim.most)
                    ));
                }
                // Aimed at a wall, not an opening: what has a flat back (a sign, a shelf) hangs
                // where it was aimed, its back on the wall (`fit::wall_fit`), as the site's frame
                // has it: facing out of the wall, upright.
                Some(Ok((site, Err(_)))) if site.cavity.is_none() && !elem.is_sdf() => {
                    let world: &mut World = &mut ctx.world.0;
                    match wall_fit(&mut world.region, &world.scene, &elem.preview_scene, site.frame, psize) {
                        Ok(Ok(())) => {
                            ctx.place.fitted = Some(FittedSnap {
                                module: elem.module.clone(),
                                transform: site.frame,
                                summary: format!("hung on the wall: {}", site.summary()),
                                opening: None,
                                params: Vec::new(),
                                turns: false,
                            });
                            player.say(format!("hung {} on the wall — LMB to place", elem.name));
                        }
                        Ok(Err(why)) => {
                            ctx.place.fitted = None;
                            player.say(format!("cannot fit or hang {} here: {why}", elem.name));
                        }
                        Err(e) => {
                            ctx.place.fitted = None;
                            player.say(format!("wall check failed: {e}"));
                        }
                    }
                }
                // Aimed at an opening it cannot fit: why, never a snap elsewhere. (Snapped to the
                // site it was made for, a round door showed that site's "round opening" over a
                // square one it was aimed at; played by hand, 2026-11-28.)
                Some(Ok((_, Err(why)))) => {
                    ctx.place.fitted = None;
                    player.say(format!("cannot fit {}: {why}", elem.name));
                }
                Some(Err(e)) => {
                    ctx.place.fitted = None;
                    player.say(format!("fit measure failed: {e}"));
                }
                // Aimed at nothing: if it was made for a site of its own (`element.site` beside
                // its `.wasm`), it is snapped there.
                None => {
                    let authored = ctx.place.element_site_path(&elem.module, &ctx.world.0.root).and_then(|p| SiteContext::load(&p).ok());
                    if let Some(saved_site) = authored {
                        let summary = saved_site.summary();
                        ctx.place.fitted = Some(FittedSnap {
                            module: elem.module.clone(),
                            transform: saved_site.frame,
                            summary,
                            opening: saved_site.cavity.is_some().then_some(Opening { target: saved_site.target, normal: saved_site.normal, size: saved_site.size }),
                            params: saved_site.params(),
                            turns: false,
                        });
                        player.say(format!("snapped {} to the site it was made for — LMB to place", elem.name));
                    } else {
                        ctx.place.fitted = None;
                        player.say("aim at a carved opening to auto-fit (O)");
                    }
                }
            }
        }

        if grabbed && buttons.just_pressed(MouseButton::Left)
            && let Some(elem) = ctx.place.current().cloned()
        {
            let fitted_snap = ctx.place.fitted.clone().filter(|s| s.module == elem.module);
            ctx.place.ask_stand(&mut ctx.world.0, psize, true);
            if let Some(why) = ctx.place.why_not(psize) {
                let why = why.to_string();
                return player.say(why);
            }
            let placement = if let Some(snap) = fitted_snap {
                Some((snap.transform.pos, 0.0, Some(snap.transform.rot), snap.transform.scale, snap.opening, snap.params))
            } else {
                // As its ghost stands: turned with the ground, if it is.
                ctx.place.aimed(psize).map(|(_, tf)| {
                    let turned = !plateau_engine::compose::quat_is_yaw_only(tf.rot);
                    (tf.pos, ctx.place.yaw, turned.then_some(tf.rot), tf.scale, None, Vec::new())
                })
            };
            if let Some((at, yaw, rot, scale, opening, params)) = placement {
                let was_fitted = opening.is_some();
                // What opens the ground (a lake, a river: phase S) is laid with its water below the
                // lowest the ground is about it, wherever it was aimed.
                let place = if !was_fitted && elem.compiled.opens() {
                    ctx.world.0.lay_open(&elem.module, at[0], at[2], yaw, scale, params)
                } else {
                    Ok(live::Action::Place { module: elem.module.clone(), pos: at, yaw, rot, scale, fitted: was_fitted, opening, seed: None, params })
                };
                match place {
                    Ok(place) => {
                        if ctx.apply(player, place).is_done() {
                            ctx.place.placed();
                        }
                    }
                    Err(why) => player.say(why),
                }
            }
        }

        if grabbed && (buttons.just_pressed(MouseButton::Right) || keys.just_pressed(KeyCode::KeyX)) {
            match raycast_placed_id(ctx, pivot, dir, a.psize, reach, false) {
                Some(id) => {
                    ctx.apply(player, live::Action::Remove { id });
                }
                None => player.say("aim at a placed element to remove it"),
            }
        }
    }

}

/// Nearest placed element hit along `(pivot, dir)` within `reach`, checking both scene and SDF layers.
fn raycast_placed_id(ctx: &mut EditCtx<'_>, pivot: [f64; 3], dir: [f32; 3], size: f32, reach: f32, exact_surface: bool) -> Option<u32> {
    raycast_placed_hit(ctx, pivot, dir, size, reach, exact_surface).map(|(id, _)| id)
}

fn raycast_placed_hit(ctx: &mut EditCtx<'_>, pivot: [f64; 3], dir: [f32; 3], size: f32, reach: f32, exact_surface: bool) -> Option<(u32, f32)> {
    let piv32 = pivot.map(|c| c as f32);
    let scene_hit = if exact_surface {
        ctx.world.0.scene.raycast_placed_surface(piv32, dir, reach).map(|(o, t, _)| (o, t)).or_else(|| ctx.world.0.scene.raycast_placed_owner(piv32, dir, reach))
    } else {
        ctx.world.0.scene.raycast_placed_owner(piv32, dir, reach)
    };
    let sdf_hit = ctx.world.0.raycast_placed_sdf(pivot, dir, size, reach);
    match (scene_hit, sdf_hit) {
        (Some((x, tx)), Some((y, ty))) => Some(if tx <= ty { (x, tx) } else { (y, ty) }),
        (Some(h), None) | (None, Some(h)) => Some(h),
        (None, None) => None,
    }
}

/// The placed element aimed at within `reach`, and where on it.
fn aimed_element(ctx: &mut EditCtx<'_>, a: &Asking<'_>, reach: f32) -> Option<(u32, [f32; 3])> {
    let piv32 = a.pivot.map(|c| c as f32);
    let (id, t) = raycast_placed_hit(ctx, a.pivot, a.dir, a.psize, reach, true)?;
    Some((id, [0, 1, 2].map(|k| piv32[k] + a.dir[k] * t)))
}

/// `0`: ask for a retry of the failed wake on the placement in view. `Shift+0`: hold what lives there
/// as it is, or let it go on.
fn retry_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    if a.ctrl || !a.keys.just_pressed(KeyCode::Digit0) || ctx.carry.is_carrying() {
        return;
    }
    let Some((id, _)) = aimed_element(ctx, a, a.reach * 10.0) else {
        return player.say("aim at an element you own to retry a failed wake (0), or to pause it (Shift+0)");
    };
    let Some(record) = ctx.world.0.life(id) else {
        return player.say("this element has no scheduled behaviour");
    };
    let action = if a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        live::Action::Pause { id, paused: record.paused.is_none() }
    } else {
        live::Action::Reactivate { id, generation: record.generation }
    };
    ctx.apply(player, action);
}

/// `6`: what is aimed at, one's own, locked or let be (V): locked, no one else moves, carries or
/// cuts it. Another's thing on one's land: notice given on it, and once that has run out it is sent
/// back to them (`Shift+6` takes the notice back). What stands in a route anyone moves aside.
fn lock_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    if a.ctrl || !a.keys.just_pressed(KeyCode::Digit6) || ctx.carry.is_carrying() {
        return;
    }
    let Some((id, _)) = aimed_element(ctx, a, a.reach * 10.0) else {
        return player.say("aim at a thing of yours to lock it or let it be, or at another's on your land to give notice (6)");
    };
    // What stands in a river's channel or on a path anyone moves aside, locked or not (V).
    if ctx.world.0.in_routes_way(id) {
        ctx.apply(player, live::Action::Clear { id });
        return;
    }
    let world = &ctx.world.0;
    let me = ctx.sculpt.player_id.as_str();
    let shift = a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let action = match (world.owner_of(id), world.notice_on(id)) {
        (Some(o), _) if o == me => live::Action::Lock { id, locked: !world.is_locked(id) },
        (_, Some(n)) if n.by == me && shift => live::Action::Notice { id, given: false },
        (_, Some(n)) if n.by == me && world.notice_left(n) > 0.0 => {
            let left = (world.notice_left(n) / 60.0).ceil();
            return player.say(format!("notice runs {left:.0} min more, then 6 sends it back (Shift+6 takes the notice back)"));
        }
        (_, Some(n)) if n.by == me => live::Action::SendBack { id },
        _ => live::Action::Notice { id, given: true },
    };
    ctx.apply(player, action);
}

/// `8`: the first of what was sent back to one put down again where one aims to place (or before
/// one's feet).
fn put_back_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    if a.ctrl || !a.keys.just_pressed(KeyCode::Digit8) || ctx.carry.is_carrying() {
        return;
    }
    let me = ctx.sculpt.player_id.clone();
    let Some(first) = ctx.world.0.returned_to(&me).first() else { return player.say("nothing was sent back to you (8 puts it down again)") };
    let id = first.id;
    let feet = player.body.feet.map(|c| c as f32);
    let (s, c) = player.body.yaw.sin_cos();
    let ahead = 1.5 * player.body.size;
    let pos = ctx.place.aim.map_or([feet[0] - s * ahead, feet[1], feet[2] - c * ahead], |(p, _)| p.map(|c| c as f32));
    ctx.apply(player, live::Action::PutBack { id, pos, yaw: player.body.yaw });
}

/// `9`: the tile one stands on claimed as it stands (V: making a tile), or, one's own, whom one
/// looks at made its owner beside one; `Shift+9`: one's share given back.
fn claim_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    if a.ctrl || !a.keys.just_pressed(KeyCode::Digit9) {
        return;
    }
    let tile = plateau_engine::rules::tile_of_point(player.body.feet.map(|c| c as f32));
    if a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) {
        ctx.apply(player, live::Action::Unclaim { tile });
        return;
    }
    // On a tile of one's own, whom one looks at made an owner beside one.
    let me = ctx.sculpt.player_id.clone();
    let mine = ctx.world.0.rules.area_policy(tile).is_some_and(|t| t.is_owner(&me));
    let looked = ctx.world.0.shared().and_then(|s| beside::looked_at(s.others().map(|(who, b)| (who.as_str(), b.eye())), a.pivot, a.dir).map(str::to_string));
    match (mine, looked) {
        (true, Some(who)) => ctx.apply(player, live::Action::Rule { land: live::Land::Tile(tile), change: live::RuleChange::Owner { who, may: true } }),
        _ => ctx.apply(player, live::Action::Claim { tile }),
    };
}

/// `3`: ties what is aimed at to what is aimed at next (or to the ground), by a kind of relation
/// their modules declare (phase O: a rope to a boat, a crank to a lantern), fixed where each was
/// aimed at; aimed at nothing, lets go. `Shift+3`: unties the first declared relation of what is
/// aimed at.
fn tie_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let keys = a.keys;
    if a.ctrl || !keys.just_pressed(KeyCode::Digit3) || ctx.carry.is_carrying() {
        return;
    }
    let reach = a.reach * 10.0;
    let aimed = aimed_element(ctx, a, reach);
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if shift {
        ctx.carry.tying = None;
        let Some((id, _)) = aimed else { return player.say("aim at what to untie (Shift+3)") };
        let node = plateau_engine::graph::Node::Element(id);
        let first = ctx.world.0.graph.declared_of(&node).next();
        match first {
            Some(r) => {
                ctx.apply(player, live::Action::Unrelate { kind: r.kind.name().to_string(), from: r.from, to: r.to });
            }
            None => player.say("it is tied to nothing"),
        }
        return;
    }
    match (ctx.carry.tying, aimed) {
        (None, Some((id, at))) => {
            ctx.carry.tying = Some((id, at));
            let name = ctx.world.0.element_name(id);
            player.say(format!("tying {name} — aim at what to tie it to and press 3 (the ground ties it to the terrain)"));
        }
        (None, None) => player.say("aim at something to tie (3)"),
        (Some((from, from_at)), aimed) => {
            ctx.carry.tying = None;
            let from_node = plateau_engine::graph::Node::Element(from);
            let (to, to_at) = match aimed {
                Some((id, at)) if id != from => (plateau_engine::graph::Node::Element(id), at),
                Some(_) => return player.say("let go"),
                None => {
                    let hit = {
                        let mut combined = ctx.world.0.combined();
                        body::look(&mut combined, a.pivot, a.dir, a.psize, reach).ok().flatten()
                    };
                    match hit {
                        Some(h) => (plateau_engine::graph::Node::Terrain, h.map(|c| c as f32)),
                        None => return player.say("let go"),
                    }
                }
            };
            match ctx.world.0.tie(&from_node, from_at, &to, to_at) {
                Some(action) => {
                    ctx.apply(player, action);
                }
                None => player.say("nothing declared ties these together"),
            }
        }
    }
}

/// `K`: chops the placed object aimed at.
fn chop_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let Asking { keys, pivot, dir, psize, .. } = *a;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if keys.just_pressed(KeyCode::KeyK) && shift {
        return stow_input(ctx, player, a);
    }
    if keys.just_pressed(KeyCode::KeyK) && !ctx.carry.is_carrying() {
        ctx.sculpt.active = false;
        ctx.sculpt.aim = None;
        ctx.place.active = false;
        ctx.place.aim = None;
        ctx.place.fitted = None;
        let reach = a.reach * 10.0;
        let piv32 = pivot.map(|c| c as f32);
        let scene_hit = ctx.world.0.scene.raycast_placed_surface_material(piv32, dir, reach);
        let sdf_hit = ctx.world.0.raycast_placed_sdf(pivot, dir, psize, reach).map(|(id, t)| (id, t, [0, 1, 2].map(|k| piv32[k] + dir[k] * t), None));
        let target_hit = match (scene_hit, sdf_hit) {
            (Some((a, ta, pa, ma)), Some((b, tb, pb, mb))) => Some(if ta <= tb { (a, pa, Some(ma)) } else { (b, pb, mb) }),
            (Some((a, _, pa, ma)), None) => Some((a, pa, Some(ma))),
            (None, Some((b, _, pb, mb))) => Some((b, pb, mb)),
            (None, None) => None,
        };
        match target_hit {
            Some((id, hit, material)) => {
                let tool = ctx.sculpt.tool;
                ctx.apply(player, live::Action::Cut { id, hit, dir, tool, material });
            }
            None => player.say("aim at a placed object within reach to chop (K)"),
        }
    }

}

/// How much wood one puts into an engine at a time (kg).
const ARMFUL: f32 = 5.0;

/// `Shift+K`: wood from the pack into the engine aimed at, or in the hand; else what is aimed at, or in
/// the hand, into the pack.
fn stow_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let me = ctx.sculpt.player_id.clone();
    let aimed = aimed_element(ctx, a, a.reach * 10.0).map(|(id, _)| id);
    let world = &ctx.world.0;
    let held = world.held_by(&me).map(|h| h.id);
    let engine = aimed.into_iter().chain(held).flat_map(|id| [id].into_iter().chain(world.goes_along(id))).find(|&id| world.fuel(id).is_some());
    let action = match (engine, held.or(aimed)) {
        (Some(id), _) => live::Action::Fuel { id, kg: ARMFUL },
        (None, Some(id)) => live::Action::Stow { id },
        (None, None) => return player.say("aim at an engine to fuel, or at something loose to put by (Shift+K)"),
    };
    if ctx.apply(player, action).is_done() && held.is_some_and(|id| ctx.world.0.find(id).is_none()) {
        ctx.carry.held = None;
    }
}

/// `X` (not carrying): a character with a shove ability shoves the loose object aimed at, the way
/// it faces.
fn shove_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let Asking { keys, ctrl, tool_active, pivot, dir, .. } = *a;
    if ctrl || tool_active || !keys.just_pressed(KeyCode::KeyX) || ctx.carry.is_carrying() {
        return;
    }
    if player.body.shove_impulse() <= 0.0 {
        player.say("you cannot shove: become a character with a shove ability (J)");
        return;
    }
    let reach = a.reach * 10.0;
    match raycast_placed_id(ctx, pivot, dir, a.psize, reach, true) {
        Some(id) => {
            let way = [dir[0], dir[2]];
            ctx.apply(player, live::Action::Shove { id, way });
        }
        None => player.say("aim at a loose object within reach to shove (X)"),
    }
}

/// A stroke with what is in the hand at what is aimed at, `aim`: at once if the button was `pressed`
/// now, and again as soon as the last is over while it is held.
fn strike_input(ctx: &mut EditCtx<'_>, player: &mut Player, aim: Option<[f64; 3]>, pressed: bool) {
    let me = ctx.sculpt.player_id.clone();
    let edges = ctx.world.0.edges_in_hand(&me);
    // The first that still cuts.
    let Some(edge) = edges.iter().find(|e| e.worn < e.lasts).or(edges.first()) else { return };
    if ctx.world.0.clock < edge.ready || (!pressed && !ctx.carry.striking) {
        return;
    }
    let Some(at) = aim else {
        if pressed {
            player.say(format!("nothing to {} within reach", edge.does.verb()));
        }
        return;
    };
    let eye = player.body.eye();
    let dir = [0, 1, 2].map(|a| (at[a] - eye[a]) as f32);
    // Refused, it is not asked again and again.
    ctx.carry.striking = ctx.apply(player, live::Action::Use { piece: edge.piece, edge: edge.id, dir }).is_done();
}

/// `Shift+G` with something in the hand: it is fitted to what is aimed at, or that to it; aimed at
/// nothing it fits, the last piece fitted to it is taken off.
fn fit_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let me = ctx.sculpt.player_id.clone();
    let Some(held) = ctx.world.0.held_by(&me) else { return };
    let aimed = aimed_element(ctx, a, a.reach * 10.0).map(|(id, _)| id);
    let mut why = None;
    let mut fits = None;
    if let Some(aimed) = aimed {
        let whole = ctx.world.0.whole_of(aimed);
        let world = &ctx.world.0;
        let theirs = [aimed, whole].into_iter().chain(world.goes_along(whole));
        let pairs = theirs.map(|host| (held.id, host)).chain(held.all().flat_map(|host| [(whole, host), (aimed, host)]));
        for (piece, host) in pairs {
            match world.socket_for(piece, host) {
                Ok((socket, plug)) => {
                    fits = Some(live::Action::Fit { piece, host, socket, plug });
                    break;
                }
                Err(e) => why = why.or(Some(e)),
            }
        }
    }
    let action = fits.or_else(|| {
        let world = &ctx.world.0;
        held.with.iter().rev().find(|&&p| world.fitted_in(p).is_some()).map(|&piece| live::Action::Unfit { piece })
    });
    match action {
        Some(action) => {
            ctx.apply(player, action);
        }
        None => player.say(why.unwrap_or_else(|| "aim at what it is to be fitted to (Shift+G)".into())),
    }
}

/// `G`: picks up what is aimed at; while carrying, turns, tilts, lays flat, sets down or puts back.
fn carry_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let Asking { keys, buttons, scroll, grabbed, ctrl, pivot, dir, psize, .. } = *a;
    if ctx.carry.is_carrying() {
        let reach = (a.reach * 12.0).max(ctx.carry.held.as_ref().map_or(0.0, |h| h.physics.world_span * 2.5));
        let aim = {
            let mut combined = ctx.world.0.combined();
            body::look(&mut combined, pivot, dir, psize, reach).ok().flatten()
        };
        if let Some(item) = &mut ctx.carry.held {
            item.aim = aim.or_else(|| {
                let d = (psize * 3.5).max(item.physics.world_radius(item.scale) + psize) as f64;
                Some([pivot[0] + dir[0] as f64 * d, player.body.feet[1], pivot[2] + dir[2] as f64 * d])
            });
            if keys.just_pressed(KeyCode::KeyH) {
                item.flat = !item.flat;
                item.pitch = 0.0;
                player.say(if item.flat { "orientation: horizontal (bridge)" } else { "orientation: upright" });
            }
            if !ctrl && keys.just_pressed(KeyCode::KeyR) {
                item.yaw -= std::f32::consts::FRAC_PI_6 * 0.5; // -15 deg
            }
            if keys.just_pressed(KeyCode::KeyT) {
                item.yaw += std::f32::consts::FRAC_PI_6 * 0.5; // +15 deg
            }
            if scroll.delta.y > 0.0 || keys.just_pressed(KeyCode::BracketRight) {
                item.pitch = (item.pitch + 10.0f32.to_radians()).clamp(-50.0f32.to_radians(), 50.0f32.to_radians());
            } else if scroll.delta.y < 0.0 || keys.just_pressed(KeyCode::BracketLeft) {
                item.pitch = (item.pitch - 10.0f32.to_radians()).clamp(-50.0f32.to_radians(), 50.0f32.to_radians());
            }
        }
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        if keys.just_pressed(KeyCode::KeyG) && shift {
            fit_input(ctx, player, a);
            return;
        }
        if ctx.carry.held.as_ref().is_some_and(|i| i.working) {
            if keys.just_pressed(KeyCode::KeyG) {
                ctx.carry.held.as_mut().expect("carrying").working = false;
            } else if keys.just_pressed(KeyCode::KeyX) {
                ctx.cancel_carry(player, true);
            } else if grabbed && buttons.pressed(MouseButton::Left) {
                strike_input(ctx, player, aim, buttons.just_pressed(MouseButton::Left));
            }
            return;
        }
        if let Some(held) = ctx.world.0.held_by(&ctx.sculpt.player_id)
            && let Some(item) = &mut ctx.carry.held
        {
            item.ask(&mut ctx.world.0, held.id);
        }
        if keys.just_pressed(KeyCode::KeyG) || (grabbed && buttons.just_pressed(MouseButton::Left)) {
            if let Some(target_aim) = ctx.carry.held.as_ref().and_then(|h| h.aim) {
                ctx.drop_carried_at(target_aim, player);
            }
        } else if (grabbed && buttons.just_pressed(MouseButton::Right)) || keys.just_pressed(KeyCode::KeyX) {
            let works = !ctx.world.0.edges_in_hand(&ctx.sculpt.player_id).is_empty();
            match &mut ctx.carry.held {
                Some(item) if works && !keys.just_pressed(KeyCode::KeyX) => item.working = true,
                _ => ctx.cancel_carry(player, true),
            }
        }
    } else if keys.just_pressed(KeyCode::KeyG) {
        ctx.sculpt.active = false;
        ctx.sculpt.aim = None;
        ctx.place.active = false;
        ctx.place.aim = None;
        ctx.place.fitted = None;
        let reach = a.reach * 10.0;
        match raycast_placed_id(ctx, pivot, dir, a.psize, reach, true) {
            Some(id) => {
                // The whole of what it is a piece of, or with Shift the piece alone.
                let id = if keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]) { id } else { ctx.world.0.whole_of(id) };
                if ctx.apply(player, live::Action::Grab { id }).is_done() {
                    ctx.take_up(player, id);
                }
            }
            None => player.say("aim at a placed object within reach to grab (G)"),
        }
    }

}

/// Undo and redo; saving and loading the world.
fn history_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let Asking { keys, ctrl, .. } = *a;
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    if keys.just_pressed(KeyCode::KeyZ) && shift {
        // Shift: take back another's latest change where one aims, in land of one's own (V).
        let at = aimed_element(ctx, a, a.reach * 10.0)
            .map(|(_, at)| at)
            .or_else(|| ctx.sculpt.aim.map(|(hit, _)| hit.map(|c| c as f32)))
            .or_else(|| ctx.place.aim.map(|(hit, _)| hit.map(|c| c as f32)))
            .or_else(|| {
                let mut combined = ctx.world.0.combined();
                body::look(&mut combined, a.pivot, a.dir, a.psize, a.reach * 10.0).ok().flatten().map(|h| h.map(|c| c as f32))
            });
        match at {
            Some(at) => {
                ctx.cancel_carry(player, false);
                _ = ctx.apply(player, live::Action::TakeBack { at });
            }
            None => player.say("aim at what another made in your land to take it back (Shift+Z)"),
        }
    } else if keys.just_pressed(KeyCode::KeyZ) {
        ctx.cancel_carry(player, false);
        ctx.apply(player, live::Action::Undo);
    }
    if keys.just_pressed(KeyCode::KeyY) {
        ctx.cancel_carry(player, false);
        ctx.apply(player, live::Action::Redo);
    }

    if ctx.world.0.shared().is_some() {
        if keys.any_just_pressed([KeyCode::F5, KeyCode::F9]) || (ctrl && keys.any_just_pressed([KeyCode::KeyS, KeyCode::KeyL])) {
            player.say("the server keeps this world: it saves it by itself");
        }
        return;
    }
    // Save / reload the whole world (areas, sculpting, water, rules, placed elements).
    if keys.just_pressed(KeyCode::F5) || (ctrl && keys.just_pressed(KeyCode::KeyS)) {
        ctx.cancel_carry(player, false);
        let path = ctx.sculpt.save_path.clone();
        let world: &mut World = &mut ctx.world.0;
        world.finish_all_falls(Some(&mut player.body));
        // They stand where they walked to since they last did anything.
        world.players.insert(ctx.sculpt.player_id.clone(), player.body.clone());
        let msg = match world.save(&path) {
            Ok(()) => format!("saved {} edits & {} elements to {}", world.edits.len(), world.placed.len(), path.display()),
            Err(e) => format!("save failed: {e:#}"),
        };
        println!("{msg}");
        player.say(msg);
    }
    if keys.just_pressed(KeyCode::F9) || (ctrl && keys.just_pressed(KeyCode::KeyL)) {
        let path = ctx.sculpt.save_path.clone();
        let msg = match ctx.world.0.reload(&path) {
            Ok((edits_n, elems_n)) => {
                if let Some(trial) = &mut ctx.trial {
                    trial.again();
                }
                ctx.carry.held = None;
                ctx.carry.tying = None;
                ctx.live.working = None;
                ctx.live.worked_axes.clear();
                ctx.place.fitted = None;
                ctx.sculpt.tool = ctx.world.0.default_tool();
                player.body.seat = None;
                if let Some(active) = ctx.world.0.active_character(&ctx.sculpt.player_id).cloned() {
                    player.body.apply_character(&active.spec);
                } else {
                    player.body.reset_to_size(player.body.size);
                }
                format!("reloaded {edits_n} edits & {elems_n} elements from {}", path.display())
            }
            Err(e) => format!("reload failed: {e:#}"),
        };
        println!("{msg}");
        player.say(msg);
    }

}

/// The mouse turns the view; the keys say where to go, and change size, sit, sculpt, place, or interact.
#[allow(clippy::too_many_arguments)]
fn look_and_ask(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    tour: Option<Res<Tour>>,
    mut player: ResMut<Player>,
    mut ctx: EditCtx,
) {
    hang::at("input and actions (look_and_ask)");
    if tour.is_some() {
        return;
    }
    // The input of a frame that may act (a key pressed, a button held, a boat steered, settling
    // left over): its own span, holding the action it asks (`apply`), so a trace shows what the
    // window did before the engine (`plateau inspect trace`). Frames that only walk open none.
    let pressed: Vec<KeyCode> = keys.get_just_pressed().copied().collect();
    let held_buttons: Vec<MouseButton> = buttons.get_pressed().copied().collect();
    let steering = (ctx.world.0.seat_of(&ctx.sculpt.player_id).is_some() || ctx.live.working.is_some()) && keys.get_pressed().next().is_some();
    let _input = (!pressed.is_empty() || !held_buttons.is_empty() || steering || ctx.world.0.unsettled())
        .then(|| bevy::log::info_span!("input", keys = ?pressed, buttons = ?held_buttons).entered());
    // (A shared world's falls are drawn by `scene::Paced`, and its viewer's size is everyone's.)
    if ctx.world.0.shared().is_none() {
        ctx.world.0.tick_falling(time.delta_secs().min(0.1), &mut player.body);
        ctx.world.0.sync_viewer_size(player.body.size);
    }

    let grabbed = cursor.single().is_ok_and(|c| c.grab_mode != CursorGrabMode::None);
    if grabbed && player.body.change.is_none() {
        player.body.yaw -= motion.delta.x * 0.0025;
        player.pitch = (player.pitch - motion.delta.y * 0.0025).clamp(-1.55, 1.55);
    }
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    let held = |k: KeyCode| keys.pressed(k) as i32 as f32;
    let dt = time.delta_secs().min(0.1);

    // Cycle active material-aware tool (`N`) and toggle world/workshop mode (`U`): the mode of the
    // tile one stands on, if one owns it (V: mode per tile), else the world's (`Shift+U` always the
    // world's). `C` is sitting.
    let feet = player.body.feet.map(|c| c as f32);
    if !ctrl && keys.just_pressed(KeyCode::KeyN) {
        ctx.sculpt.tool = ctx.world.0.next_tool(&ctx.sculpt.player_id, feet, ctx.sculpt.tool);
        player.say(format!("tool: {}", ctx.sculpt.tool.name()));
    }
    if !ctrl && keys.just_pressed(KeyCode::KeyU) {
        let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
        let tile = plateau_engine::rules::tile_of_point(feet);
        let me = ctx.sculpt.player_id.clone();
        let world = &ctx.world.0;
        if !shift && world.rules.area_policy(tile).is_some_and(|a| a.is_owner(&me)) {
            let next = world.mode_where(&me, feet).toggle();
            let to = (next != world.mode).then_some(next);
            ctx.apply(&mut player, live::Action::Rule { land: live::Land::Tile(tile), change: live::RuleChange::Mode(to) });
        } else {
            let next_mode = world.mode.toggle();
            ctx.apply(&mut player, live::Action::SetMode { mode: next_mode });
        }
    }
    let mode = ctx.world.0.mode_where(&ctx.sculpt.player_id, feet);
    if ctx.sculpt.enter(mode) {
        player.say(format!("{} mode here — tool: {}", mode.name(), ctx.sculpt.tool.name()));
    }

    // Seats and controls (phase M): what the player sits in, and what they work: the control of the
    // seat they sit in (a rowboat's oars), or a handle taken hold of standing (a handcart's).
    let me = ctx.sculpt.player_id.clone();
    let seated = ctx.world.0.seat_of(&me);
    let from_seat = seated.and_then(|(id, s)| {
        let offered = ctx.world.0.runtime.affordances_of(id)?;
        offered.controls.iter().position(|c| c.seat == Some(s)).map(|c| (id, c as u32))
    });
    if seated.is_none() && ctx.world.0.work_of(&me).is_none() && !ctx.world.0.awaits() {
        ctx.live.working = None;
    }
    // What the world has them carry is what they are shown to: it may have been refused since, or
    // carried since before they came in.
    if !ctx.world.0.awaits() {
        match ctx.world.0.held_by(&me) {
            None => ctx.carry.held = None,
            Some(held) if ctx.carry.held.as_ref().is_none_or(|item| item.with != held.with || item.hold != held.hold) => ctx.take_up(&player, held.id),
            Some(_) => {}
        }
    }
    let worked = from_seat.or(ctx.live.working);
    // W/S and A/D its first two axes; the arrow keys its third (up pushes, down pulls: a plane's
    // stick, nose down and up).
    let axes = [
        if ctrl { 0.0 } else { held(KeyCode::KeyW) - held(KeyCode::KeyS) },
        held(KeyCode::KeyA) - held(KeyCode::KeyD),
        held(KeyCode::ArrowDown) - held(KeyCode::ArrowUp),
    ];
    // Shift holds its first button (a car's brake).
    let held_buttons = u32::from(keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight));
    if (seated.is_some() || ctx.live.working.is_some()) && keys.just_pressed(KeyCode::Space) {
        ctx.apply(&mut player, live::Action::Leave);
        ctx.live.working = None;
        ctx.live.worked_axes.clear();
    } else if let Some((id, control)) = worked
        && (axes.iter().any(|&a| a != 0.0) || held_buttons != 0 || ctx.live.worked_axes.iter().any(|&a| a != 0.0))
    {
        // Worked while a key is held, and once more when they are let go (a car's motor stops).
        let inputs = plateau_engine::Inputs { control, axes: axes.to_vec(), buttons: held_buttons };
        // The last of the axes is the button held, so letting go of it works it once more too.
        ctx.live.worked_axes = axes.iter().copied().chain([held_buttons as f32]).collect();
        if !ctx.apply(&mut player, live::Action::Work { id, control, inputs, dt: dt.max(1e-3) }).is_done() {
            ctx.live.working = None;
            ctx.live.worked_axes.clear();
        }
    }
    ctx.world.0.animate_for(&ctx.sculpt.player_id, dt, &mut player.body);

    let carry_speed = ctx.world.0.carry_speed_factor(&ctx.sculpt.player_id, player.body.size);
    if let Some(item) = &mut ctx.carry.held {
        item.speed_factor = carry_speed;
    }
    // Near a tiny, a person goes slowly and does not run (V).
    let tiny_pace = figure::pace_near_tiny(&ctx.world.0, &player.body);
    // Sitting in an element's seat, or holding a handle, W A S D work it, not the legs.
    let held_fast = ctx.world.0.seat_of(&me).is_some() || ctx.live.working.is_some();
    player.intent = if held_fast {
        Intent::default()
    } else {
        Intent {
            forward: if ctrl { 0.0 } else { (held(KeyCode::KeyW) - held(KeyCode::KeyS)) * carry_speed * tiny_pace },
            right: (held(KeyCode::KeyD) - held(KeyCode::KeyA)) * carry_speed * tiny_pace,
            run: (keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight)) && tiny_pace >= 1.0,
            jump: keys.pressed(KeyCode::Space),
        }
    };

    // If shrinking made the carried object (+ pack weight) exceed current size's carry capacity, set it down safely.
    if let Some(item) = &ctx.carry.held
        && !ctx.world.0.can_still_hold(&ctx.sculpt.player_id, player.body.size)
    {
        let fwd = Vec3::new(-player.body.yaw.sin(), 0.0, -player.body.yaw.cos());
        let dist = (player.body.size * 1.5).max(item.physics.world_radius(item.scale) + player.body.size * 0.5) as f64;
        let drop_pos = [
            player.body.feet[0] + fwd.x as f64 * dist,
            player.body.feet[1],
            player.body.feet[2] + fwd.z as f64 * dist,
        ];
        let name = item.name.clone();
        if ctx.drop_carried_at(drop_pos, &mut player) {
            player.say(format!("{name} too heavy at this size — set down"));
        }
    }

    if keys.just_pressed(KeyCode::KeyB) {
        if ctx.carry.is_carrying() {
            ctx.cancel_carry(&mut player, false);
        }
        ctx.sculpt.active = !ctx.sculpt.active;
        ctx.sculpt.hold_timer = 0.0;
        ctx.sculpt.last_stamp = None;
        if ctx.sculpt.active {
            ctx.place.active = false;
            ctx.place.aim = None;
            ctx.place.fitted = None;
            player.say(format!("sculpt mode: {} / {}", ctx.sculpt.preset.name(), ctx.sculpt.material().name()));
        } else {
            ctx.sculpt.aim = None;
            ctx.sculpt.carved = None;
            player.say("sculpt mode off");
        }
    }

    if keys.just_pressed(KeyCode::KeyP) {
        if ctx.carry.is_carrying() {
            ctx.cancel_carry(&mut player, false);
        }
        ctx.place.active = !ctx.place.active;
        ctx.place.fitted = None;
        if ctx.place.active {
            ctx.sculpt.active = false;
            ctx.sculpt.aim = None;
            if let Some(el) = ctx.place.current() {
                let kind = if el.is_sdf() { "SDF" } else { "Scene" };
                player.say(format!("place mode: {} [{kind}] (O fits an opening)", el.name));
            } else {
                player.say("place mode: no .wasm elements found (run ./elements/build.sh)");
            }
        } else {
            ctx.place.aim = None;
            player.say("place mode off");
        }
    }

    if ctrl && keys.just_pressed(KeyCode::KeyR) {
        if ctx.world.0.shared().is_some() {
            player.say("what may be placed here is the server's: as it started with it");
        } else {
            let n = ctx.place.rescan(&mut ctx.world.0);
            place::clear_preview_cache(&mut ctx.preview);
            player.say(format!("rescanned elements: {n} available"));
        }
    }

    let tool_active = ctx.sculpt.active || ctx.place.active || ctx.carry.is_carrying();
    // What settling left for later (out of one action's budget) settles a little more each frame.
    if ctx.world.0.unsettled() {
        ctx.apply(&mut player, live::Action::Settle);
    }
    if keys.just_pressed(KeyCode::KeyF) || (!tool_active && buttons.just_pressed(MouseButton::Right)) {
        let near = ctx.world.0.controls_near(player.body.feet, 0.9 * player.body.size);
        if ctx.live.working.is_some() {
            // Let go of the handle.
            ctx.apply(&mut player, live::Action::Leave);
            ctx.live.working = None;
        } else if let (None, Some(&(id, control, _))) = (seated, near.first()) {
            // Take hold of a handle within reach (nothing moves until it is pushed).
            let inputs = plateau_engine::Inputs { control, axes: Vec::new(), buttons: 0 };
            if ctx.apply(&mut player, live::Action::Work { id, control, inputs, dt: dt.max(1e-3) }).is_done() {
                ctx.live.working = Some((id, control));
                let name = ctx.world.0.element_name(id);
                let what = ctx.world.0.control_place(id, control).map_or_else(String::new, |c| c.offer.name);
                player.say(format!("holding {name}'s {what} — W/S push, A/D turn, F or Space let go"));
                ctx.sculpt.active = false;
                ctx.sculpt.aim = None;
                ctx.place.active = false;
                ctx.place.aim = None;
            }
        } else {
            // What is in front is used; if that comes to nothing, why is said (`World::interact`).
            let at = player.body.feet.map(|c| c as f32);
            if ctx.apply(&mut player, live::Action::Interact { at }).is_done() {
                ctx.live.interact_pressed = true;
            }
        }
    }
    ctx.live.holding_use = keys.pressed(KeyCode::KeyF) || (!tool_active && buttons.pressed(MouseButton::Right));

    // Helper closure for camera-pivot raycast collinear with the `+` crosshair.
    let dir = player.looking().to_array();
    let psize = player.body.size;
    let pivot = player.pivot();
    let reach = player.body.reach_distance() / 3.0;
    let asking = Asking { keys: &keys, buttons: &buttons, scroll: &scroll, time: &time, grabbed, ctrl, pivot, dir, psize, reach, tool_active };

    measure_site(&mut ctx, &mut player, &asking);
    sculpt_input(&mut ctx, &mut player, &asking);
    place_input(&mut ctx, &mut player, &asking);
    chop_input(&mut ctx, &mut player, &asking);
    tie_input(&mut ctx, &mut player, &asking);
    refine::refine_input(&mut ctx, &mut player, &asking);
    build::build_input(&mut ctx, &mut player, &asking);
    beside::plot_input(&mut ctx, &mut player, &asking);
    beside::role_input(&mut ctx, &mut player, &asking);
    retry_input(&mut ctx, &mut player, &asking);
    lock_input(&mut ctx, &mut player, &asking);
    put_back_input(&mut ctx, &mut player, &asking);
    claim_input(&mut ctx, &mut player, &asking);
    shove_input(&mut ctx, &mut player, &asking);
    carry_input(&mut ctx, &mut player, &asking);
    history_input(&mut ctx, &mut player, &asking);
    let size = player.gathering.map(|g| g.to).or(player.body.change.map(|c| c.to)).unwrap_or(player.body.size);
    let [tiny, person] = sizes();
    let to = if keys.just_pressed(KeyCode::Digit1) {
        Some(tiny)
    } else if keys.just_pressed(KeyCode::Digit2) {
        Some(person)
    } else if keys.just_pressed(KeyCode::KeyQ) {
        sizes().into_iter().rev().find(|&s| s < size * 0.99)
    } else if keys.just_pressed(KeyCode::KeyE) {
        sizes().into_iter().find(|&s| s > size * 1.01)
    } else {
        None
    };
    if let Some(to) = to {
        // A made character is as tall as it is made: it changes by becoming another (J).
        match ctx.world.0.active_character(&ctx.sculpt.player_id) {
            Some(c) => player.say(format!("you are {} ({:.2} m): J changes character, back to yourself after the last", c.spec.body.name, c.spec.body.height)),
            None => {
                change_size(&mut player, &mut ctx.world.0.walking(&ctx.sculpt.player_id), to);
            }
        }
    }
    if !ctrl && keys.just_pressed(KeyCode::KeyJ) {
        character_input(&mut ctx, &mut player);
    }
    if keys.just_pressed(KeyCode::KeyV) {
        player.third = !player.third;
    }
    if keys.just_pressed(KeyCode::KeyM) {
        player.flags = !player.flags;
        player.posts = player.flags;
    }
    if keys.just_pressed(KeyCode::KeyC) {
        if player.body.seat.is_some_and(|s| s.element.is_some()) {
            ctx.apply(&mut player, live::Action::Leave);
            ctx.live.working = None;
        } else if player.body.seat.is_some() {
            let stood = player.body.seat.unwrap().stood;
            player.body.feet = stood;
            player.body.seat = None;
        } else {
            // The seat the player means that takes them (phase M: of what they aim at, else the
            // nearest before them or at hand); else whatever is at knee height (the ground, a rock).
            // Looked for a little way off whatever the player's size, so a tiny beside a bench is told
            // it is too small for it (`Sit` says why before it asks for reach), not that there is
            // nothing to sit on.
            let (feet, look) = (player.body.feet, player.looking().to_array());
            let (pivot, reach) = (player.pivot(), player.body.reach_distance());
            let aimed = raycast_placed_id(&mut ctx, pivot, look, player.body.size, reach.max(2.0), true);
            let near = ctx.world.0.seats_meant(feet, look, aimed, player.body.size.max(1.2), 0.6 * player.body.size);
            let mut refused = None;
            let mut sat = false;
            for (id, seat, _) in near {
                match ctx.world.0.apply(live::Actor { id: &ctx.sculpt.player_id, body: &mut player.body }, live::Action::Sit { id, seat }) {
                    live::Outcome::Done(s) => {
                        sat = true;
                        if let Some(said) = s.said {
                            let hint = ctx.world.0.runtime.affordances_of(id).is_some_and(|a| a.controls.iter().any(|c| c.seat == Some(seat)));
                            player.say(if hint { format!("{said} — W/S A/D work it, C or Space get up") } else { format!("{said} — C or Space get up") });
                        }
                        break;
                    }
                    live::Outcome::Denied(why) => {
                        refused.get_or_insert(why);
                    }
                    live::Outcome::Unchanged(_) => {}
                }
            }
            if !sat {
                let mut combined = ctx.world.0.combined();
                if !player.body.sit(&mut combined).expect("the area asked") {
                    player.say(refused.unwrap_or_else(|| "nothing to sit on here".into()));
                }
            }
        }
    }
}

/// `J`: the next in the ring of characters (yourself, each module, yourself again).
fn character_input(ctx: &mut EditCtx<'_>, player: &mut Player) {
    if ctx.characters.modules.is_empty() {
        player.say("no character modules found — run ./characters/build.sh or plateau make-character");
        return;
    }
    let current = ctx.world.0.active_character(&ctx.sculpt.player_id).map(|c| c.module.clone());
    let next = ctx.characters.next(current.as_deref());
    let action = match next {
        0 => live::Action::Unbecome,
        i => live::Action::Become { module: ctx.characters.modules[i - 1].clone(), params: Vec::new(), seed: None },
    };
    let done = ctx.apply(player, action).is_done();
    ctx.characters.refused = (!done).then_some((next, current));
    if done && ctx.world.0.held_by(&ctx.sculpt.player_id).is_none() {
        ctx.carry.held = None;
    }
}

/// What one is told who has no room to be `size` tall.
fn no_space(size: f32) -> String {
    let to = if size == SIZES[1].1 { "normal size".into() } else { size_name(size) };
    format!("not enough space to grow to {to}")
}

/// Asks to grow or shrink to `to`, keeping in view the point looked at. It begins once the chunks
/// of that size are made (`draw`, `GATHER_AT_MOST`).
fn change_size(player: &mut Player, area: &mut dyn Region, to: f32) {
    if to == player.body.size && player.body.change.is_none() {
        player.gathering = None;
        return;
    }
    // Asked before anything is made ready for it: it grows to that, or not at all.
    if player.body.room_for(area, &Body::of_size(to)).expect("the area asked").is_none() {
        player.say(no_space(to));
        return;
    }
    let (eye, size) = (player.body.eye(), player.body.size);
    let way = player.looking();
    player.focus = body::look(area, eye, way.to_array(), size, size * 300.0).expect("the area asked");
    player.gathering = Some(Gathering { to, since: Instant::now() });
}

fn apply_side_effects(player: &mut Player, applied: &Applied) {
    if applied.impulse != [0.0, 0.0, 0.0] {
        for a in 0..3 {
            player.body.velocity[a] += applied.impulse[a];
        }
        if applied.impulse[1] > 0.0 {
            player.body.on = None;
        }
    }
    if let Some(msg) = &applied.said {
        player.say(msg.clone());
    }
}

/// The runtime plugins (all base area tiles + placed elements) ticked and the body moved on in steps.
fn step(time: Res<Time>, mut player: ResMut<Player>, mut live: ResMut<LiveScene>, sculpt: Res<Sculpt>, mut world: NonSendMut<Live>, replay: Option<Res<replay::Replay>>, trial: Option<Res<trial::Trial>>) {
    hang::at("elements and walking (step)");
    let held = &mut world.0;
    if let Some(shared) = held.shared_mut() {
        shared.poll(&mut player.body);
    }
    let in_shared = held.shared().is_some();
    let world: &mut World = held;
    let dt = time.delta_secs().min(0.1);
    live.elapsed += dt;

    let eye32 = player.body.eye().map(|c| c as f32);
    let look_dir = player.looking().to_array();
    let size = player.body.size;
    // What the `+` is on, asked along the same ray as the tools (from behind, not from the body's
    // eyes, which look past it).
    let from64 = player.pivot();
    let from = from64.map(|c| c as f32);
    let (hit_owner, hit_id) = world.would_use(from64, look_dir, size);
    let aim = {
        let mut combined = world.combined();
        match body::look(&mut combined, from64, look_dir, size, size * 30.0) {
            Ok(Some(hit)) => hit.map(|c| c as f32),
            _ => [from[0] + look_dir[0] * size * 3.0, from[1] + look_dir[1] * size * 3.0, from[2] + look_dir[2] * size * 3.0],
        }
    };
    let ps_world = PlayerState {
        feet: player.body.feet.map(|c| c as f32),
        eye: eye32,
        look: look_dir,
        velocity: player.body.velocity,
        size,
        grounded: player.body.on.is_some(),
        holding_use: live.holding_use,
        target: hit_id,
        aim,
        spin: [0.0; 3],
    };

    let gaze = Gaze { look: look_dir, aim, hit: (hit_owner, hit_id), using: live.holding_use };
    if in_shared {
        if std::mem::take(&mut live.interact_pressed)
            && let Some(shared) = held.shared_mut()
        {
            shared.press(&mut player.body, gaze);
        }
    } else {
        let replaying = replay.as_deref().is_some_and(replay::Replay::drives_clock);
        if live.interact_pressed && world.has_switch(hit_owner) {
            live.interact_pressed = false;
            if !replaying {
                live.switch_presses.push(gaze);
            }
        }
        // The scripts run on the world's clock; what they ask of solids (the raft) is moved by the
        // world, carrying the body if it stands on it (`live::moves`).
        // A replay advances the clock from its log, even during long render frames.
        // A trial's clock goes as fast as it is asked to.
        let times = trial.as_ref().map_or(1, |t| t.times());
        for _ in (0..times).filter(|_| dt > 0.0 && !replaying) {
            for eff in world.tick_with_presses(
                dt, live::Actor { id: &sculpt.player_id, body: &mut player.body }, &ps_world, gaze.hit, &mut live.switch_presses,
            ) {
                apply_side_effects(&mut player, &eff);
            }
        }
        if std::mem::take(&mut live.interact_pressed) {
            for eff in world.interact(live::Actor { id: &sculpt.player_id, body: &mut player.body }, &ps_world, hit_owner, hit_id) {
                apply_side_effects(&mut player, &eff);
            }
        }
    }
    let world: &mut World = held;
    // Carved elements are drawn finer near and coarser far, by how far they are in player heights.
    world.set_view(player.body.eye(), player.body.size);

    // Sitting in an element, the body is where its seat now is (it may be rowed away); what the
    // world did to it since (carried by what another drives) is taken up.
    world.follow_seat(&sculpt.player_id, &mut player.body);
    if !in_shared {
        world.take_moved(&sculpt.player_id, &mut player.body);
    }
    player.owed = (player.owed + time.delta_secs()).min(0.25);
    let intent = player.intent;
    while player.owed >= 1.0 / HZ {
        player.owed -= 1.0 / HZ;
        // Others' bodies are solid to it (R1).
        player.body.step(&mut world.walking(&sculpt.player_id), intent, 1.0 / HZ).expect("the area asked");
        if player.body.change.is_some() {
            if let Some(f) = player.focus {
                let e = player.body.eye();
                let d = [f[0] - e[0], f[1] - e[1], f[2] - e[2]];
                let across = (d[0] * d[0] + d[2] * d[2]).sqrt();
                if across > 1e-9 || d[1].abs() > 1e-9 {
                    player.body.yaw = (-d[0]).atan2(-d[2]) as f32;
                    player.pitch = (d[1].atan2(across) as f32).clamp(-1.55, 1.55);
                }
            }
        } else if player.gathering.is_none() {
            player.focus = None;
        }
    }
    if player.body.blocked {
        player.body.blocked = false;
        player.say(no_space(SIZES[1].1));
    }
    // A character walked into another area is held to that area's caps (`World::hold_to_caps`); in a
    // shared world as they are told to have walked there.
    if !in_shared && let Some(said) = world.hold_to_caps(&sculpt.player_id, &mut player.body) {
        player.say(said);
    }
    if let Some(shared) = held.shared_mut() {
        shared.tell(&mut player.body, time.delta_secs(), || gaze);
    }
    let target = player.body.eye();
    let k = 1.0 - (-25.0 * time.delta_secs() as f64).exp();
    player.eye = Some(match player.eye {
        Some(e) if (e[1] - target[1]).abs() < player.body.size as f64 * 0.5 => [target[0], e[1] + (target[1] - e[1]) * k, target[2]],
        _ => target,
    });
}

fn frame(time: Res<Time>, mut player: ResMut<Player>, mut world: NonSendMut<Live>) {
    hang::at("camera (frame)");
    let want = if player.third { BEHIND } else { 0.0 };
    let size = player.body.size;
    let per = (size / DRAWN_AS) as f64;
    let eye = player.eye.unwrap_or(player.body.eye());
    let mut combined = world.0.combined();
    let away = -player.looking();
    // The camera is a ball (`CLEAR`), kept that far from every surface: a ray kept clear of what it
    // meets only, and grazing a low arch's underside it placed the camera in the stone.
    let clear = CLEAR * size / DRAWN_AS;
    let metres = |drawn: f32| drawn * size / DRAWN_AS;
    // The eye in stone (a rider's head through an arch too low for it): the camera backs out of it
    // along the look at once (under the middle of the windmill's arch that is 5.7 m), and sees the
    // stone from outside, not from within; else up out of it.
    if body::inside_solid(&mut combined, eye, size).expect("the area asked") {
        let back = body::way_out(&mut combined, eye, away.to_array(), size, metres(4.0 * BEHIND), clear).expect("the area asked");
        let mut up = || body::way_out(&mut combined, eye, [0.0, 1.0, 0.0], size, metres(4.0 * BEHIND), clear).expect("the area asked");
        let drawn = |t: f32| (t as f64 / per) as f32;
        (player.back, player.lift) = match back {
            Some(t) => (drawn(t), 0.0),
            None => (0.0, up().map_or(0.0, drawn)),
        };
        player.recentre();
        return;
    }
    let over = if want > 0.0 {
        (body::clear_along(&mut combined, eye, [0.0, 1.0, 0.0], size, metres(PIVOT), clear).expect("the area asked") as f64 / per) as f32
    } else {
        0.0
    };
    player.lift = if over < player.lift { over } else { player.lift + (over - player.lift) * (1.0 - (-4.0 * time.delta_secs()).exp()) };
    let pivot = [eye[0], eye[1] + player.lift as f64 * per, eye[2]];
    let room = if want > 0.0 {
        (body::clear_along(&mut combined, pivot, away.to_array(), size, metres(want), clear).expect("the area asked") as f64 / per) as f32
    } else {
        0.0
    };
    let target = room.clamp(0.0, want);
    player.back = if target < player.back { target } else { player.back + (target - player.back) * (1.0 - (-4.0 * time.delta_secs()).exp()) };
    player.recentre();
}

/// Where the chunks are drawn, and whether: everything but the camera, sun, ghosts, carried item, and procedural scene.
type Placed<'w, 's> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut Visibility, Option<&'static mut MeshMaterial3d<SurfaceMaterial>>),
    (Without<Camera3d>, Without<Sun>, Without<BrushGhost>, Without<ElementGhost>, Without<HeldVisual>, Without<CarryGhost>, Without<scene::SceneNode>),
>;

/// Cached result of `rings::open` to avoid 14–28 sequential main-thread WASM calls every frame
/// when the player's eye hasn't moved appreciably and the world's SDF revision hasn't changed.
#[derive(Default)]
struct OpenCache {
    eye: [f64; 3],
    size: f32,
    rev: u64,
    open: i32,
    valid: bool,
    shadow_tiny: Option<bool>,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw(
    mut commands: Commands,
    time: Res<Time>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut surface_materials: ResMut<Assets<SurfaceMaterial>>,
    mut chunks: ResMut<Chunks>,
    mut visuals: ResMut<SceneVisuals>,
    mut player: ResMut<Player>,
    mut world: NonSendMut<Live>,
    sculpt: Res<Sculpt>,
    mut open_cache: Local<OpenCache>,
    mut transforms: Placed,
    mut static_q: Query<
        (&scene::StaticSceneMesh, &mut Transform, &mut Visibility, &mut MeshMaterial3d<SurfaceMaterial>),
        (
            With<scene::SceneNode>,
            Without<scene::DynamicInstance>,
            Without<scene::SceneLight>,
            Without<Camera3d>,
            Without<Sun>,
        ),
    >,
    mut dynamic_q: Query<
        (&scene::DynamicInstance, &mut Transform, &mut Visibility, &mut Mesh3d, &mut MeshMaterial3d<SurfaceMaterial>),
        (With<scene::SceneNode>, Without<scene::StaticSceneMesh>, Without<scene::SceneLight>, Without<Camera3d>, Without<Sun>),
    >,
    mut light_q: Query<
        (&scene::SceneLight, &mut Transform, &mut PointLight, &mut Visibility),
        (With<scene::SceneNode>, Without<scene::StaticSceneMesh>, Without<scene::DynamicInstance>, Without<Camera3d>, Without<Sun>),
    >,
    mut camera: Query<(&mut Transform, &mut DistanceFog, &mut Projection), (With<Camera3d>, Without<Sun>)>,
    mut sun_q: Query<&mut CascadeShadowConfig, (With<Sun>, Without<Camera3d>)>,
) {
    hang::at("chunks and drawing (draw)");
    let size = player.body.size;
    let eye = player.eye.unwrap_or(player.body.eye());
    let look_vec = player.looking();
    let look_dir = [look_vec.x as f64, look_vec.y as f64, look_vec.z as f64];
    // The chunks are about `seen`, which is the body's eye and size but while it changes size.
    let (seen_size, seen) = player.seen();
    let v = player.body.velocity;
    let there = [0, 1, 2].map(|a| seen[a] + (v[a] * AHEAD) as f64);
    let mut ahead = vec![(there, seen_size)];
    // The size gone to, made before it begins and kept made until it is shown.
    if let Some(change) = player.body.change {
        ahead.push((player.eye_at(change.to), change.to));
    }
    if let Some(g) = player.gathering {
        ahead.push((player.eye_at(g.to), g.to));
    }
    // The bodies that bow the blades about their feet (phase W): one's own, and the nearest others'.
    let mut pushers = vec![(player.body.feet, player.body.size)];
    if let Some(shared) = world.0.shared() {
        let me = player.body.feet;
        let away = |f: &[f64; 3]| (0..3).map(|a| (f[a] - me[a]).powi(2)).sum::<f64>();
        let mut others: Vec<([f64; 3], f32)> = shared.others().map(|(_, b)| (b.feet, b.size)).collect();
        others.sort_by(|a, b| away(&a.0).total_cmp(&away(&b.0)));
        pushers.extend(others.into_iter().take(surface::PUSHERS - 1));
    }
    let started = Instant::now();
    // Each part of a frame's chunk work its own span (`plateau inspect spans chunks`).
    let frame = bevy::log::info_span!("chunks", ahead = ahead.len()).entered();
    let world: &mut World = &mut world.0;
    let opening = bevy::log::info_span!("rings_open").entered();
    let rev = world.composed().revision();
    let move_thresh = (0.05 * seen_size as f64).max(1e-4);
    let eye_moved = !open_cache.valid
        || open_cache.rev != rev
        || (open_cache.size - seen_size).abs() > 1e-5
        || (0..3).any(|a| (seen[a] - open_cache.eye[a]).abs() > move_thresh);
    let here = if eye_moved {
        let h = rings::open(&mut world.region, seen, seen_size).expect("the area asked");
        open_cache.eye = seen;
        open_cache.size = seen_size;
        open_cache.rev = rev;
        open_cache.open = h;
        open_cache.valid = true;
        h
    } else {
        open_cache.open
    };
    let ahead: Vec<_> = ahead
        .into_iter()
        .map(|(e, s)| {
            let close = (s - seen_size).abs() <= 1e-5 && (0..3).all(|a| (e[a] - seen[a]).abs() <= 0.15 * seen_size as f64);
            let o = if close { here } else { rings::open(&mut world.region, e, s).expect("the area asked") };
            (e, s, o)
        })
        .collect();
    drop(opening);
    let scale = (DRAWN_AS / size) as f64;
    let origin = player.origin;
    chunks.materials.sync_eye(&mut surface_materials, origin, scale);
    chunks.materials.sync_pushers(&mut surface_materials, &pushers, origin, scale);
    let hulls = world.scene.hulls().filter_map(|(id, dry, _)| Some((dry, world.bobbed(id)?))).collect();
    chunks.materials.sync_hulls(&mut surface_materials, hulls, player.body.feet, origin, scale);
    {
        let _span = bevy::log::info_span!("chunks_update").entered();
        chunks.update(seen, origin, look_dir, seen_size, scale, here, &ahead, time.delta_secs(), &mut commands, &mut meshes);
    }
    // A size asked for begins once its chunks are made, or have been waited for long enough.
    if let Some(g) = player.gathering
        && (chunks.gathered() || g.since.elapsed() >= GATHER_AT_MOST)
    {
        player.gathering = None;
        player.begin_change(&mut world.walking(&sculpt.player_id), g.to);
    }
    {
        let _span = bevy::log::info_span!("chunks_place").entered();
        chunks.place(origin, scale, &mut transforms);
    }
    {
        let _span = bevy::log::info_span!("scene_sync").entered();
        scene::sync(&mut commands, &mut visuals, &world.scene, eye, size, origin, scale, &mut static_q, &mut dynamic_q, &mut light_q);
    }
    drop(frame);
    chunks.counts.longest = chunks.counts.longest.max(started.elapsed());
    let is_tiny = size < 0.5;
    if open_cache.shadow_tiny != Some(is_tiny) {
        open_cache.shadow_tiny = Some(is_tiny);
        if let Ok(mut cascades) = sun_q.single_mut() {
            *cascades = if is_tiny {
                // At tiny scale (100 renderer units = 1 m), keep Cascade 0 crisp at 8 cm while
                // extending Cascade 3 to 3200 units (32 m, `chunks::casts_shadow`) so distant walls and trees
                // cast continuous real directional shadows across the entire garden.
                CascadeShadowConfigBuilder { num_cascades: 4, minimum_distance: 0.05, first_cascade_far_bound: 8.0, maximum_distance: 3200.0, ..default() }.build()
            } else {
                CascadeShadowConfigBuilder { num_cascades: 4, minimum_distance: 0.05, first_cascade_far_bound: 6.0, maximum_distance: 240.0, ..default() }.build()
            };
        }
    }
    if let Ok((mut camera, mut fog, mut projection)) = camera.single_mut() {
        camera.rotation = look(player.body.yaw, player.pitch);
        // Seen through the eyes both are nought, unless the eye is in stone (`frame`).
        camera.translation = player.eye_drawn() + Vec3::Y * player.lift - player.looking() * player.back;
        fog.falloff = FogFalloff::from_visibility(if chunks.far { seen_far(size) } else { seen_to(size) } * DRAWN_AS / size);
        if let Projection::Perspective(ref mut p) = *projection {
            let want_far = 400_000.0 * (scale as f32).max(1.0);
            if (p.far - want_far).abs() > 1.0 {
                p.far = want_far;
            }
        }
    }
}

/// How far a viewer `size` tall sees (metres; the fog's visibility, where 5% of what is there is
/// still seen): `SEEN` for a person, less for the smaller (a tiny's world is large to them: 250 m),
/// within what the coarsest ring draws (`rings::COARSEST`, about 700 m about the viewer).
fn seen_to(size: f32) -> f32 {
    SEEN * (size / DRAWN_AS).powf(0.25)
}

/// How far a viewer sees on a landscape (phase T), drawn past the rings to its edge (`far`): a
/// person to the mountains (`SEEN_FAR`), the tiny out to ~520 m so distant mountains retain soft
/// atmospheric depth rather than becoming a flat opaque fog cutout.
fn seen_far(size: f32) -> f32 {
    SEEN_FAR * (size / DRAWN_AS).powf(0.62)
}

fn size_name(size: f32) -> String {
    let named = SIZES.iter().find(|(_, h)| (h / size - 1.0).abs() < 0.01).map(|(s, _)| s.name());
    let tall = if size < 1.0 { format!("{:.1} cm", size * 100.0) } else { format!("{size:.1} m") };
    match named {
        Some(n) => format!("{n}, {tall}"),
        None => tall,
    }
}

/// What runs after the HUD is Bevy's own: animation, transforms, rendering.
fn after_hud() {
    hang::at("Bevy, after the HUD (transforms, rendering)");
}

#[allow(clippy::too_many_arguments)]
fn hud(
    mut text: Query<&mut Text, With<Hud>>,
    cursor: Query<&CursorOptions, With<PrimaryWindow>>,
    player: Res<Player>,
    chunks: Res<Chunks>,
    visuals: Res<SceneVisuals>,
    sculpt: Res<Sculpt>,
    place: Res<PlaceMode>,
    refine: Res<refine::Refine>,
    build: Res<build::Build>,
    trial: Option<Res<trial::Trial>>,
    carry: Res<CarryState>,
    diagnostics: Res<DiagnosticsStore>,
    area: Res<Area>,
    world: NonSend<Live>,
) {
    hang::at("the HUD (hud)");
    let shared = world.0.shared();
    let world: &World = &world.0;
    let Ok(mut text) = text.single_mut() else { return };
    let b = &player.body;
    let fps = diagnostics.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed()).unwrap_or(0.0);
    let doing = if let Some((id, k)) = world.seat_of(&sculpt.player_id) {
        let seat = world.seat_place(id, k).map_or_else(String::new, |p| p.offer.name);
        let working = world.work_of(&sculpt.player_id).and_then(|(w, c)| world.control_place(w, c)).map_or_else(String::new, |c| format!(", working its {}", c.offer.name));
        // The seat's own control (the rower's oars): how to work it, as long as one sits there.
        let worked = world.runtime.affordances_of(id).and_then(|a| a.controls.iter().find(|c| c.seat == Some(k)).map(|c| c.axes.clone()));
        let keys = match worked {
            Some(axes) if !axes.is_empty() => format!(
                " (W/S {}{}{}, C or Space get up)",
                axes[0],
                axes.get(1).map_or_else(String::new, |a| format!(", A/D {a}")),
                axes.get(2).map_or_else(String::new, |a| format!(", arrows {a}"))
            ) + &world.runtime.affordances_of(id).and_then(|a| a.controls.iter().find(|c| c.seat == Some(k)).and_then(|c| c.buttons.first().cloned())).map_or_else(String::new, |b| format!(" (Shift {b})")),
            _ => " (C or Space get up)".to_string(),
        };
        // A body of parts: how fast it goes, and what it is in.
        let keys = match world.vehicle(id) {
            Some(v) if world.is_vehicle(id) => format!("{keys}, {:.1} m/s", (v.v[0] * v.v[0] + v.v[1] * v.v[1] + v.v[2] * v.v[2]).sqrt()),
            _ => keys,
        };
        format!("sitting in {}'s {seat}{working}{keys}", world.element_name(id))
    } else if let Some((id, c)) = world.work_of(&sculpt.player_id) {
        let place = world.control_place(id, c);
        let control = place.as_ref().map_or_else(String::new, |c| c.offer.name.clone());
        let axes = place.map(|c| c.offer.axes).unwrap_or_default();
        let keys = match axes.first() {
            Some(a) => format!(" (W/S {a}{}, F or Space let go)", axes.get(1).map_or_else(String::new, |b| format!(", A/D {b}"))),
            None => " (F or Space let go)".to_string(),
        };
        format!("holding {}'s {control}{keys}", world.element_name(id))
    } else if b.seat.is_some() {
        "sitting".to_string()
    } else if let Some(g) = player.gathering {
        format!("about to {} to {}", if g.to > b.size { "grow" } else { "shrink" }, size_name(g.to))
    } else if let Some(c) = b.change {
        format!("{} to {}", if c.to > c.from { "growing" } else { "shrinking" }, size_name(c.to))
    } else {
        match b.on {
            Some(m) => format!("on {}", m.name()),
            None => "in the air".into(),
        }
    };
    let c = chunks.counts;
    let feet = b.seat.map_or(b.feet, |s| s.at);
    let here = world.mode_where(&sculpt.player_id, feet.map(|c| c as f32));
    let holes = if c.holes > 0 { format!(", {} not yet stood in for", c.holes) } else { String::new() };
    let mods_note = if !world.edits.is_empty() || !world.placed.is_empty() || world.dirty {
        format!("  /  {} edits, {} elements{}", world.edits.len(), world.placed.len(), if world.dirty { "*" } else { "" })
    } else {
        String::new()
    };
    let tile_note = if area.tile_names.len() > 1 {
        let cur = [(feet[0] / WIDTH as f64).floor() as i32, (feet[2] / WIDTH as f64).floor() as i32];
        area.tile_names
            .iter()
            .find(|(at, _)| *at == cur)
            .map(|(_, name)| format!("  /  in {name} ({}, {})", cur[0], cur[1]))
            .unwrap_or_default()
    } else {
        String::new()
    };
    let size_label = match world.active_character(&sculpt.player_id) {
        Some(c) => format!("{} [{}]", size_name(b.size), c.spec.body.name),
        None => size_name(b.size),
    };
    let mut s = format!(
        "{size_label}  /  {doing}  /  mode: {}{} (U)  /  tool: {} (N){tile_note}{mods_note}\n{fps:.0} frames a second  /  {} chunks shown, {} being made{holes}, {} ahead  /  {}k triangles ({}k scene)\nat {:.3}, {:.3}, {:.3}",
        here.name(),
        if here == world.mode { "" } else { " on this tile" },
        sculpt.tool.short_name(),
        c.shown,
        c.waiting,
        c.ahead,
        (c.triangles + visuals.triangles) / 1000,
        visuals.triangles / 1000,
        feet[0],
        feet[1],
        feet[2]
    );
    if let Some(trial) = trial {
        s += &format!("\n{}", trial.lines(world.clock));
    }
    if let Some(shared) = shared {
        s += &format!("\n{}", shared.standing());
        s += &beside::plots_near(world, &sculpt.player_id, feet);
    }
    // Land (V): notices on one's things, given by one, and what was sent back to one.
    let me = sculpt.player_id.as_str();
    for (id, by, left) in world.notices_to(me) {
        s += &format!("\nNOTICE: {by} sends your {} back in {:.0} min unless you take it away", world.element_name(id), (left / 60.0).ceil());
    }
    for (id, n) in world.notices_given(me) {
        let left = world.notice_left(n);
        let when = if left > 0.0 { format!("{:.0} min more", (left / 60.0).ceil()) } else { "run out: 6 sends it back".into() };
        s += &format!("\nyour notice on {}'s {}: {when}", world.owner_of(id).unwrap_or("no one"), world.element_name(id));
    }
    let back = world.returned_to(me).len();
    if back > 0 {
        s += &format!("\nSENT BACK to you: {back} thing{} (8 puts it down again)", if back == 1 { "" } else { "s" });
    }
    let inv = world.inventory(&sculpt.player_id);
    if world.counts_material_in(here) && !inv.is_empty() {
        let pace = (world.carry_speed_factor(&sculpt.player_id, b.size) * 100.0).round() as i32;
        s += &format!("\nPACK: {} (pace {pace}%) — {}", format_mass(inv.total_mass_kg()), inv.summary());
    }
    // What is left to burn in the engine one sits over or holds.
    let mine = world.seat_of(me).map(|(id, _)| id).into_iter().chain(world.held_by(me).map(|h| h.id));
    for id in mine.flat_map(|id| [id].into_iter().chain(world.goes_along(id).into_iter().filter(move |&e| e != id))) {
        if let Some((has, most)) = world.fuel(id) {
            s += &format!("\nFUEL: {}  {:.1} of {:.1} MJ{}", world.element_name(id), has as f32 / 1e6, most as f32 / 1e6, if has == 0 { "  — empty (Shift+K puts wood in)" } else { "" });
        }
    }
    let grabbed = cursor.single().is_ok_and(|c| c.grab_mode != CursorGrabMode::None);
    if let Some(item) = &carry.held {
        let orient = if item.flat { "horizontal" } else { "upright" };
        let yaw_deg = item.yaw.to_degrees().rem_euclid(360.0).round() as i32;
        let tilt_deg = item.pitch.to_degrees().round() as i32;
        let speed_pct = (item.speed_factor * 100.0).round() as i32;
        let edges = world.edges_in_hand(&sculpt.player_id);
        let left = edges.iter().map(|e| format!("{} {:.0}% left", e.name, 100.0 * live::tools::left(e.worn, e.lasts))).collect::<Vec<_>>().join(", ");
        if item.working {
            let does = edges.first().map_or("use", |e| e.does.verb());
            s += &format!("\nIN HAND: {} ({})  /  {left}  (LMB {does}, G set down, Shift+G fit or take off a piece, X put back)", item.name, format_mass(item.physics.world_mass_kg));
        } else {
        s += &format!(
            "\nCARRY: {} ({}, pace {}%)  /  {orient}  /  yaw {yaw_deg}° tilt {tilt_deg:+}°  (LMB/G place, H flip flat, R/T turn, Wheel tilt, RMB/X cancel)",
            item.name,
            format_mass(item.physics.world_mass_kg),
            speed_pct
        );
        if let Err(why) = &item.there {
            s += &format!("\n{why}");
        }
        }
    } else if sculpt.active {
        let r = sculpt.radius(b.size);
        let r_str = plateau_engine::laws::length(r);
        let hint = if !grabbed {
            "  [click window to lock mouse]"
        } else if sculpt.aim.is_none() {
            "  [aim at a surface within reach]"
        } else {
            ""
        };
        let less = sculpt.carves_less(b.size).map(|r| format!("  [{} takes {} here]", sculpt.tool.short_name(), length(r))).unwrap_or_default();
        let mat = sculpt.material();
        let stock = if here == WorldMode::World {
            format!(" [have {}]", format_mass(inv.get(mat)))
        } else {
            String::new()
        };
        s += &format!(
            "\nSCULPT: {}  /  {}{stock}  /  radius {r_str}{less}{hint}  (LMB add, RMB/X carve, Tab shape, R mat, Wheel size, Ctrl+S save)",
            sculpt.preset.name(),
            mat.name()
        );
    } else if place.active {
        let hint = if !grabbed {
            "  [click window to lock mouse]"
        } else if place.aim.is_none() {
            "  [aim at a surface within reach]"
        } else {
            ""
        };
        if let Some(el) = place.current() {
            let kind = if el.is_sdf() { "SDF" } else { "Scene" };
            if let Some(snap) = place.fitted.as_ref().filter(|s| s.module == el.module) {
                let keys = if snap.turns { format!("  /  yaw {}°  (LMB place, O again, R/T turn it, Wheel free)", place.yaw_deg()) } else { "  (LMB place, O again, R/T or Wheel free)".into() };
                s += &format!("\nPLACE: {} [FITTED {:.3}x]  /  {}{keys}", el.name, snap.transform.scale, snap.summary);
            } else {
                let sc = place.placement_scale(b.size);
                let most = if place.is_most(b.size) { ", as large as it may be" } else { "" };
                let deg = place.yaw_deg();
                s += &format!(
                    "\nPLACE: {} [{kind}]  /  scale {sc:.2}x{most}  /  yaw {deg}°{hint}  (LMB place, O fit opening or hang on wall, RMB/X remove, Tab next, / find, R/T rotate, Wheel scale, Ctrl+R rescan)",
                    el.name
                );
            }
        } else {
            s += "\nPLACE: (no .wasm elements found — run ./elements/build.sh or plateau make-element)";
        }
        if let Some(why) = place.why_not(b.size) {
            s += &format!("\n{why}");
        }
        if let Some(line) = bounds::told(world, &place, b.size) {
            s += &format!("\n{line}: the box about it");
        }
        if let Some(line) = place.search_line() {
            s += &format!("\n{line}");
        }
    }
    for lines in refine.lines().into_iter().chain(build.lines(world)) {
        s += &format!("\n{lines}");
    }
    for (name, size, at) in &area.places {
        let far = ((at[0] - feet[0]).powi(2) + (at[1] - feet[1]).powi(2) + (at[2] - feet[2]).powi(2)).sqrt();
        if far < 2.0 * b.size.min(size.height()) as f64 {
            s += &format!("\nhere: {name}, a place for the {}", size.name());
        } else if player.flags && flags::flagged(*size) {
            let far = if far < 1.0 { format!("{:.0} cm", far * 100.0) } else { format!("{far:.1} m") };
            s += &format!("\nflag: {name}, for the {}: {far} {}", size.name(), flags::compass(feet, *at));
        }
    }
    // A tile that does not meet the landscape (made on it: workshop mode, world mode does not open
    // it; made before it: blended, in either mode), when standing in it or next to it: how many
    // places are posted (`joins.rs`) and the first's why (phase T).
    for tile in &world.broken_joins {
        let at = tile.at;
        let (dx, dz) = (b.feet[0] / WIDTH as f64 - at[0] as f64, b.feet[2] / WIDTH as f64 - at[1] as f64);
        if (-1.0..2.0).contains(&dx) && (-1.0..2.0).contains(&dz) {
            let places: usize = tile.broken.iter().map(|j| j.places.len()).sum();
            let made = if tile.reads_landscape { "" } else { ", made before the landscape and blended," };
            s += &format!("\njoin: the tile at {}, {}{made} does not meet the landscape at {places} places (posted): {}", at[0], at[1], tile.broken[0].why);
        }
    }
    if let Some((said, until)) = &player.said
        && Instant::now() < *until
    {
        s += &format!("\n{said}");
    }
    if let Some((noted, until)) = &player.noted
        && Instant::now() < *until
    {
        s += &format!("\n{noted}");
    }
    text.0 = shown(&s);
}

/// `text`, line for line, as the window's font can show it: it has no degree sign and no dash (hand
/// test, S2: a box was seen for each).
fn shown(text: &str) -> String {
    text.split('\n').map(beside::plain).collect::<Vec<_>>().join("\n")
}

/// Behind text over the world, and beneath it: read over pale rock and snow as over dark water (hand
/// test, S4).
fn legible() -> impl Bundle {
    (BackgroundColor(Color::srgba(0.04, 0.05, 0.07, 0.42)), TextShadow { offset: Vec2::splat(1.0), color: Color::srgba(0.0, 0.0, 0.0, 0.9) })
}

fn screenshot(mut commands: Commands, keys: Res<ButtonInput<KeyCode>>) {
    if keys.just_pressed(KeyCode::F12) {
        let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/shots");
        std::fs::create_dir_all(&folder).ok();
        let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs();
        let path = folder.join(format!("{since}.png"));
        println!("screenshot: {}", path.display());
        // Said once the picture is taken, below what is read just then: that is what it is taken of
        // (hand test, G22: the line took the reading's place, in the picture too).
        let said = format!("screenshot: {}", path.display());
        let tell = move |_: On<ScreenshotCaptured>, mut player: ResMut<Player>| player.note(said.clone());
        commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path)).observe(tell);
    }
}

struct Stop {
    name: std::borrow::Cow<'static, str>,
    size: f32,
    at: [f64; 2],
    yaw: f32,
    pitch: f32,
    then: Option<f32>,
    walk: Option<(f32, bool)>,
    /// The character to be there (`Some("")`: yourself), and whether to walk sideways past the
    /// camera, so the figure is seen from its side (the characters tour).
    character: Option<String>,
    sideways: bool,
    /// An element placed for the stop, and what the player does with it (the seats tour).
    seat: Option<SeatStop>,
    /// How high to stand the player from, looking down for the ground (the land tour: a peak is
    /// hundreds of metres up); otherwise just above nought.
    from: Option<f64>,
}

/// What the seats tour does at a stop (phase M): sits on a bench, rows a boat (from its rower's
/// thwart), or pushes a handcart by its handle; the module, where it is put and turned.
#[derive(Clone, Copy)]
enum SeatStop {
    Bench,
    Boat,
    Cart,
}

impl SeatStop {
    fn module(self) -> &'static str {
        match self {
            SeatStop::Bench => "elements/modules/bench.wasm",
            SeatStop::Boat => "elements/modules/boat.wasm",
            SeatStop::Cart => "elements/modules/cart.wasm",
        }
    }
}

#[derive(Resource)]
struct Tour {
    folder: PathBuf,
    stops: Vec<Stop>,
    next: usize,
    phase: Phase,
    written: String,
    /// The element the seats tour's stop sat in or took hold of.
    working: Option<u32>,
    /// What the stop's size change did, if it changes size (`then`).
    watch: Option<Watch>,
}

/// What a size change at a stop did (phase W): when it was asked, began and ended; how many chunks
/// were made before it began; and the frames in which chunks were swapped, from when it was asked
/// until the stop is measured, and of them those while it changed.
struct Watch {
    asked: Instant,
    began: Option<(Instant, usize)>,
    ended: Option<Instant>,
    swapped: usize,
    frames: usize,
    while_changing: usize,
    midway: bool,
}

impl Watch {
    /// Taken up each frame of the stop.
    fn frame(&mut self, player: &Player, chunks: &Chunks, name: &str, folder: &Path, commands: &mut Commands) {
        let changing = player.body.change.is_some();
        if changing && self.began.is_none() {
            self.began = Some((Instant::now(), chunks.counts.made));
        }
        if !changing && self.began.is_some() && self.ended.is_none() {
            self.ended = Some(Instant::now());
        }
        let now = chunks.counts.swapped;
        if now > self.swapped {
            self.frames += 1;
            self.while_changing += changing as usize;
            self.swapped = now;
        }
        // A picture halfway through it, to see what is shown while it changes.
        if let Some((began, _)) = self.began
            && changing
            && !self.midway
            && began.elapsed().as_secs_f32() >= 0.5 * body::CHANGE_SECONDS
        {
            self.midway = true;
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(folder.join(format!("{name}-midway.png"))));
        }
    }

    fn said(&self, to: f32) -> String {
        let Some((began, made)) = self.began else { return format!("; never began to change to {}", size_name(to)) };
        let changed = self.ended.map_or_else(|| "not yet done".to_string(), |e| format!("changed in {:.2} s", (e - began).as_secs_f32()));
        format!(
            "; asked to be {}: began after {:.2} s, {made} chunks made first, {changed}; chunks swapped in {} frames ({} chunks), {} of them while it changed",
            size_name(to),
            (began - self.asked).as_secs_f32(),
            self.frames,
            self.swapped,
            self.while_changing,
        )
    }
}

enum Phase {
    Arrive,
    /// Waiting for the chunks where the stop stands to be made, before it changes size to the
    /// size given.
    Settle(Instant, f32),
    Wait(Instant),
    Measure { arrived: Instant, settled: Instant, made: usize, took: (Duration, Duration, plateau_engine::spent::Spent), frames: Vec<f32>, holey: usize, most: usize },
    Shot(usize),
}

impl Tour {
    fn new(folder: PathBuf) -> Tour {
        use std::f32::consts::FRAC_PI_2;
        let [tiny, person] = sizes();
        let stops = vec![
            Stop { name: "person-at-the-start".into(), size: person, at: START, yaw: 0.0, pitch: -0.05, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "person-at-the-crack".into(), size: person, at: [52.4, 30.0], yaw: -FRAC_PI_2, pitch: -0.55, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "person-under-the-bench".into(), size: person, at: [40.0, 21.5], yaw: 0.0, pitch: 0.55, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "person-shrunk-at-the-crack".into(), size: person, at: [53.4, 30.0], yaw: -FRAC_PI_2, pitch: -1.38, then: Some(tiny), walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "tiny-at-the-crack".into(), size: tiny, at: [53.62, 30.0], yaw: -FRAC_PI_2, pitch: 0.05, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "tiny-in-the-cave".into(), size: tiny, at: [54.0, 30.25], yaw: 0.35, pitch: 0.0, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "tiny-on-the-pond".into(), size: tiny, at: [24.37, 36.82], yaw: 0.6, pitch: -0.08, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            // Before the crack, the wall 19 and 21 cm off: two rings of the tiny's chunks draw it,
            // and drew its moss and mortar straight from the one and rugged from the other (played
            // 2026-12-13).
            Stop { name: "tiny-before-the-crack-21-cm-off".into(), size: tiny, at: [53.49, 29.985], yaw: -FRAC_PI_2, pitch: -0.1, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "tiny-before-the-crack-19-cm-off".into(), size: tiny, at: [53.512, 29.989], yaw: -FRAC_PI_2, pitch: -0.1, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            // The pond's lily pads from its south shore, 6 to 16 m off, and from 15 m further: they
            // were drawn smaller the further they were, and gone from about 12 m (played 2026-12-13).
            Stop { name: "person-south-of-the-pond".into(), size: person, at: [22.0, 26.5], yaw: std::f32::consts::PI, pitch: -0.3, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "person-far-south-of-the-pond".into(), size: person, at: [22.0, 15.0], yaw: std::f32::consts::PI, pitch: -0.15, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            // The meadow of `pond-sketched` (the lawn outside the garden's wall): the tiny among
            // the blades it scatters, standing and walking (`WORLD_PLAN.md`, phase Q).
            Stop { name: "tiny-in-the-meadow".into(), size: tiny, at: [56.0, 56.0], yaw: 1.2, pitch: -0.12, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "tiny-walking-in-the-meadow".into(), size: tiny, at: [56.0, 56.0], yaw: 1.57, pitch: -0.1, then: None, walk: Some((4.0, false)), character: None, sideways: false, seat: None, from: None },
            Stop { name: "person-in-the-meadow".into(), size: person, at: [56.0, 56.0], yaw: 1.2, pitch: -0.2, then: None, walk: None, character: None, sideways: false, seat: None, from: None },
            Stop { name: "person-running-in-at-the-gate".into(), size: person, at: START, yaw: 0.0, pitch: -0.1, then: None, walk: Some((4.0, true)), character: None, sideways: false, seat: None, from: None },
            Stop { name: "tiny-running-along-the-wall".into(), size: tiny, at: [53.62, 30.12], yaw: 0.0, pitch: -0.05, then: None, walk: Some((4.0, true)), character: None, sideways: false, seat: None, from: None },
        ];
        Tour { folder, stops, next: 0, phase: Phase::Arrive, written: String::new(), working: None, watch: None }
    }

    /// The seats tour (`--seats-tour`, phase M): sitting on a bench, rowing the boat on the garden's
    /// pond, pushing a handcart over the lawn, each seen from behind and to the side; and those who sit from
    /// all round.
    fn seats(folder: PathBuf) -> Tour {
        let person = sizes()[1];
        let stop = |name: &'static str, at: [f64; 2], yaw: f32, walk: Option<(f32, bool)>, seat: SeatStop| Stop {
            name: name.into(),
            size: person,
            at,
            yaw,
            pitch: -0.3,
            then: None,
            walk,
            character: None,
            sideways: false,
            seat: Some(seat),
            from: None,
        };
        let stops = vec![
            stop("sitting-on-the-bench", [32.0, 44.0], 2.4, None, SeatStop::Bench),
            stop("rowing-the-boat", [22.0, 36.0], 0.6, Some((2.5, false)), SeatStop::Boat),
            stop("pushing-the-cart", [36.0, 48.0], 0.5, Some((2.5, false)), SeatStop::Cart),
            // How the clothes lie on one who sits: before them, beside them and over them, on a common seat and a low one.
            stop("on-the-bench-from-the-front", [28.0, 46.0], 3.4, None, SeatStop::Bench),
            stop("on-the-bench-from-the-side", [31.0, 49.0], 1.5, None, SeatStop::Bench),
            Stop { pitch: -1.2, ..stop("on-the-bench-from-above", [36.0, 53.0], 3.4, None, SeatStop::Bench) },
            stop("in-the-boat-from-the-front", [23.0, 39.5], -1.3, None, SeatStop::Boat),
            Stop { pitch: -1.2, ..stop("in-the-boat-from-above", [26.0, 38.0], -1.3, None, SeatStop::Boat) },
        ];
        Tour { folder, stops, next: 0, phase: Phase::Arrive, written: String::new(), working: None, watch: None }
    }

    /// The far tour (`--far-tour`, phase Y), on the pond with the forest east of it and the
    /// windmill north of it (as played 2026-12-05): from the forest looking back over the pond to
    /// the windmill, from the pond's north edge at the windmill, the tiny on the pond's meadow
    /// looking east at the forest, and from the windmill's lookout over the other two. What is seen far off, and what it costs.
    fn far(folder: PathBuf) -> Tour {
        let [tiny, person] = sizes();
        let stop = |name: &'static str, size: f32, at: [f64; 2], yaw: f32, pitch: f32| Stop {
            name: name.into(),
            size,
            at,
            yaw,
            pitch,
            then: None,
            walk: None,
            character: None,
            sideways: false,
            seat: None,
            from: None,
        };
        let stops = vec![
            stop("person-in-the-forest-looking-north-west", person, [111.0, 61.0], 0.75, -0.08),
            stop("person-at-the-pond-looking-north", person, [32.0, 8.0], 0.0, 0.0),
            stop("tiny-in-the-meadow-looking-east", tiny, [56.0, 56.0], -1.4, 0.02),
            // 15 m up, on the windmill's lookout stone: over the pond and the forest, as the
            // quadcopter saw them.
            stop("person-on-the-lookout-looking-south-east", person, [51.0, -50.5], -2.36, -0.2),
            // And south over the pond (played 2026-12-05: its brook drawn empty, a trunk missing).
            stop("person-on-the-lookout-looking-south", person, [51.0, -50.5], 2.91, -0.25),
            // Rowing in the windmill's brook, looked down on (played 2026-12-05: 21 frames a
            // second there), and sat under its arch, the rower's head in the stone and the camera
            // backed out of it.
            Stop { walk: Some((4.0, false)), seat: Some(SeatStop::Boat), ..stop("rowing-in-the-windmill-brook", person, [23.24, -18.26], 0.0, -0.6) },
            Stop { seat: Some(SeatStop::Boat), ..stop("sitting-under-the-windmill-arch", person, [31.03, -20.42], 0.0, -0.1) },
        ];
        Tour { folder, stops, next: 0, phase: Phase::Arrive, written: String::new(), working: None, watch: None }
    }

    /// The size tour (`--size-tour`, phase W): shrinking and growing at the garden's crack, in the
    /// meadow and by the pond, each from where the other size stands. Each size change says how
    /// long its chunks were made for before it began, and in how many frames chunks were swapped.
    /// Then the tiny in the meadow, standing and walking, the blades about it bowed.
    fn sizes(folder: PathBuf) -> Tour {
        use std::f32::consts::{FRAC_PI_2, PI};
        let [tiny, person] = sizes();
        let stop = |name: &'static str, size: f32, at: [f64; 2], yaw: f32, pitch: f32, then: f32| Stop {
            name: name.into(),
            size,
            at,
            yaw,
            pitch,
            then: Some(then),
            walk: None,
            character: None,
            sideways: false,
            seat: None,
            from: None,
        };
        let stops = vec![
            stop("person-shrinking-at-the-crack", person, [53.4, 30.0], -FRAC_PI_2, -1.38, tiny),
            stop("tiny-growing-at-the-crack", tiny, [53.62, 30.0], -FRAC_PI_2, 0.05, person),
            stop("person-shrinking-in-the-meadow", person, [56.0, 56.0], 1.2, -0.35, tiny),
            stop("tiny-growing-in-the-meadow", tiny, [56.0, 56.0], 1.2, -0.12, person),
            stop("person-shrinking-south-of-the-pond", person, [22.0, 26.5], PI, -0.3, tiny),
            // The tiny among the meadow's blades, standing and walking: those about its feet bow
            // away from it (seen from behind, `--behind`).
            Stop { then: None, ..stop("tiny-standing-in-the-meadow", tiny, [56.0, 56.0], 1.2, -0.25, tiny) },
            Stop { then: None, walk: Some((3.0, false)), ..stop("tiny-walking-in-the-meadow", tiny, [56.0, 56.0], 1.2, -0.25, tiny) },
        ];
        Tour { folder, stops, next: 0, phase: Phase::Arrive, written: String::new(), working: None, watch: None }
    }

    /// The land tour (`--land-tour`, phase T; with `--landscape`): from the garden north over the
    /// wilderness to the mountains, out in the wilderness (a person and the tiny), beside the
    /// landscape's river nearest the garden (across it, and along it downstream over tiles), on the
    /// shore of the lake nearest it, on the coast looking out to sea, and on the highest peak near
    /// the garden looking back south. Each stop found from the landscape, so the tour holds for any
    /// seed. With `first_break` (a tile
    /// and a place on its edge where its join breaks), first a stop outside that tile looking at
    /// the place, where it is posted (`joins.rs`). With tiles made on the landscape (`made`, those
    /// given beside the garden), at each join of two of them a river crosses, a stop on its bank
    /// looking downstream across the join. On the road from the garden, and on a path near its
    /// lake. On the bridge nearest the garden, and below it on its river's bank.
    fn land(folder: PathBuf, land: &plateau_engine::landscape::Landscape, first_break: Option<([i32; 2], [f32; 3])>, made: &[[i32; 2]]) -> Tour {
        let [tiny, person] = sizes();
        let stop_owned = |name: std::borrow::Cow<'static, str>, size: f32, at: [f32; 2], yaw: f32, pitch: f32| Stop {
            name,
            size,
            at: [at[0] as f64, at[1] as f64],
            yaw,
            pitch,
            then: None,
            walk: None,
            character: None,
            sideways: false,
            seat: None,
            from: Some(land.height(at[0], at[1]).max(land.sea) as f64 + 4.0),
        };
        let stop = |name: &'static str, size: f32, at: [f32; 2], yaw: f32, pitch: f32| stop_owned(name.into(), size, at, yaw, pitch);
        // Facing along `(dx, dz)` (a body's forward is `(-sin yaw, -cos yaw)`).
        let facing = |dx: f32, dz: f32| (-dx).atan2(-dz);
        let near_river = |x: f32, z: f32, by: f32| land.courses.iter().any(|c| c.points.iter().any(|q| (q[0] - x).hypot(q[1] - z) < by + c.width));
        let [sx, sz] = [START[0] as f32, START[1] as f32];
        // Out in the wilderness: north of the garden, above the sea and clear of rivers.
        let wild = (0..40).map(|k| [sx + 40.0 * (k % 5) as f32, sz - 500.0 - 60.0 * (k / 5) as f32]).find(|&[x, z]| land.height(x, z) > land.sea + 2.0 && !near_river(x, z, 60.0)).unwrap_or([sx, sz - 500.0]);
        // The river nearest the garden, at least 200 m out: across it, and along it downstream.
        let mut best: Option<(f32, [f32; 2], [f32; 2], f32)> = None;
        for c in &land.courses {
            for w in c.points.windows(2) {
                let (x, z) = ((w[0][0] + w[1][0]) / 2.0, (w[0][1] + w[1][1]) / 2.0);
                let far = (x - sx).hypot(z - sz);
                let along = [w[1][0] - w[0][0], w[1][1] - w[0][1]];
                if far > 200.0 && best.is_none_or(|b| far < b.0) && along[0].hypot(along[1]) > 1.0 {
                    best = Some((far, [x, z], along, c.width));
                }
            }
        }
        let mut stops = Vec::new();
        if let Some((at, [x, _, z])) = first_break {
            // Out from the edge it is on, eight metres, looking back at it.
            let (lx, lz) = (x - WIDTH * at[0] as f32, z - WIDTH * at[1] as f32);
            let out = [(lx, [-1.0, 0.0]), (WIDTH - lx, [1.0, 0.0]), (lz, [0.0, -1.0]), (WIDTH - lz, [0.0, 1.0])];
            let [ox, oz] = out.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap().1;
            stops.push(stop("person-outside-a-broken-join", person, [x + 8.0 * ox, z + 8.0 * oz], facing(-ox, -oz), -0.15));
        }
        stops.extend([
            stop("person-in-the-garden-looking-north", person, [sx, sz], 0.0, 0.06),
            stop("person-in-the-wilderness-looking-north", person, wild, 0.0, 0.04),
            stop("tiny-in-the-wilderness", tiny, wild, 0.5, 0.02),
        ]);
        if let Some((_, [x, z], [dx, dz], width)) = best {
            let l = dx.hypot(dz);
            let (ax, az) = (dx / l, dz / l);
            // Its left bank, by its width and a little more.
            let out = width / 2.0 + 10.0;
            let (lx, lz) = (x + az * out, z - ax * out);
            stops.push(stop("person-across-a-river", person, [lx, lz], facing(-az, ax), -0.12));
            stops.push(stop("person-along-a-river-downstream", person, [lx - ax * 4.0, lz - az * 4.0], facing(ax * 0.9 - az * 0.3, az * 0.9 + ax * 0.3), -0.08));
        }
        // On the road from the garden, 250 m out, looking along it; and on a path, 20 m before its
        // lake, looking on to it.
        for (kind, from_end, name) in [(plateau_engine::landscape::WayKind::Road, false, "person-on-the-road-from-the-garden"), (plateau_engine::landscape::WayKind::Path, true, "person-on-a-path-to-a-lake")] {
            let Some(w) = land.ways.iter().find(|w| w.kind == kind) else { continue };
            let mut pts: Vec<[f32; 3]> = w.points.clone();
            if from_end {
                pts.reverse();
            }
            let (mut gone, want) = (0.0, if from_end { 20.0 } else { 250.0 });
            for s in pts.windows(2) {
                let len = (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1]);
                if gone + len >= want && len > 0.1 {
                    let t = (want - gone) / len;
                    let at = [s[0][0] + (s[1][0] - s[0][0]) * t, s[0][1] + (s[1][1] - s[0][1]) * t];
                    let (dx, dz) = (s[1][0] - s[0][0], s[1][1] - s[0][1]);
                    let (dx, dz) = if from_end { (-dx, -dz) } else { (dx, dz) };
                    stops.push(stop(name, person, at, facing(dx, dz), -0.1));
                    break;
                }
                gone += len;
            }
        }
        // The bridge nearest the garden: on its deck looking along the road, and on the river's
        // bank sixteen metres downstream of it, looking back up at it.
        if let Some(b) = land.bridges.iter().min_by(|a, b| (a.centre[0] - sx).hypot(a.centre[1] - sz).total_cmp(&(b.centre[0] - sx).hypot(b.centre[1] - sz))) {
            stops.push(stop("person-on-a-bridge", person, b.centre, facing(b.ahead[0], b.ahead[1]), -0.08));
            let mut river: Option<(f32, [f32; 2], f32)> = None;
            for c in &land.courses {
                for w in c.points.windows(2) {
                    let (across, _) = plateau_engine::landscape::way_nearest(w, b.centre[0], b.centre[1]);
                    let (dx, dz) = (w[1][0] - w[0][0], w[1][1] - w[0][1]);
                    let l = dx.hypot(dz);
                    if l > 0.1 && river.is_none_or(|r| across < r.0) {
                        river = Some((across, [dx / l, dz / l], c.width));
                    }
                }
            }
            if let Some((_, [ax, az], width)) = river {
                let out = width / 2.0 + 4.0;
                let at = [b.centre[0] + ax * 16.0 + az * out, b.centre[1] + az * 16.0 - ax * out];
                stops.push(stop("person-below-a-bridge", person, at, facing(b.centre[0] - at[0], b.centre[1] - at[1]), 0.02));
            }
        }
        // Where a river crosses the join of two made tiles: twelve metres upstream, on its left
        // bank, looking down it across the join.
        for c in &land.courses {
            for w in c.points.windows(2) {
                let (a, b) = (w[0], w[1]);
                let (ta, tb) = ([(a[0] / WIDTH).floor() as i32, (a[1] / WIDTH).floor() as i32], [(b[0] / WIDTH).floor() as i32, (b[1] / WIDTH).floor() as i32]);
                if ta == tb || !made.contains(&ta) || !made.contains(&tb) || (ta[0] - tb[0]).abs() + (ta[1] - tb[1]).abs() != 1 {
                    continue;
                }
                let axis = if ta[0] != tb[0] { 0 } else { 1 };
                let line = ta[axis].max(tb[axis]) as f32 * WIDTH;
                let t = (line - a[axis]) / (b[axis] - a[axis]);
                let p = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
                let l = (b[0] - a[0]).hypot(b[1] - a[1]);
                let (ax, az) = ((b[0] - a[0]) / l, (b[1] - a[1]) / l);
                let out = c.width / 2.0 + 3.0;
                let at = [p[0] - ax * 12.0 + az * out, p[1] - az * 12.0 - ax * out];
                let name = format!("person-where-a-river-crosses-from-{},{}-to-{},{}", ta[0], ta[1], tb[0], tb[1]);
                stops.push(stop_owned(name.into(), person, at, facing(ax - az * 0.25, az + ax * 0.25), -0.18));
            }
        }
        // The lake nearest the garden at least 150 m off: on its shore nearest its deepest point,
        // a little above its water, looking across to that point.
        let (first, n) = (land.first(), land.across());
        let at_point = |k: u32| (first + (k as usize % n) as f32 * 8.0, first + (k as usize / n) as f32 * 8.0);
        let nearest_lake = land
            .lakes
            .iter()
            .filter_map(|l| {
                let (mx, mz) = l.cells.iter().map(|&k| at_point(k)).fold((0.0, 0.0), |(a, b), (x, z)| (a + x, b + z));
                let mid = (mx / l.cells.len() as f32, mz / l.cells.len() as f32);
                let far = (mid.0 - sx).hypot(mid.1 - sz);
                (far > 150.0 && l.cells.len() >= 40).then_some((far, mid, l))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, _, lake)) = nearest_lake {
            let deepest = lake.cells.iter().map(|&k| at_point(k)).min_by(|a, b| land.height(a.0, a.1).total_cmp(&land.height(b.0, b.1))).unwrap();
            let shore = lake
                .cells
                .iter()
                .map(|&k| at_point(k))
                .filter(|&(x, z)| (lake.level + 0.4..lake.level + 2.5).contains(&land.height(x, z)))
                .min_by(|a, b| (a.0 - deepest.0).hypot(a.1 - deepest.1).total_cmp(&(b.0 - deepest.0).hypot(b.1 - deepest.1)));
            if let Some((x, z)) = shore {
                stops.push(stop("person-on-a-lake-shore", person, [x, z], facing(deepest.0 - x, deepest.1 - z), -0.12));
            }
        }
        // The coast: south from the garden to where the land goes under the sea, 40 m short of it.
        if let Some(k) = (1..2000).find(|&k| land.height(sx, sz + 8.0 * k as f32) < land.sea) {
            stops.push(stop("person-on-the-coast-looking-south", person, [sx, sz + 8.0 * k as f32 - 40.0], std::f32::consts::PI, -0.06));
        }
        // The highest peak within 3.5 km, looking back south over the land.
        let mut peak = ([sx, sz], f32::MIN);
        for i in -110..=110 {
            for j in -110..=110 {
                let (x, z) = (sx + 32.0 * i as f32, sz + 32.0 * j as f32);
                let h = land.height(x, z);
                if (x - sx).hypot(z - sz) < 3500.0 && h > peak.1 {
                    peak = ([x, z], h);
                }
            }
        }
        stops.push(stop("person-on-the-peak-looking-south", person, peak.0, std::f32::consts::PI, -0.2));
        Tour { folder, stops, next: 0, phase: Phase::Arrive, written: String::new(), working: None, watch: None }
    }

    /// The characters tour (`--characters-tour`): yourself, then each character module, standing,
    /// walking and running sideways past the camera on the garden's lawn, seen from behind.
    fn characters(folder: PathBuf, modules: &[String]) -> Tour {
        let mut stops = Vec::new();
        let who = std::iter::once(("yourself".to_string(), String::new())).chain(
            modules.iter().map(|m| (std::path::Path::new(m).with_extension("").iter().rev().find(|c| *c != "character").map_or(m.clone(), |c| c.to_string_lossy().into_owned()), m.clone())),
        );
        for (name, module) in who {
            for (what, walk) in [("standing", None), ("walking", Some((2.5, false))), ("running", Some((2.0, true)))] {
                stops.push(Stop { name: format!("{name}-{what}").into(), size: sizes()[1], at: [30.0, 44.0], yaw: 0.0, pitch: -0.25, then: None, walk, character: Some(module.clone()), sideways: true, seat: None, from: None });
            }
        }
        Tour { folder, stops, next: 0, phase: Phase::Arrive, written: String::new(), working: None, watch: None }
    }
}

#[allow(clippy::too_many_arguments)]
fn go_on_tour(
    mut commands: Commands,
    mut tour: ResMut<Tour>,
    mut player: ResMut<Player>,
    mut world: NonSendMut<Live>,
    mut chunks: ResMut<Chunks>,
    sculpt: Res<Sculpt>,
    time: Res<Time>,
    mut exit: MessageWriter<AppExit>,
    drawn: Query<&ViewVisibility, With<Mesh3d>>,
) {
    let tour = &mut *tour;
    let me = sculpt.player_id.as_str();
    if let (Some(watch), Some(stop)) = (tour.watch.as_mut(), tour.stops.get(tour.next)) {
        watch.frame(&player, &chunks, &stop.name, &tour.folder, &mut commands);
    }
    match &mut tour.phase {
        Phase::Arrive => {
            let Some(stop) = tour.stops.get(tour.next) else {
                std::fs::write(tour.folder.join("tour.txt"), &tour.written).expect("tour.txt written");
                print!("{}", tour.written);
                exit.write(AppExit::Success);
                return;
            };
            let mut body = {
                let mut combined = world.0.combined();
                let from = stop.from.unwrap_or(0.1) + stop.size as f64 * 0.5;
                let mut body = Body::standing(&mut combined, [stop.at[0], from, stop.at[1]], stop.size).expect("the area asked");
                body.yaw = stop.yaw;
                body
            };
            if let Some(module) = &stop.character {
                let action = if module.is_empty() { live::Action::Unbecome } else { live::Action::Become { module: module.clone(), params: Vec::new(), seed: None } };
                let outcome = world.0.apply(live::Actor { id: me, body: &mut body }, action);
                if let live::Outcome::Denied(why) = outcome {
                    tour.written += &format!("{}: {why}\n", stop.name);
                }
                // Stood on the ground at its own height.
                let mut combined = world.0.combined();
                let size = body.size;
                if let Ok(stood) = Body::standing(&mut combined, [stop.at[0], 0.1 + size as f64 * 0.5, stop.at[1]], size) {
                    body.feet = stood.feet;
                    body.on = stood.on;
                }
            }
            if let Some(what) = stop.seat {
                // The element put down by the stop, and the player at it: on its seat, or at its handle.
                let (pos, yaw) = match what {
                    SeatStop::Bench => ([stop.at[0] as f32, 0.0, stop.at[1] as f32 - 1.0], 0.0),
                    SeatStop::Boat => ([stop.at[0] as f32, -0.3, stop.at[1] as f32], -std::f32::consts::FRAC_PI_2),
                    SeatStop::Cart => ([stop.at[0] as f32, 0.0, stop.at[1] as f32 - 1.6], 0.0),
                };
                let place = live::Action::Place { module: what.module().into(), pos, yaw, rot: None, scale: 1.0, fitted: false, opening: None, seed: Some(5), params: Vec::new() };
                let id = match world.0.apply_settled(live::Actor { id: me, body: &mut body }, place) {
                    live::Outcome::Done(s) => s.added.first().copied(),
                    other => {
                        tour.written += &format!("{}: {other:?}\n", stop.name);
                        None
                    }
                };
                if let Some(id) = id {
                    let outcome = match what {
                        SeatStop::Bench | SeatStop::Boat => {
                            if let Some(p) = world.0.seat_place(id, 0) {
                                body.feet = [p.at[0] as f64, p.at[1] as f64, p.at[2] as f64 + 0.3];
                            }
                            world.0.apply(live::Actor { id: me, body: &mut body }, live::Action::Sit { id, seat: 0 })
                        }
                        SeatStop::Cart => {
                            if let Some(c) = world.0.control_place(id, 0) {
                                let mut combined = world.0.combined();
                                if let Ok(b) = Body::standing(&mut combined, [c.at[0] as f64, c.at[1] as f64 + 1.0, c.at[2] as f64 + 0.35], body.size) {
                                    body.feet = b.feet;
                                }
                            }
                            world.0.apply(live::Actor { id: me, body: &mut body }, live::Action::Work { id, control: 0, inputs: plateau_engine::Inputs::default(), dt: 1.0 / 60.0 })
                        }
                    };
                    if !outcome.is_done() {
                        tour.written += &format!("{}: {outcome:?}\n", stop.name);
                    }
                    tour.working = Some(id);
                }
            }
            (player.body, player.pitch, player.eye, player.focus, player.intent, player.gathering) = (body, stop.pitch, None, None, Intent::default(), None);
            chunks.clear_made();
            tour.watch = None;
            if let Some(to) = stop.then {
                // Asked once the chunks where it stands are made, as a player would ask it.
                tour.phase = Phase::Settle(Instant::now(), to);
                return;
            }
            tour.phase = Phase::Wait(Instant::now());
        }
        Phase::Settle(arrived, to) => {
            if chunks.counts.waiting == 0 && arrived.elapsed() > Duration::from_millis(500) || arrived.elapsed() > Duration::from_secs(60) {
                let to = *to;
                let mut combined = world.0.combined();
                change_size(&mut player, &mut combined, to);
                chunks.clear_made();
                tour.watch = Some(Watch { asked: Instant::now(), began: None, ended: None, swapped: 0, frames: 0, while_changing: 0, midway: false });
                tour.phase = Phase::Wait(Instant::now());
            }
        }
        Phase::Wait(arrived) => {
            let waited = arrived.elapsed();
            let still = player.body.change.is_none() && player.gathering.is_none();
            if still && chunks.counts.waiting == 0 && waited > Duration::from_millis(200) || waited > Duration::from_secs(60) {
                let c = chunks.counts;
                tour.phase =
                    Phase::Measure { arrived: *arrived, settled: Instant::now(), made: c.made, took: (c.total, c.slowest, c.spent), frames: Vec::new(), holey: 0, most: 0 };
            }
        }
        Phase::Measure { arrived, settled, made, took, frames, holey, most } => {
            let stop = &tour.stops[tour.next];
            if settled.elapsed() > Duration::from_secs(1) {
                frames.push(time.delta_secs());
                *holey += (chunks.counts.holes > 0) as usize;
                *most = (*most).max(chunks.counts.holes);
                if let (Some(id), Some(_)) = (tour.working, stop.walk) {
                    // Rowing or pushing: the oars or the handle worked, as W does.
                    let inputs = plateau_engine::Inputs { control: 0, axes: vec![1.0, 0.25], buttons: 0 };
                    world.0.apply(live::Actor { id: me, body: &mut player.body }, live::Action::Work { id, control: 0, inputs, dt: time.delta_secs().clamp(1e-3, 0.1) });
                } else if let Some((_, run)) = stop.walk {
                    player.intent = if stop.sideways { Intent { right: 1.0, run, ..Intent::default() } } else { Intent { forward: 1.0, run, ..Intent::default() } };
                }
            }
            if settled.elapsed() <= Duration::from_secs(1) {
                chunks.counts.longest = Duration::ZERO;
            }
            let done = match stop.walk {
                Some((seconds, _)) => frames.iter().sum::<f32>() >= seconds,
                None => frames.len() >= 240,
            };
            if !done {
                return;
            }
            player.intent = Intent::default();
            let walked = if stop.walk.is_some() {
                format!(
                    "; going, {} chunks made, {holey} of {} frames with holes, at most {most}, choosing and placing chunks {:.1} ms at most",
                    chunks.counts.made - *made,
                    frames.len(),
                    chunks.counts.longest.as_secs_f32() * 1000.0
                )
            } else {
                String::new()
            };
            frames.sort_by(f32::total_cmp);
            let mean = frames.iter().sum::<f32>() / frames.len() as f32;
            let c = chunks.counts;
            let calls = drawn.iter().filter(|v| v.get()).count();
            let each = |d: Duration| d.as_secs_f32() * 1000.0 / (*made).max(1) as f32;
            let spent = took.2;
            let changed = match (&tour.watch, stop.then) {
                (Some(watch), Some(to)) => watch.said(to),
                _ => String::new(),
            };
            tour.written += &format!(
                "{}: {:.0} frames a second (worst frame {:.1} ms); {} chunks shown, {}k triangles, {calls} meshes drawn; {made} chunks made in {:.2} s, \
                 {:.1} ms each (asking the area {:.1}, edits {:.1}, elements {:.1}, meshing {:.1}), the slowest {:.0} ms{walked}{changed}\n",
                stop.name,
                1.0 / mean,
                frames[frames.len() - 1] * 1000.0,
                c.shown,
                c.triangles / 1000,
                (*settled - *arrived).as_secs_f32(),
                each(took.0),
                each(spent.area),
                each(spent.edits),
                each(spent.elements),
                each(spent.meshing),
                took.1.as_secs_f32() * 1000.0,
            );
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(tour.folder.join(format!("{}.png", stop.name))));
            tour.phase = Phase::Shot(15);
        }
        Phase::Shot(left) => {
            if *left == 0 {
                if tour.working.take().is_some() {
                    world.0.apply(live::Actor { id: me, body: &mut player.body }, live::Action::Leave);
                }
                tour.next += 1;
                tour.phase = Phase::Arrive;
            } else {
                *left -= 1;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<CliArgs, String> {
        parse_cli(args.iter().map(|s| s.to_string()), PathBuf::from("areas/modules/garden.wasm"))
    }

    #[test]
    fn parse_cli_accepts_flags_and_rejects_unknown_flags() {
        let cli = parse(&["--seed", "42", "--tile", "1,-2:foo.wasm", "--mode", "world", "--behind", "custom.wasm"]).unwrap();
        assert_eq!(cli.seed, 42);
        assert!(cli.module_given);
        assert_eq!(cli.module, PathBuf::from("custom.wasm"));
        assert!(cli.behind);
        assert_eq!(cli.mode_arg, Some(WorldMode::World));
        assert_eq!(cli.extra_tiles, vec![([1, -2], PathBuf::from("foo.wasm"))]);

        // Unknown flags must fail instead of being treated as a module path!
        let err = parse(&["--definitely-not-a-flag"]).unwrap_err();
        assert!(err.contains("unknown option"), "{err}");

        // Invalid --tile syntax must fail cleanly.
        assert_eq!(parse(&["--trial", "made/elements/oak"]).unwrap().trial_arg, Some(PathBuf::from("made/elements/oak")));
        assert!(parse(&["--trial", "made/elements/oak", "--save", "mine.plateau"]).unwrap_err().contains("a world of its own"));
        assert!(parse(&["--tile", "bad"]).is_err());
    }

    #[test]
    fn coming_in_to_a_server_takes_a_name_and_no_world_of_ones_own() {
        assert_eq!(parse(&["--connect", "potato", "--player", "ann"]).unwrap().connect.as_deref(), Some("potato"));
        for (args, why) in [
            (&["--connect", "potato"][..], "--player"),
            (&["--connect", "potato", "--player", "ann", "custom.wasm"], "an area"),
            (&["--connect", "potato", "--player", "ann", "--save", "a.plateau"], "--save"),
            (&["--password", "word"], "--connect"),
        ] {
            let err = parse(args).unwrap_err();
            assert!(err.contains(why), "{args:?}: {err}");
        }
    }

    #[test]
    fn reading_an_element_leaves_its_pending_wake_alone() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let save = WorldSave::load(&root.join("engine/tests/corpus/smart/garden-gauges.plateau")).unwrap();
        let (mut world, _) = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap();
        let before = world.hash();
        assert_eq!(element_reading(&mut world, 1, None).as_deref(), Some("Water gauge - wet since tick 0, 119 ticks old, updated 59 ticks ago (tick 60), next wake at 120, now 7 of 16 wet, then stays wet"));
        assert_eq!(element_reading(&mut world, 2, None).as_deref(), Some("Water gauge - dry since tick 0, 119 ticks old, updated 59 ticks ago (tick 60), next wake at 120, now dry, then stays dry"));
        assert_eq!(element_reading(&mut world, 3, None), None);
        assert_eq!(world.hash(), before);
    }

    #[test]
    fn inspecting_and_snapping_to_a_branch_leave_the_world_unchanged() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let save = WorldSave::load(&root.join("engine/tests/corpus/smart/growing-oak-60.plateau")).unwrap();
        let (mut world, _) = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap();
        let before = world.hash();
        let oak = element_reading(&mut world, 1, None).unwrap();
        assert!(oak.starts_with("Growing oak - sapling since tick 60, 60 ticks old, next wake at 120"), "{oak}");
        assert!(oak.contains("anchor #7"));
        // The dry acorn's wake at 60 kept its stage: an update since it began.
        let acorn = element_reading(&mut world, 2, None).unwrap();
        assert!(acorn.starts_with("Growing oak - acorn since tick 0, 60 ticks old, updated 0 ticks ago (tick 60)"), "{acorn}");
        let snap = |id| place::anchor_snap(&world, id, [20.31, 0.26, 24.0], "elements/modules/branch-platform.wasm", 0.0, 1.0);
        assert_eq!(snap(1).unwrap().transform.pos, [20.3125, 0.07 + 0.1875, 24.0]);
        assert!(snap(2).is_none());
        assert_eq!(world.hash(), before);
    }

    #[test]
    fn a_water_check_and_wake_are_both_visible_until_the_wick_dries() {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        let corpus = root.join("engine/tests/corpus/smart");
        let save = WorldSave::load(&corpus.join("wick-59.plateau")).unwrap();
        let (mut world, _) = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap();
        let log = ActionLog::read(&corpus.join("wick-dry.jsonl")).unwrap();
        live::replay(&mut world, &log[..2]).unwrap();
        let before = world.hash();
        assert_eq!(element_reading(&mut world, 2, None).as_deref(), Some("Cotton wick - wet since tick 0, 59 ticks old, next wake at 60, now dry, last reading wet, water check at 60, then dry"));
        assert_eq!(world.hash(), before);
        live::replay(&mut world, &log[2..]).unwrap();
        assert_eq!(element_reading(&mut world, 2, None).as_deref(), Some("Cotton wick - dry since tick 60, 63 ticks old, watching water, now dry, last reading dry"));
    }

    #[test]
    fn a_sapling_parked_out_of_its_room_says_why() {
        use plateau_engine::live::{Action, Actor};
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
        // The kept garden at tick 60, its sapling planted where the world allowed 3.69 m.
        let text = std::fs::read_to_string(root.join("engine/tests/corpus/smart/growing-oak-60.plateau")).unwrap();
        let text = text.replacen("[1.56,3.7,1.53]", "[1.56,3.69,1.53]", 1);
        let (mut world, _) = World::open(WorldSave::from_text(&text).unwrap(), None, &root, Limits::default(), ModuleCheck::Strict, 1.7).unwrap();
        let mut body = plateau_engine::body::Body::of_size(1.7);
        body.feet = [20.0, 0.0, 26.0];
        for _ in 0..15 {
            world.apply_settled(Actor { id: "ann", body: &mut body }, Action::Advance { ticks: 4 });
        }
        let reading = element_reading(&mut world, 1, None).unwrap();
        assert!(reading.starts_with("Growing oak - sapling since tick 60, 120 ticks old, stopped, now wet, now space clear, refused: Growing oak would grow to 3.7 m. Its room here is 3.69 m, the room it was planted with, anchor"), "{reading}");
    }

    #[test]
    fn the_hud_says_only_what_its_font_has() {
        assert_eq!(shown("yaw 30° tilt −5° — 2 m²\nPACK: 3 kg"), "yaw 30 deg tilt -5 deg - 2 m2\nPACK: 3 kg");
    }

    #[test]
    fn hud_length_formats_centimetres_without_ten_x_bug() {
        // Regression test: 0.5 m brush radius must format as "50.0 cm", not "500.0 cm".
        assert_eq!(length(0.5), "50.0 cm");
        assert_eq!(length(0.017), "1.7 cm");
        assert_eq!(length(1.7), "1.70 m");
    }
}

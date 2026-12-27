//! `plateau`, Plateau's command line (POC_PLAN.md, steps 5 and 6).
//!
//! - `plateau make "<words>" [--sketch MAP.png] [--name NAME]`: Claude makes an area of the words
//!   (and optional sketch map), into `made/NAME/` (`area.rs` and `area.wasm` if it kept every law,
//!   its pictures, every round in `rounds/`, `sketch.png` if given, and `log.md`). Walk it with
//!   `cargo run --release -p plateau-play -- made/NAME/area.wasm`.
//! - `plateau test-set [NAME ...]`: the five requests of the test set (or those named), one after
//!   another, each into `made/NAME/`, and what came of each into `made/results.md`.
//!   With `--landscape FILE --at GX,GZ` (WORLD_PLAN.md, phase T), it is made as that tile of the
//!   landscape: told the landscape over its square, judged and pictured as that tile, and held to
//!   meet the landscape at every edge (`laws::meets_the_landscape`), so it meets its neighbours
//!   without being told their borders.
//! - `plateau check NAME [--sketch MAP.png]`: `made/NAME/area.rs`, changed by hand, built, checked
//!   and held to the laws (including `made/NAME/sketch.png` or `--sketch` if present, and the
//!   landscape it was made on, or one given); if it keeps every law, its module and pictures are
//!   made again.
//! - `plateau landscape [--seed N] [--reach TILES] [--shape mainland|island]`: a landscape made from its seed and shape, written with
//!   its picture under `landscapes/`, its hash printed.
//! - `plateau make-element "<words>" [--name NAME] [--from REF|NAME] [--new] [--yes]`: a standalone
//!   element of the words, into `made/elements/NAME/` (`workshop.rs`). Unless `--new`, the Gallery is
//!   searched first, and an entry that answers the words is offered (to configure, place or remix)
//!   without asking Claude. Then Claude is asked for its brief alone (`brief.rs`): what it will do,
//!   what of the words cannot be, and the tests that show the rest. It is printed and left in the
//!   folder to be read and changed; `--brief NAME` goes on from there (`--yes` does so at once):
//!   Claude writes it, it is built, judged and tested, and what broke goes back, a few times. If it
//!   never keeps everything, its last draft and what was last said of it stay in the folder, and
//!   `--brief NAME` goes on from that. With `--from`, it is made from a Gallery entry (whose tests it
//!   is held to) or another made element. With a site (below), it is made for that site: told its
//!   measures, shown it, and held to fit it.
//! - `plateau make-character "<words>" …`: the same for a character, into `made/characters/NAME/`.
//! - `plateau check-element NAME`: an element changed by hand, built and held to the laws, to its
//!   brief and tests if it has any, and to the site it was made for (`element.site` beside it) or one
//!   given. `check-character` likewise.
//! - `plateau measure [--out FILE.site]`: a site measured and printed, nothing made.
//! - `plateau gallery …`: the local Gallery (ISLAND_PLAN.md, I4; `gallery.rs`): modules kept by
//!   their hash, found by what they are, inspected, pictured, configured, placed and remixed.
//! - `plateau blueprint …`: something built by hand kept as a design, and a design tried at a site,
//!   approved, built there and gone on with (`blueprint.rs`). None of it asks a model.
//! - `plateau design "<words>" --save WORLD.plateau --at X,Y,Z [--turn QUARTERS] [--around REF]`: a
//!   design of the words for that site (`design.rs`), into `made/blueprints/NAME/`: a rough one first,
//!   to be agreed to (`--on NAME --approve`) or said of what is to be otherwise (`--on NAME "<words>"`),
//!   then the exact one. Unless `--new`, what the Gallery has is offered first. `--around` a design that
//!   stands there already, such as one captured from what was built by hand: Claude is told it, and must
//!   leave it as it is. What it draws up is built on a copy of the world, and what cannot be goes back to
//!   it. Nothing is built: that is `plateau blueprint start`. `--on NAME` alone judges what is in the
//!   folder, changed by hand or not, and goes on from it. `--project N` looks at what was built by a
//!   design as it stands, and makes the design better; `plateau blueprint change` then builds what differs.
//! - `plateau inspect …`: the inspector (`inspect/`, `WORLD_PLAN.md` phase K): `gen` makes the code
//!   map; `load`, `why ID`, `trace SEQ`, `owns MODULE`, `serve` are `plateau-inspect`'s.
//!
//! A site is `--site FILE.site` (as `plateau-play` writes them with `I`; the world beside it, as
//! `FILE.plateau`, is used if it is there), or `--at X,Y,Z` in `--save WORLD.plateau` and/or `--area
//! AREA`, seen `--from X,Y,Z` (or from nowhere), by someone `--size tiny|person` (or metres
//! tall). `--fit auto|cavity|ground|span|wall|none` says which law of fitting it is held to; `--place` puts the
//! element made into `--save`'s world, where it was made to go.
//!
//! Claude is asked through the Claude Code command line with the owner's own login (`claude -p`), and
//! only with a verified subscription. Account settings govern paid usage credits (`claude.rs`).
//! `--writer agy` asks another; `--writer script --script FOLDER` asks no one, and answers with the
//! files in the folder, in order.

use std::path::{Path, PathBuf};

use plateau_engine::atlas::Side;
use plateau_engine::body::Body;
use plateau_engine::graph::Opening;
use plateau_engine::live::{Action, Actor, Outcome, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::edit::{WorldSave, surface_normal};
use plateau_engine::sketch::Sketch;
use plateau_engine::{Limits, OpenWorld, SiteContext, SiteProbe, Wasm, laws};
use plateau_engine::gallery::{Gallery, Kind};
use plateau_engine::trial::Tests;
use plateau_make::brief::Brief;
use plateau_make::claude::{Agy, Claude};
use plateau_make::gallery::{lineage_in, remix_dir};
use plateau_make::workshop::{Job, agree, agreed, begin, held_to, make, report};
use plateau_make::{
    Builder, FitLaw, Judged, Made, Neighbor, SEED, Scripted, Settings, Site, Writer, character_guide, element_guide, element_guide_at, guide,
    judge_on, load_land, load_neighbors, log, make_on, OnLand, parse_tile, pictures_on, save_land, save_neighbors, seam_pictures, site_pictures,
};

/// Who plays in this window, unless told otherwise (`--player`).
const LOCAL_PLAYER: &str = "local";

/// The test set (POC_PLAN.md, step 5): five requests, kept, made again whenever the guide or the
/// SDK changes.
const TEST_SET: [(&str, &str); 5] = [
    ("table", "A wooden kitchen table with a village of tiny people living under it."),
    ("headland", "A headland ending in a cliff, a lighthouse on it, and smugglers' tunnels only the tiny fit."),
    ("pond", "A pond with lily pads the tiny use as stepping stones, reeds, and a mossy rock."),
    ("forest", "A forest where the trees' roots hold houses for the tiny and trails wind between trunks for a person."),
    ("castle", "A ruined castle whose mossy stone cracks hold tiny chambers and whose keep a person can explore."),
];

fn slug(words: &str) -> String {
    let s: String = words
        .split_whitespace()
        .take(4)
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-')
        .take(32)
        .collect();
    let trimmed = s.trim_matches('-');
    if trimmed.is_empty() { "made".into() } else { trimmed.into() }
}

/// Positional arguments after a subcommand, skipping `--flag value` pairs and boolean flags.
fn test_set_names(args: &[String]) -> Vec<&str> {
    const WITH_VALUE: &[&str] = &["--writer", "--model", "--landscape", "--at", "--sketch", "--beside", "--name"];
    let mut out = Vec::new();
    let mut i = 1;
    while i < args.len() {
        let a = args[i].as_str();
        if WITH_VALUE.contains(&a) {
            i += 2;
        } else if a.starts_with("--") {
            i += 1;
        } else {
            out.push(a);
            i += 1;
        }
    }
    out
}

fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter().position(|a| a == name).map(|i| args.get(i + 1).cloned().unwrap_or_else(|| usage()))
}

fn flags(args: &[String], name: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        if args[i] == name {
            out.push(args.get(i + 1).cloned().unwrap_or_else(|| usage()));
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

fn resolve_area(repo: &Path, spec: &str) -> Result<PathBuf, String> {
    let direct = PathBuf::from(spec);
    if direct.exists() {
        return Ok(direct);
    }
    let rel = repo.join(spec);
    if rel.exists() {
        return Ok(rel);
    }
    let made = repo.join("made").join(spec).join("area.wasm");
    if made.exists() {
        return Ok(made);
    }
    let carried = repo.join("areas/modules").join(format!("{spec}.wasm"));
    if carried.exists() {
        return Ok(carried);
    }
    Err(format!("area not found: `{spec}` (tried path, made/{spec}/area.wasm, areas/modules/{spec}.wasm)"))
}

fn parse_beside(repo: &Path, specs: &[String]) -> Result<Vec<Neighbor>, String> {
    let mut out = Vec::new();
    for spec in specs {
        let Some((side_s, area_s)) = spec.split_once(':') else {
            return Err(format!("--beside takes SIDE:AREA (e.g. west:pond-sketched), got `{spec}`"));
        };
        let side = Side::from_name(side_s).ok_or_else(|| format!("unknown side `{side_s}` (expected north, east, south, or west)"))?;
        let path = resolve_area(repo, area_s)?;
        out.push(Neighbor::load(side, path, SEED)?);
    }
    Ok(out)
}

fn main() {
    // The repository's own path, without `make/..` in it, so the paths it prints are plain.
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let repo = repo.canonicalize().unwrap_or(repo);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("make") => {
            let words = args.get(1).cloned().unwrap_or_else(|| usage());
            let name = flag(&args, "--name").unwrap_or_else(|| slug(&words));
            let sketch = flag(&args, "--sketch").map(PathBuf::from);
            let beside = flags(&args, "--beside");
            parse_beside(&repo, &beside).and_then(|neighbors| {
                let land = on_land(&args)?;
                one(&repo, &name, &words, sketch.as_deref(), &neighbors, land.as_ref(), &args).map(|made| println!("{}", log(&words, &made)))
            })
        }
        Some("landscape") => landscape(&repo, &args),
        Some("test-set") => {
            let named = test_set_names(&args);
            let mut failed = None;
            for (name, words) in TEST_SET.iter().filter(|(n, _)| named.is_empty() || named.contains(n)) {
                match one(&repo, name, words, None, &[], None, &args) {
                    Ok(made) => {
                        let row = format!(
                            "| {name} | {words} | {} | {} | {} | {} | {:.0} min | ${:.2} |\n",
                            if made.kept.is_some() { "yes" } else { "no" },
                            made.rounds.len(),
                            made.fixes,
                            if made.looked { "yes" } else { "no" },
                            made.seconds / 60.0,
                            made.cost()
                        );
                        std::fs::write(repo.join("made").join(name).join("row.md"), row).ok();
                    }
                    Err(e) => {
                        eprintln!("{name}: {e}");
                        failed = Some(e);
                    }
                }
            }
            // Every area of the test set made so far, by this run or another.
            let mut results = String::from(
                "# The test set\n\n| Area | Request | Kept every law | Rounds | Fixes | Look | Took | At the API's prices |\n|---|---|---|---|---|---|---|---|\n",
            );
            for (name, _) in TEST_SET {
                results += &std::fs::read_to_string(repo.join("made").join(name).join("row.md")).unwrap_or_default();
            }
            std::fs::write(repo.join("made/results.md"), &results).ok();
            println!("{results}");
            failed.map_or(Ok(()), Err)
        }
        Some("check") => {
            let name = args.get(1).cloned().unwrap_or_else(|| usage());
            let sketch = flag(&args, "--sketch").map(PathBuf::from);
            let beside = flags(&args, "--beside");
            parse_beside(&repo, &beside).and_then(|neighbors| check(&repo, &name, sketch.as_deref(), &neighbors, on_land(&args)?))
        }
        Some("check-pair") => {
            let a = args.get(1).cloned().unwrap_or_else(|| usage());
            let side_s = args.get(2).cloned().unwrap_or_else(|| usage());
            let b = args.get(3).cloned().unwrap_or_else(|| usage());
            check_pair(&repo, &a, &side_s, &b)
        }
        Some("make-element") => make_thing(&repo, Kind::Element, &args),
        Some("check-element") => {
            let name = args.get(1).cloned().unwrap_or_else(|| usage());
            site_of(&repo, &args).and_then(|site| check_element(&repo, &name, site))
        }
        Some("make-character") => make_thing(&repo, Kind::Character, &args),
        Some("check-character") => {
            let name = args.get(1).cloned().unwrap_or_else(|| usage());
            check_character(&repo, &name)
        }
        Some("look-character") => {
            let name = args.get(1).cloned().unwrap_or_else(|| usage());
            look_character(&repo, &name, flag(&args, "--out"), flag(&args, "--cell").and_then(|c| c.parse().ok()).unwrap_or(220))
        }
        Some("measure") => site_of(&repo, &args).and_then(|site| {
            let site = site.ok_or("measure needs a site: --site FILE.site, or --at X,Y,Z with --save and/or --area")?;
            println!("{}\n\n{}", site.context.summary(), site.context.describe_for_prompt());
            match flag(&args, "--out") {
                Some(out) => site.context.save(Path::new(&out)).map_err(|e| format!("{out}: {e:#}")),
                None => Ok(()),
            }
        }),
        Some("inspect") => inspect(&repo, &args[1..]),
        Some("gallery") => plateau_make::gallery::run(&repo, &args[1..]).map(|out| println!("{}", out.trim_end())),
        Some("blueprint") => plateau_make::blueprint::run(&repo, &args[1..]).map(|out| println!("{}", out.trim_end())),
        Some("design") => design(&repo, &args),
        _ => usage(),
    };
    if let Err(e) = result {
        eprintln!("plateau: {e}");
        std::process::exit(1);
    }
}

/// `plateau inspect …`: the inspector (`inspect/`, phase K), run as its own program so that nothing
/// of it is linked here: `gen` makes the code map (`inspect/gen.sh`); anything else is
/// `plateau-inspect`'s, from beside this program if it was built, else through cargo.
fn inspect(repo: &Path, args: &[String]) -> Result<(), String> {
    let status = if args.first().map(String::as_str) == Some("gen") {
        std::process::Command::new(repo.join("inspect/gen.sh")).args(&args[1..]).status()
    } else {
        let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("plateau-inspect"))).filter(|p| p.exists());
        match beside {
            Some(exe) => std::process::Command::new(exe).args(args).status(),
            None => std::process::Command::new("cargo").args(["run", "-q", "--release", "--manifest-path"]).arg(repo.join("Cargo.toml")).args(["-p", "plateau-inspect", "--"]).args(args).status(),
        }
    };
    match status {
        Ok(s) if s.success() => Ok(()),
        Ok(s) => Err(format!("the inspector stopped: {s}")),
        Err(e) => Err(format!("the inspector: {e}")),
    }
}

/// `plateau landscape`: a landscape made from its seed (WORLD_PLAN.md, phase T), written where
/// `--out` says (by default `landscapes/seed-N-reach-R.landscape`), its hash printed (what a save
/// names it by), and a map of it beside it (`.png`).
fn landscape(repo: &Path, args: &[String]) -> Result<(), String> {
    use plateau_engine::landscape::{Landscape, Shape, Spec};
    let seed: u64 = flag(args, "--seed").map(|s| s.parse().map_err(|e| format!("--seed: {e}"))).transpose()?.unwrap_or(1);
    let reach: i32 = flag(args, "--reach").map(|s| s.parse().map_err(|e| format!("--reach: {e}"))).transpose()?.unwrap_or(64);
    let shape = flag(args, "--shape").map(|s| Shape::from_name(&s).ok_or_else(|| format!("--shape {s}: mainland or island"))).transpose()?.unwrap_or_default();
    let pixels: usize = flag(args, "--picture").map(|s| s.parse().map_err(|e| format!("--picture: {e}"))).transpose()?.unwrap_or(1024);
    let out = flag(args, "--out").map(PathBuf::from).unwrap_or_else(|| {
        let named = match shape {
            Shape::Mainland => format!("seed-{seed}-reach-{reach}"),
            other => format!("{}-seed-{seed}-reach-{reach}", other.name()),
        };
        repo.join(format!("landscapes/{named}.landscape"))
    });
    let started = std::time::Instant::now();
    let land = Landscape::make(Spec { seed, reach, shape });
    let made = started.elapsed().as_secs_f32();
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out, land.encode()).map_err(|e| format!("{}: {e}", out.display()))?;
    let picture = out.with_extension("png");
    let w = std::io::BufWriter::new(std::fs::File::create(&picture).map_err(|e| format!("{}: {e}", picture.display()))?);
    let mut encoder = png::Encoder::new(w, pixels as u32, pixels as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.write_header().and_then(|mut h| h.write_image_data(land.picture(pixels).as_flattened())).map_err(|e| e.to_string())?;
    let (lo, hi) = land.heights().iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
    println!(
        "{}: sha256 {} ({made:.1} s; {} m across, heights {lo:.0} to {hi:.0} m, the sea at {} m, {} rivers, {} lakes, {} roads and {} paths, {:.1} km of ways, {} bridges)\n{}",
        out.display(),
        land.hash(),
        2 * reach * 64,
        land.sea,
        land.courses.len(),
        land.lakes.len(),
        land.ways.iter().filter(|w| w.kind == plateau_engine::landscape::WayKind::Road).count(),
        land.ways.iter().filter(|w| w.kind == plateau_engine::landscape::WayKind::Path).count(),
        land.ways.iter().flat_map(|w| w.points.windows(2)).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum::<f32>() / 1000.0,
        land.bridges.len(),
        picture.display()
    );
    Ok(())
}

fn usage() -> ! {
    eprintln!(
        "plateau make \"<words>\" [--sketch MAP.png] [--name NAME] [--beside SIDE:AREA ...] [--landscape FILE --at GX,GZ]\n\
         plateau make-element \"<words>\" [--name NAME] [--from REF|NAME] [--new] [--yes] [SITE [--fit auto|cavity|ground|span|wall|none] [--place [--accept-changed-modules]]]\n\
         plateau make-character \"<words>\" [--name NAME] [--from REF|NAME] [--new] [--yes]\n\
         plateau make-element|make-character --brief NAME [--save WORLD.plateau --place]\n\
         plateau test-set [NAME ...]\n\
         plateau check NAME [--sketch MAP.png] [--beside SIDE:AREA ...] [--landscape FILE --at GX,GZ]\n\
         plateau check-pair AREA_A SIDE AREA_B\n\
         plateau check-element NAME [SITE [--fit auto|cavity|ground|span|wall|none]]\n\
         plateau check-character NAME\n\
         plateau look-character NAME|MODULE.wasm [--out SHEET.png] [--cell PIXELS]\n\
         plateau measure SITE [--out FILE.site]\n\
         plateau landscape [--seed N] [--reach TILES] [--shape mainland|island] [--out FILE.landscape] [--picture PIXELS]\n\
         plateau inspect gen | load … | why ID | trace SEQ | owns MODULE | serve  (plateau-inspect; `plateau inspect` alone says more)\n\
         plateau gallery import|publish|search|inspect|preview|configure|place|remix|describe|index|verify …  (`plateau gallery` alone says more)\n\
         plateau design \"<words>\" --save WORLD.plateau --at X,Y,Z [--turn QUARTERS] [--around REF | --from REF] [--name NAME] [--size tiny|person|METRES] [--player P] [--new] [--exact]: a rough design first\n\
         plateau design --on NAME [--approve] [\"<words>\"]: agreed to, or what is to be otherwise\n\
         plateau design --project N --save WORLD.plateau [\"<words>\"]: what was built looked at, and made better\n\
         plateau blueprint check|capture|survey|preview|start|build|step|look|approve|cancel|down|change|status …  (`plateau blueprint` alone says more)\n\
         SITE: --site FILE.site | --at X,Y,Z [--save WORLD.plateau] [--area AREA] [--seed N] [--from X,Y,Z] [--size tiny|person|METRES]"
    );
    std::process::exit(2)
}

fn make_writer(guide_file: &Path, dir: &Path, args: &[String]) -> Result<Box<dyn Writer>, String> {
    let kind = flag(args, "--writer")
        .or_else(|| std::env::var("PLATEAU_WRITER").ok())
        .unwrap_or_else(|| "claude".to_string());
    let model = flag(args, "--model").or_else(|| std::env::var("PLATEAU_MODEL").ok());
    match kind.as_str() {
        "claude" => Ok(Box::new(Claude::with_model(guide_file, dir, model.as_deref()))),
        "agy" => Ok(Box::new(Agy::new(guide_file, dir, model.as_deref()))),
        // No model: the answers in a folder's files, in the order of their names.
        "script" => Ok(Box::new(Scripted::of_folder(Path::new(&flag(args, "--script").ok_or("--writer script needs --script FOLDER")?))?)),
        other => Err(format!("unknown --writer `{other}` (expected `claude`, `agy` or `script`)")),
    }
}

/// One area made, into `made/NAME/`, the folder emptied first.
/// The tile of a landscape the arguments name (`--landscape FILE --at GX,GZ`), if they name one.
fn on_land(args: &[String]) -> Result<Option<OnLand>, String> {
    match (flag(args, "--landscape"), flag(args, "--at")) {
        (Some(path), Some(at)) => OnLand::load(Path::new(&path), parse_tile(&at)?).map(Some),
        (Some(_), None) => Err("--landscape needs --at GX,GZ: which tile of it the area is".into()),
        (None, Some(_)) => Err("--at GX,GZ needs --landscape FILE".into()),
        (None, None) => Ok(None),
    }
}

fn one(repo: &Path, name: &str, words: &str, sketch: Option<&Path>, neighbors: &[Neighbor], land: Option<&OnLand>, args: &[String]) -> Result<Made, String> {
    let dir = repo.join("made").join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    // Its own work folder, so areas can be made side by side.
    let work = repo.join("target/plateau-make").join(name);
    let builder = Builder::new(repo, &work)?;
    let guide_file = work.join("guide.md");
    std::fs::write(&guide_file, guide(repo)?).map_err(|e| e.to_string())?;
    let mut writer = make_writer(&guide_file, &dir, args)?;
    let made = make_on(&mut *writer, &builder, words, sketch, neighbors, land, &dir, Settings::default(), &mut |line| eprintln!("{name}: {line}"))?;
    std::fs::write(dir.join("log.md"), log(words, &made)).map_err(|e| e.to_string())?;
    // The build's own copies are not kept; the rounds and the kept version are.
    std::fs::remove_dir_all(dir.join("build")).ok();
    Ok(made)
}

/// `made/NAME/area.rs` built and judged; kept (its module and pictures made again) if it keeps
/// every law (including any saved or explicit neighbour border constraints).
fn check(repo: &Path, name: &str, sketch_path: Option<&Path>, explicit_neighbors: &[Neighbor], explicit_land: Option<OnLand>) -> Result<(), String> {
    let dir = repo.join("made").join(name);
    let source = std::fs::read_to_string(dir.join("area.rs")).map_err(|e| format!("{}: {e}", dir.join("area.rs").display()))?;
    let work = repo.join("target/plateau-make").join(name);
    let module = Builder::new(repo, &work)?.build(&source, &work.join("check"))?;
    let auto_sketch = dir.join("sketch.png");
    let sketch = match sketch_path {
        Some(p) => Some(Sketch::open(p)?),
        None if auto_sketch.exists() => Some(Sketch::open(&auto_sketch)?),
        None => None,
    };
    let neighbors = if explicit_neighbors.is_empty() { load_neighbors(&dir)? } else { explicit_neighbors.to_vec() };
    // The tile of a landscape it is, as named now or as it was made.
    let land = match explicit_land {
        Some(l) => Some(l),
        None => load_land(&dir)?,
    };
    let judged = judge_on(&module, sketch.as_ref(), &neighbors, land.as_ref(), Settings::default());
    if !judged.kept() {
        let broken: String = judged.broken.iter().map(|(law, why)| format!("\n- {law}: {why}")).collect();
        return Err(format!("{name} breaks:{broken}"));
    }
    if !explicit_neighbors.is_empty() {
        save_neighbors(&dir, explicit_neighbors)?;
    }
    save_land(&dir, land.as_ref())?;
    std::fs::write(dir.join("area.wasm"), &module).map_err(|e| e.to_string())?;
    pictures_on(&module, land.as_ref(), &dir.join("pictures"), Settings::default())?;
    seam_pictures(&module, &neighbors, &dir.join("pictures"), Settings::default())?;
    println!("{name} keeps every law ({:.0} s); area.wasm and pictures made again", judged.seconds);
    Ok(())
}

/// Checks `laws::borders_match` between `area_a`'s `side` edge and `area_b`'s opposite edge.
fn check_pair(repo: &Path, area_a: &str, side_s: &str, area_b: &str) -> Result<(), String> {
    let side = Side::from_name(side_s).ok_or_else(|| format!("unknown side `{side_s}` (expected north, east, south, or west)"))?;
    let path_a = resolve_area(repo, area_a)?;
    let path_b = resolve_area(repo, area_b)?;
    let bytes_a = std::fs::read(&path_a).map_err(|e| format!("{}: {e}", path_a.display()))?;
    let bytes_b = std::fs::read(&path_b).map_err(|e| format!("{}: {e}", path_b.display()))?;
    let mut wasm_a = Wasm::new(&bytes_a, SEED, Limits::default()).map_err(|e| format!("{}: {e:#}", path_a.display()))?;
    let mut wasm_b = Wasm::new(&bytes_b, SEED, Limits::default()).map_err(|e| format!("{}: {e:#}", path_b.display()))?;
    match laws::borders_match(&mut wasm_a, side, &mut wasm_b).map_err(|e| format!("{e:#}"))? {
        Ok(()) => {
            println!("borders match: {} ({}) <-> {} ({})", path_a.display(), side.name(), path_b.display(), side.opposite().name());
            Ok(())
        }
        Err(why) => Err(why),
    }
}

fn point(s: &str) -> Result<[f32; 3], String> {
    let c: Vec<f32> = s.split(',').map(|c| c.trim().parse().map_err(|e| format!("`{s}`: {e}"))).collect::<Result<_, _>>()?;
    c.try_into().map_err(|_| format!("`{s}`: a point is X,Y,Z"))
}

/// The site the arguments name, if they name one: measured now (`--at`), or as it was (`--site`).
fn site_of(repo: &Path, args: &[String]) -> Result<Option<Site>, String> {
    let e = |e: plateau_engine::Error| format!("{e:#}");
    let law = match flag(args, "--fit") {
        Some(name) => FitLaw::from_name(&name).ok_or(format!("unknown fit `{name}` (expected auto, cavity, ground, span, wall or none)"))?,
        None => FitLaw::Auto,
    };
    let area = flag(args, "--area").map(|a| resolve_area(repo, &a)).transpose()?;
    let save = flag(args, "--save").map(PathBuf::from);
    let seed = match flag(args, "--seed") {
        Some(s) => s.parse().map_err(|e| format!("--seed {s}: {e}"))?,
        None => SEED,
    };
    let open = |save: Option<&Path>, size: f32| -> Result<Option<OpenWorld>, String> {
        match (save, &area) {
            (Some(save), area) => {
                let world = WorldSave::load(save).map_err(|e| format!("{}: {e:#}", save.display()))?;
                OpenWorld::open(world, repo, area.as_deref(), size, Limits::default()).map(Some).map_err(|e| format!("{}: {e:#}", save.display()))
            }
            (None, Some(area)) => OpenWorld::bare(area, seed, size, Limits::default()).map(Some).map_err(e),
            (None, None) => Ok(None),
        }
    };
    if let Some(file) = flag(args, "--site") {
        let file = PathBuf::from(file);
        let context = SiteContext::load(&file).map_err(|e| format!("{}: {e:#}", file.display()))?;
        let beside = file.with_extension("plateau");
        let save = save.or_else(|| beside.exists().then_some(beside));
        let world = open(save.as_deref(), context.size)?;
        return Ok(Some(Site { context, world, law }));
    }
    let Some(at) = flag(args, "--at") else { return Ok(None) };
    let target = point(&at)?;
    let from = flag(args, "--from").map(|f| point(&f)).transpose()?;
    let size = plateau_make::design::size_of(flag(args, "--size").as_deref())?;
    let world = open(save.as_deref(), size)?.ok_or("--at needs the world it is in: --save WORLD.plateau and/or --area AREA")?;
    let mut region = world.solid().map_err(e)?;
    let normal = surface_normal(&mut region, target.map(|c| c as f64), size).map_err(e)?;
    let mut context = SiteContext::measure(&mut region, &SiteProbe { target, normal, from, size }).map_err(e)?;
    context.area = world.save.area.clone();
    eprintln!("site: {}", context.summary());
    Ok(Some(Site { context, world: Some(world), law }))
}

/// With `--place`, the element `NAME` put into `--save`'s world where it was made to go, through the
/// world's own `apply` (so it is owned, fills its opening, and rests on what it touches), with the
/// seed it was made and judged with.
fn place(repo: &Path, args: &[String], name: &str, site: &Site) -> Result<(), String> {
    if !args.iter().any(|a| a == "--place") {
        return Ok(());
    }
    let path = flag(args, "--save").map(PathBuf::from).ok_or("--place needs the world to place it in: --save WORLD.plateau")?;
    let save = WorldSave::load(&path).map_err(|e| format!("{}: {e:#}", path.display()))?;
    let c = &site.context;
    let check = if args.iter().any(|a| a == "--accept-changed-modules") { ModuleCheck::AcceptChanged } else { ModuleCheck::Strict };
    let (mut world, _) = World::open(save, None, repo, Limits::default(), check, c.size).map_err(|e| format!("{}: {e:#}", path.display()))?;
    let tf = c.frame;
    let mut body = Body::of_size(c.size);
    body.feet = tf.pos.map(|v| v as f64);
    let place = Action::Place {
        module: format!("made/elements/{name}/element.wasm"),
        pos: tf.pos,
        yaw: 0.0,
        rot: Some(tf.rot),
        scale: tf.scale,
        fitted: true,
        opening: c.cavity.as_ref().map(|_| Opening { target: c.target, normal: c.normal, size: c.size }),
        seed: Some(SEED),
        // What it was judged given: the site's params.
        params: c.params(),
    };
    let id = match world.apply(Actor { id: LOCAL_PLAYER, body: &mut body }, place) {
        Outcome::Done(s) => s.added[0],
        other => return Err(format!("not placed: {other:?}")),
    };
    world.save(&path).map_err(|e| format!("{}: {e:#}", path.display()))?;
    println!("placed as element {id} in {}", path.display());
    Ok(())
}

/// `plateau make-element` and `make-character`: what the words ask for looked for in the Gallery, its
/// brief asked for and shown, and, once that is agreed to (`--brief NAME`, or `--yes` at once), the
/// thing made by it.
fn make_thing(repo: &Path, kind: Kind, args: &[String]) -> Result<(), String> {
    let say = |name: &str| {
        let name = name.to_string();
        move |line: &str| eprintln!("{name}: {line}")
    };
    let made_in = |name: &str| remix_dir(repo, kind, name);
    let (name, mut kept_writer) = match flag(args, "--brief") {
        Some(name) => (name, None),
        None => {
            let words = args.get(1).filter(|w| !w.starts_with("--")).cloned().unwrap_or_else(|| usage());
            let from = flag(args, "--from");
            // The Gallery first (ISLAND_PLAN.md, I4): what was made already is offered, not made again.
            if from.is_none()
                && !args.iter().any(|a| a == "--new")
                && let Some(offer) = plateau_make::gallery::offer(repo, &words, kind)
            {
                print!("{offer}");
                return Ok(());
            }
            let name = flag(args, "--name").unwrap_or_else(|| slug(&words));
            let site = element_site(repo, kind, args)?;
            let dir = begin(repo, kind, &name, from.as_deref())?;
            if let Some(site) = &site {
                keep_site(repo, site, &dir)?;
            }
            let mut writer = writer_for(repo, kind, &name, site.is_some(), args)?;
            agree(&mut *writer, repo, kind, &dir, &words, site.as_ref(), &mut say(&name))?;
            (name, Some(writer))
        }
    };
    let dir = made_in(&name);
    let (brief, held) = agreed(repo, kind, &dir)?
        .ok_or_else(|| format!("{} has no brief: `plateau make-{} \"<words>\" --name {name}` asks for one", dir.display(), kind.name()))?;
    println!("{name}");
    for line in brief.lines() {
        println!("  {line}");
    }
    for c in held.cases.iter().filter(|c| !brief.tests.cases.contains(c)) {
        println!("  as before {c}");
    }
    if kept_writer.is_some() && !args.iter().any(|a| a == "--yes") {
        let and: String = ["--save", "--writer", "--model", "--script"].iter().filter_map(|f| flag(args, f).map(|v| format!(" {f} {v}"))).collect();
        let place = if args.iter().any(|a| a == "--place") { " --place" } else { "" };
        println!("\nNothing is written yet. Change what is not right in {}/brief.json and tests.json, then have it made:\n  plateau make-{} --brief {name}{and}{place}", dir.display(), kind.name());
        return Ok(());
    }
    let site = match kind {
        Kind::Element => kept_site(repo, &dir)?,
        _ => None,
    };
    let place_it = args.iter().any(|a| a == "--place");
    if place_it && site.is_none() {
        return Err("--place needs a site: ask for it with --site FILE.site, or --at X,Y,Z with --save".into());
    }
    let mut writer = match kept_writer.take() {
        Some(writer) => writer,
        None => writer_for(repo, kind, &name, site.is_some(), args)?,
    };
    let builder = Builder::new(repo, &work_dir(repo, kind, &name))?;
    let made = make(&mut *writer, &builder, repo, kind, &dir, site.as_ref(), Settings::default(), &mut say(&name))?;
    println!("\n{}", std::fs::read_to_string(dir.join("log.md")).unwrap_or_default());
    if made.kept.is_none() {
        return Err(format!(
            "{name} does not keep what it is held to after {} fixes. Its last draft is {}/{kind}.rs. Change that and `plateau check-{kind} {name}`, change its brief, or go on from it: `plateau make-{kind} --brief {name}`",
            made.fixes,
            dir.display(),
            kind = kind.name(),
        ));
    }
    println!(
        "It keeps everything it is held to: {dir}/report.md\n  walk about it:  cargo run --release -p plateau-play -- --trial {dir}\n  change it:      plateau make-{} \"<what to change>\" --from {name} --name NEW\n  keep it:        plateau gallery publish {dir}",
        kind.name(),
        dir = dir.display(),
    );
    match &site {
        Some(site) if place_it => place(repo, args, &name, site),
        _ => Ok(()),
    }
}

/// `plateau design`: a blueprint drawn up of the words for a site in a saved world, gone on with (`--on
/// NAME`), or of what was built already (`--project N`). The world is not touched. With `--root DIR` it is
/// of the modules that are there, and kept there: a shared world's, whose server has no others.
fn design(repo: &Path, args: &[String]) -> Result<(), String> {
    use plateau_make::design::{Asked, Job, blueprint_guide, wanted, whose};
    let guide_text = blueprint_guide(repo)?;
    let root = flag(args, "--root").map(PathBuf::from);
    let repo = root.as_deref().unwrap_or(repo);
    let begun = args.iter().any(|a| ["--on", "--project", "--from", "--new"].contains(&a.as_str()));
    if !begun
        && let Some(words) = args.get(1).filter(|w| !w.starts_with("--"))
        && let Some(offer) = plateau_make::gallery::offer(repo, words, Kind::Blueprint)
    {
        print!("{offer}");
        return Ok(());
    }
    let wanted = wanted(repo, &args[1..])?;
    let name = &wanted.name;
    let dir = remix_dir(repo, Kind::Blueprint, name);
    let asked = Asked::read(&dir)?;
    let work = work_dir(repo, Kind::Blueprint, name);
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let guide = work.join("guide.md");
    std::fs::write(&guide, guide_text).map_err(|e| format!("{}: {e}", guide.display()))?;
    let mut writer = make_writer(&guide, &dir, args)?;
    let made = Job::open(repo, &dir, &asked, wanted.built.as_ref())?.work(&mut *writer, &mut |line| eprintln!("{name}: {line}"))?;
    println!("{}", std::fs::read_to_string(dir.join("log.md")).unwrap_or_default());
    let dir = dir.display();
    if asked.rough {
        return if made.kept.is_some() {
            println!(
                "A rough design to agree to: {dir}/report.md\n  see it where it is to stand: F2 in the window\n  agree to it:           plateau design --on {name} --approve\n  or say what is to be otherwise: plateau design --on {name} \"words\""
            );
            Ok(())
        } else {
            Err(format!("there is no rough design of {name} yet. Ask again with `plateau design --on {name}`"))
        };
    }
    if made.kept.is_none() {
        return Err(format!("{name} cannot be built there after {} fixes. Its last draft is {dir}/draft.json: change it, or go on from it as it is, with `plateau design --on {name}`", made.fixes));
    }
    let otherwise = format!("make it otherwise: plateau design --on {name} \"words\"");
    if let Some((save, id)) = wanted.built {
        println!("What stands can be made into it: {dir}/report.md\n  keep it:   plateau gallery publish {dir}\n  do it:     plateau blueprint change {dir} --save {} --project {id} --player {} --yes", save.display(), asked.player);
        return Ok(());
    }
    let [x, y, z] = asked.origin.map(|c| f64::from(c) / 1000.0);
    println!(
        "It can be built {}: {dir}/report.md\n  keep it:   plateau gallery publish {dir}\n  begin it:  plateau blueprint start {} --save WORLD.plateau --at {x},{y},{z} --turn {} --player {}\n  {otherwise}",
        whose(&asked), dir, asked.turn, asked.player
    );
    Ok(())
}

/// Where what is asked for goes, if it is an element made for a site.
fn element_site(repo: &Path, kind: Kind, args: &[String]) -> Result<Option<Site>, String> {
    if kind != Kind::Element {
        return Ok(None);
    }
    let site = site_of(repo, args)?;
    if args.iter().any(|a| a == "--place") && site.is_none() {
        return Err("--place needs a site (--site FILE.site or --at X,Y,Z with --save)".into());
    }
    Ok(site)
}

/// The site and the world it was measured in kept in `dir`, to judge what is made for it there again.
fn keep_site(repo: &Path, site: &Site, dir: &Path) -> Result<(), String> {
    site.context.save(&dir.join("element.site")).map_err(|e| format!("{e:#}"))?;
    if let Some(world) = &site.world {
        world.save.clone().save_sealed(&dir.join("element.plateau"), repo).map_err(|e| format!("{e:#}"))?;
    }
    Ok(())
}

fn kept_site(repo: &Path, dir: &Path) -> Result<Option<Site>, String> {
    let file = dir.join("element.site");
    if file.exists() { site_of(repo, &["--site".to_string(), file.display().to_string()]) } else { Ok(None) }
}

fn work_dir(repo: &Path, kind: Kind, name: &str) -> PathBuf {
    repo.join("target/plateau-make").join(format!("{}s", kind.name())).join(name)
}

/// Whoever writes `name`, instructed by the guide for its kind.
fn writer_for(repo: &Path, kind: Kind, name: &str, fitted: bool, args: &[String]) -> Result<Box<dyn Writer>, String> {
    let work = work_dir(repo, kind, name);
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let guide = match kind {
        Kind::Character => character_guide(repo)?,
        _ if fitted => element_guide_at(repo)?,
        _ => element_guide(repo)?,
    };
    let file = work.join("guide.md");
    std::fs::write(&file, guide).map_err(|e| e.to_string())?;
    make_writer(&file, &remix_dir(repo, kind, name), args)
}

/// What the thing whose source lies in `dir` is held to beside the laws: its brief, and its tests
/// with those of what it was made from, if the Gallery here has that.
fn held(repo: &Path, dir: &Path) -> Result<(Option<Brief>, Tests), String> {
    let brief = Brief::load(dir)?;
    let own = Tests::beside(dir)?.unwrap_or_default();
    let tests = held_to(repo, dir, own.clone()).or_else(|why| {
        let parent = lineage_in(repo, dir)?.parent;
        if parent.is_none_or(|p| Gallery::at(repo).manifest(&p).is_ok()) {
            return Err(why);
        }
        eprintln!("note: {why}");
        Ok(own)
    })?;
    Ok((brief, tests))
}

/// Judges what is built of the source in `dir` (empty: a module alone) against all of that, and, for
/// a made one, keeps the report beside it.
fn judged(repo: &Path, kind: Kind, name: &str, dir: &Path, site: Option<&Site>, module: &[u8], made: bool) -> Result<Judged, String> {
    let (brief, tests) = if dir.as_os_str().is_empty() { (None, Tests::default()) } else { held(repo, dir)? };
    let judged = Job { root: repo, kind, words: "", dir, site, brief: brief.as_ref(), tests, settings: Settings::default() }.judge(module);
    if made {
        std::fs::write(dir.join("report.md"), report(module, &judged, brief.as_ref())).map_err(|e| e.to_string())?;
    }
    if !judged.kept() {
        let broken: String = judged.broken.iter().map(|(law, why)| format!("\n- {law}: {why}")).collect();
        return Err(format!("{name} breaks:{broken}"));
    }
    for note in &judged.notes {
        eprintln!("note: {name}: {note}");
    }
    for t in &judged.tried {
        println!("{}", t.told().join("\n"));
    }
    for line in judged.left.iter().flat_map(|l| l.lines()) {
        println!("{line}");
    }
    Ok(judged)
}

/// Verifies `made/elements/NAME/element.rs` (or `elements/NAME/element.rs`), against the site given or
/// the one it was made for too, and writes its `.wasm` (and, for a site, its pictures).
fn check_element(repo: &Path, name: &str, given: Option<Site>) -> Result<(), String> {
    let made_dir = repo.join("made/elements").join(name);
    let carried_dir = repo.join("elements").join(name);
    let (src_path, out_wasm) = if made_dir.join("element.rs").exists() {
        (made_dir.join("element.rs"), made_dir.join("element.wasm"))
    } else if carried_dir.join("element.rs").exists() {
        (carried_dir.join("element.rs"), repo.join("elements/modules").join(format!("{name}.wasm")))
    } else {
        return Err(format!("no element.rs found in {} or {}", made_dir.display(), carried_dir.display()));
    };
    let source = std::fs::read_to_string(&src_path).map_err(|e| format!("{}: {e}", src_path.display()))?;
    let work = repo.join("target/plateau-make/elements").join(name);
    let module = Builder::new(repo, &work)?.build_element(&source, &work.join("check"))?;
    let site = match given {
        None => kept_site(repo, &made_dir)?,
        given => given,
    };
    let dir = src_path.parent().unwrap_or(&made_dir);
    let judged = judged(repo, Kind::Element, name, dir, site.as_ref(), &module, dir == made_dir)?;
    if let Some(parent) = out_wasm.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out_wasm, &module).map_err(|e| e.to_string())?;
    if let Some(site) = &site {
        site_pictures(site, Some(&module), &made_dir.join("pictures"), Settings::default())?;
    }
    println!("{name} keeps every element law and its {} tests ({:.2} s); wrote {}", judged.tried.len(), judged.seconds, out_wasm.display());
    Ok(())
}

/// Verifies `made/characters/NAME/character.rs`, `characters/NAME/character.rs`, or a `.wasm` path.
fn check_character(repo: &Path, name: &str) -> Result<(), String> {
    let direct = PathBuf::from(name);
    let (module, dir, out_wasm) = if direct.extension().and_then(|e| e.to_str()) == Some("wasm") && direct.exists() {
        let bytes = std::fs::read(&direct).map_err(|e| format!("{}: {e}", direct.display()))?;
        (bytes, None, None)
    } else {
        let made_dir = repo.join("made/characters").join(name);
        let carried_dir = repo.join("characters").join(name);
        let (src_path, out_wasm) = if made_dir.join("character.rs").exists() {
            (made_dir.join("character.rs"), made_dir.join("character.wasm"))
        } else if carried_dir.join("character.rs").exists() {
            (carried_dir.join("character.rs"), repo.join("characters/modules").join(format!("{name}.wasm")))
        } else {
            return Err(format!("no character.rs found in {} or {}", made_dir.display(), carried_dir.display()));
        };
        let source = std::fs::read_to_string(&src_path).map_err(|e| format!("{}: {e}", src_path.display()))?;
        let work = repo.join("target/plateau-make/characters").join(name);
        let module = Builder::new(repo, &work)?.build_character(&source, &work.join("check"))?;
        (module, src_path.parent().map(|dir| (dir.to_path_buf(), dir == made_dir)), Some(out_wasm))
    };
    // A module alone is held to the laws; with its folder, to what lies there too.
    let (dir, made) = dir.unwrap_or_default();
    let judged = judged(repo, Kind::Character, name, &dir, None, &module, made)?;
    if let Some(out_wasm) = out_wasm {
        if let Some(parent) = out_wasm.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&out_wasm, &module).map_err(|e| e.to_string())?;
        println!("{name} keeps every character law and its {} tests ({:.2} s); wrote {}", judged.tried.len(), judged.seconds, out_wasm.display());
    } else {
        println!("{name} keeps every character law ({:.2} s)", judged.seconds);
    }
    Ok(())
}

/// Draws a character's sheet (`plateau look-character`): NAME as `check-character` finds it, or a
/// `.wasm` path; into `--out FILE.png`, else `look.png` beside its source (or the module).
fn look_character(repo: &Path, name: &str, out: Option<String>, cell: usize) -> Result<(), String> {
    let direct = PathBuf::from(name);
    let (module, beside) = if direct.extension().and_then(|e| e.to_str()) == Some("wasm") && direct.exists() {
        (std::fs::read(&direct).map_err(|e| format!("{}: {e}", direct.display()))?, direct.with_extension("png"))
    } else {
        let made_dir = repo.join("made/characters").join(name);
        let carried_dir = repo.join("characters").join(name);
        let dir = if made_dir.join("character.rs").exists() { made_dir } else { carried_dir };
        let source = std::fs::read_to_string(dir.join("character.rs")).map_err(|e| format!("{}: {e}", dir.join("character.rs").display()))?;
        let work = repo.join("target/plateau-make/characters").join(name);
        (Builder::new(repo, &work)?.build_character(&source, &work.join("look"))?, dir.join("look.png"))
    };
    let out = out.map_or(beside, PathBuf::from);
    let caption = plateau_make::character_sheet(&module, &out, cell.clamp(64, 1024))?;
    println!("{}\n{caption}", out.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_set_names_skips_flag_values() {
        let args: Vec<String> = ["test-set", "pond", "--writer", "agy", "--model", "gemini-2.5", "cliff"]
            .into_iter()
            .map(String::from)
            .collect();
        assert_eq!(test_set_names(&args), vec!["pond", "cliff"]);
    }

    #[test]
    fn slug_sanitises_phrases_and_defaults_empty() {
        assert_eq!(slug("Stone Arch Bridge!"), "stone-arch-bridge");
        assert_eq!(slug("  ---  "), "made");
        assert_eq!(slug("a".repeat(50).as_str()).len(), 32);
    }
}

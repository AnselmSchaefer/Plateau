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
//! - `plateau make-element "<words>" [--name NAME] [--new]`: Claude makes a standalone element of the
//!   words, into `made/elements/NAME/`; unless `--new`, the Gallery is searched first, and an entry
//!   that answers the words is offered (to configure, place or remix) without asking Claude. With a site (below), it is made for that site: told its measures,
//!   shown it, and held to fit it.
//! - `plateau check-element NAME`: an element changed by hand, built and held to the laws, and to the
//!   site it was made for (`element.site` beside it) or one given.
//! - `plateau measure [--out FILE.site]`: a site measured and printed, nothing made.
//! - `plateau gallery …`: the local Gallery (ISLAND_PLAN.md, I4; `gallery.rs`): modules kept by
//!   their hash, found by what they are, inspected, pictured, configured, placed and remixed.
//! - `plateau inspect …`: the inspector (`inspect/`, `WORLD_PLAN.md` phase K): `gen` makes the code
//!   map; `load`, `why ID`, `trace SEQ`, `owns MODULE`, `serve` are `plateau-inspect`'s.
//!
//! A site is `--site FILE.site` (as `plateau-play` writes them with `I`; the world beside it, as
//! `FILE.plateau`, is used if it is there), or `--at X,Y,Z` in `--save WORLD.plateau` and/or `--area
//! AREA`, seen `--from X,Y,Z` (or from nowhere), by someone `--size tiny|person` (or metres
//! tall). `--fit auto|cavity|ground|span|wall|none` says which law of fitting it is held to; `--place` puts the
//! element made into `--save`'s world, where it was made to go.
//!
//! Claude is asked through the Claude Code command line with the owner's own login (`claude -p`).

use std::path::{Path, PathBuf};

use plateau_engine::atlas::Side;
use plateau_engine::body::Body;
use plateau_engine::graph::Opening;
use plateau_engine::live::{Action, Actor, Outcome, World};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::edit::{WorldSave, surface_normal};
use plateau_engine::sketch::Sketch;
use plateau_engine::{Limits, OpenWorld, SiteContext, SiteProbe, Size, Wasm, laws};
use plateau_make::claude::{Agy, Claude};
use plateau_make::{
    Builder, FitLaw, Made, Neighbor, SEED, Settings, Site, Writer, character_guide, element_guide, element_guide_at, guide, judge_character,
    judge_element, judge_element_at, judge_on, load_land, load_neighbors, log, make_character, make_element, make_element_at, make_on, OnLand, parse_tile,
    pictures_on, save_land, save_neighbors, seam_pictures, site_pictures,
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
                "# The test set\n\n| Area | Request | Kept every law | Rounds | Fixes | Look | Took | Reckoned |\n|---|---|---|---|---|---|---|---|\n",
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
        Some("make-element") => {
            let words = args.get(1).cloned().unwrap_or_else(|| usage());
            let name = flag(&args, "--name").unwrap_or_else(|| slug(&words));
            // The Gallery first (ISLAND_PLAN.md, I4): what was made already is offered, not made again.
            if !args.iter().any(|a| a == "--new")
                && let Some(offer) = plateau_make::gallery::offer(&repo, &words, plateau_engine::gallery::Kind::Element)
            {
                print!("{offer}");
                return;
            }
            site_of(&repo, &args).and_then(|site| {
                if args.iter().any(|a| a == "--place") && site.is_none() {
                    return Err("--place needs a site (--site FILE.site or --at X,Y,Z with --save)".into());
                }
                let made = one_element(&repo, &name, &words, site.as_ref(), &args)?;
                println!("{}", log(&words, &made));
                match &site {
                    Some(site) if made.kept.is_some() => place(&repo, &args, &name, site),
                    _ => Ok(()),
                }
            })
        }
        Some("check-element") => {
            let name = args.get(1).cloned().unwrap_or_else(|| usage());
            site_of(&repo, &args).and_then(|site| check_element(&repo, &name, site))
        }
        Some("make-character") => {
            let words = args.get(1).cloned().unwrap_or_else(|| usage());
            let name = flag(&args, "--name").unwrap_or_else(|| slug(&words));
            if !args.iter().any(|a| a == "--new")
                && let Some(offer) = plateau_make::gallery::offer(&repo, &words, plateau_engine::gallery::Kind::Character)
            {
                print!("{offer}");
                return;
            }
            one_character(&repo, &name, &words, &args).map(|made| println!("{}", log(&words, &made)))
        }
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
        Some("gallery") => plateau_make::gallery::run(&repo, &args[1..]).map(|out| print!("{out}")),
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
         plateau make-element \"<words>\" [--name NAME] [--new] [SITE [--fit auto|cavity|ground|span|wall|none] [--place [--accept-changed-modules]]]\n\
         plateau make-character \"<words>\" [--name NAME] [--new]\n\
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
        other => Err(format!("unknown --writer `{other}` (expected `claude` or `agy`)")),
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
    let size = match flag(args, "--size") {
        None => Size::Person.height(),
        Some(s) => match Size::ALL.into_iter().find(|z| z.name() == s) {
            Some(z) => z.height(),
            None => s.parse().map_err(|e| format!("--size {s}: {e}"))?,
        },
    };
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

/// One standalone composable element made into `made/elements/NAME/`, for `site` if there is one.
fn one_element(repo: &Path, name: &str, words: &str, site: Option<&Site>, args: &[String]) -> Result<Made, String> {
    let dir = repo.join("made/elements").join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let work = repo.join("target/plateau-make/elements").join(name);
    let builder = Builder::new(repo, &work)?;
    let guide_file = work.join("element-guide.md");
    let guide = if site.is_some() { element_guide_at(repo)? } else { element_guide(repo)? };
    std::fs::write(&guide_file, guide).map_err(|e| e.to_string())?;
    let mut writer = make_writer(&guide_file, &dir, args)?;
    let mut say = |line: &str| eprintln!("{name}: {line}");
    let made = match site {
        Some(site) => {
            // The world it was measured in, to judge it in again.
            if let Some(world) = &site.world {
                let mut save = world.save.clone();
                save.save_sealed(&dir.join("element.plateau"), repo).map_err(|e| format!("{e:#}"))?;
            }
            make_element_at(&mut *writer, &builder, words, site, &dir, Settings::default(), &mut say)?
        }
        None => make_element(&mut *writer, &builder, words, &dir, Settings::default(), &mut say)?,
    };
    std::fs::write(dir.join("log.md"), log(words, &made)).map_err(|e| e.to_string())?;
    std::fs::remove_dir_all(dir.join("build")).ok();
    Ok(made)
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
    let kept_site = made_dir.join("element.site");
    let site = match given {
        None if kept_site.exists() => site_of(repo, &["--site".to_string(), kept_site.display().to_string()])?,
        given => given,
    };
    let judged = match &site {
        Some(site) => judge_element_at(&module, site, Settings::default()),
        None => judge_element(&module, Settings::default()),
    };
    if !judged.kept() {
        let broken: String = judged.broken.iter().map(|(law, why)| format!("\n- {law}: {why}")).collect();
        return Err(format!("{name} breaks:{broken}"));
    }
    for note in &judged.notes {
        eprintln!("note: {name}: {note}");
    }
    if let Some(parent) = out_wasm.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&out_wasm, &module).map_err(|e| e.to_string())?;
    if let Some(site) = &site {
        site_pictures(site, Some(&module), &made_dir.join("pictures"), Settings::default())?;
    }
    println!("{name} keeps every element law ({:.2} s); wrote {}", judged.seconds, out_wasm.display());
    Ok(())
}

/// One player-made character authored into `made/characters/NAME/`.
fn one_character(repo: &Path, name: &str, words: &str, args: &[String]) -> Result<Made, String> {
    let dir = repo.join("made/characters").join(name);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let work = repo.join("target/plateau-make/characters").join(name);
    let builder = Builder::new(repo, &work)?;
    let guide_file = work.join("character-guide.md");
    std::fs::write(&guide_file, character_guide(repo)?).map_err(|e| e.to_string())?;
    let mut writer = make_writer(&guide_file, &dir, args)?;
    let mut say = |line: &str| eprintln!("{name}: {line}");
    let made = make_character(&mut *writer, &builder, words, &dir, &mut say)?;
    std::fs::write(dir.join("log.md"), log(words, &made)).map_err(|e| e.to_string())?;
    std::fs::remove_dir_all(dir.join("build")).ok();
    Ok(made)
}

/// Verifies `made/characters/NAME/character.rs`, `characters/NAME/character.rs`, or a `.wasm` path.
fn check_character(repo: &Path, name: &str) -> Result<(), String> {
    let direct = PathBuf::from(name);
    let (module, out_wasm) = if direct.extension().and_then(|e| e.to_str()) == Some("wasm") && direct.exists() {
        let bytes = std::fs::read(&direct).map_err(|e| format!("{}: {e}", direct.display()))?;
        (bytes, None)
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
        (module, Some(out_wasm))
    };
    let judged = judge_character(&module);
    if !judged.kept() {
        let broken: String = judged.broken.iter().map(|(law, why)| format!("\n- {law}: {why}")).collect();
        return Err(format!("{name} breaks:{broken}"));
    }
    for note in &judged.notes {
        eprintln!("note: {name}: {note}");
    }
    if let Some(out_wasm) = out_wasm {
        if let Some(parent) = out_wasm.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        std::fs::write(&out_wasm, &module).map_err(|e| e.to_string())?;
        println!("{name} keeps every character law ({:.2} s); wrote {}", judged.seconds, out_wasm.display());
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

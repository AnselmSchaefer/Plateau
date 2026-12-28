//! A design drawn up in words (ISLAND_PLAN.md, I4; docs/BUILD_BY_DESIGN.md): `plateau design "<words>"
//! --save WORLD --at X,Y,Z`. Whoever asks is given a blueprint for that site
//! (`plateau_engine::blueprint`), and nothing is built. With `--around REF` it is made around a design
//! that is built there already, such as a staircase captured from the ground (`plateau blueprint
//! capture`): what that made stays. With `--from REF` it is that design, made otherwise as the words say.
//!
//! First comes a rough one, its main shapes only and asked for once, for whoever asked to agree to
//! (`--on NAME --approve`) or to say what is to be otherwise (`--on NAME "<words>"`). Then it is drawn
//! up exactly. That too can be made otherwise in words as often as they like, and once it is built it
//! is looked at as it stands and mended (`--project N --save WORLD`, with words or without). With
//! `--exact` there is no rough one.
//!
//! The writer is told the ground about the site in the design's own axes (`survey`), what there is to
//! set down (`pieces`), and the design it goes around. It names those by their names, and never by a
//! hash. What it answers is counted out and built on a copy of the world, as the player's own work
//! (`estimate`), its checks tried there; what is wrong, or would not look as it was meant to, goes
//! back to it, at most `MOST_FIXES` times. Once it keeps everything it is shown it from outside and
//! within, to make it better, and may put that right once more.
//!
//! In `made/blueprints/NAME/`: `rough.json`; `blueprint.json`, only while it keeps everything, else
//! `draft.json`, to be changed by hand (`plateau design --on NAME` judges it again and goes on from
//! it); `was.json`, what it was before it was last made otherwise; `asked.json` and `site.plateau`, what was asked and the world it was asked in; `report.md`,
//! `log.md`, `rounds/` and `pictures/` as `workshop` keeps them. The model is not asked again for
//! anything that is done with the design: `plateau blueprint preview`, `start`, `build`.

use std::path::{Path, PathBuf};
use std::time::Instant;

pub use plateau_engine::asked::Asked;
use plateau_engine::asked::{FOLDER, ROUGH, WAS};
use plateau_engine::blueprint::{Blueprint, Site, Work};
use plateau_engine::body;
use plateau_engine::edit::{Edit, WorldSave};
use plateau_engine::gallery::{Gallery, Kind, Lineage, Relation, observe};
use plateau_engine::laws::length;
use plateau_engine::live::{Action, World};
use plateau_engine::compose::CompiledElement;
use plateau_engine::modules::sha256_hex;
use plateau_engine::revision::GROUND;
use plateau_engine::trial::goes_out;
use plateau_engine::{Limits, Region, Size};
use serde_json::Value;

use crate::blueprint::{Ground, LOCAL, Named, begun, pictures, pictures_as_built, pictures_before, site_from, slug, whole};
use crate::gallery::{BLUEPRINT, LINEAGE, everything, find, flag, named, plain, remix_dir};
use crate::workshop::{Came, go_round, log, write};
use crate::{Made, SEED, Writer, block_of};

pub const DRAFT: &str = "draft.json";
/// The most steps of a rough design, besides those of what it goes around.
pub const MOST_ROUGH: usize = 16;
const SITE: &str = "site.plateau";
/// How far about the site the ground is told, in metres: to either side, into it and before it.
const ACROSS: i32 = 8;
const BEHIND: i32 = 16;
const BEFORE: i32 = 7;

/// Something there is to set down: what a design calls it, where it lies, and what it is, in a line.
struct Piece {
    name: String,
    module: String,
    sha256: String,
    told: String,
}

/// The elements carried in and made in this repository that have a shape of their own to set down.
fn pieces(root: &Path) -> Vec<Piece> {
    let mut out = Vec::new();
    for path in everything(root) {
        let Ok(found) = find(root, &path) else { continue };
        let i = &found.intake;
        if i.kind != Kind::Element {
            continue;
        }
        let Ok(is) = observe(&found.bytes, i.kind, &i.stem) else { continue };
        let (Some([lo, hi]), Some(kg)) = (is.bounds, is.mass_kg) else { continue };
        let mm = |v: f32| (v * 1000.0).round() as i32;
        let mut does: Vec<String> = is.capabilities.iter().filter(|c| !["solid", "carvable", "relations", "seat", "light"].contains(&c.as_str())).cloned().collect();
        does.extend(faces(root, &found.bytes, &i.stem));
        // Its first sentence, as whoever wrote it says it.
        let says: String = plainly(&i.authored.description).split_inclusive(". ").next().unwrap_or_default().chars().take(160).collect();
        out.push(Piece {
            told: format!(
                "- `{}`: {} {} to {} about its own origin, {:.0} kg{}",
                i.authored.name, says.trim(), corner(lo.map(mm)), corner(hi.map(mm)), kg, if does.is_empty() { String::new() } else { format!(", {}", does.join(", ")) }
            ),
            name: i.authored.name.clone(),
            module: i.imported_from.clone().unwrap_or_default(),
            sha256: sha256_hex(&found.bytes),
        });
    }
    out
}

/// What is said of an element, without marks and without where in this repository it is written of.
fn plainly(says: &str) -> String {
    let says = says.replace("**", "").replace('`', "");
    let mut out = String::new();
    for (i, part) in says.split('(').enumerate() {
        let (within, after) = if i == 0 { ("", part) } else { part.split_once(')').unwrap_or((part, "")) };
        if i > 0 && !within.contains('/') && !within.contains(".md") {
            out += &format!("({within})");
        }
        out = if after.starts_with([',', ':', '.', ' ']) { out.trim_end().to_string() } else { out } + after;
    }
    // "A small car, PLAN.md phase N: four wheels."
    while let Some((before, rest)) = out.split_once(", WORLD_PLAN.md") {
        let end = rest.find([':', '.']).unwrap_or(rest.len());
        out = format!("{before}{}", &rest[end..]);
    }
    out
}

/// Which way whoever sits in it looks, and where its light is, in its own axes, and how long it lasts.
fn faces(root: &Path, bytes: &[u8], stem: &str) -> Vec<String> {
    let Ok(el) = CompiledElement::load(format!("{stem}.wasm"), bytes, Limits::default()) else { return Vec::new() };
    let seats = el.compiled.instantiate(SEED).and_then(|mut e| e.affordances()).map(|a| a.seats).unwrap_or_default();
    let quarter = |facing: f32| (facing.to_degrees() / 90.0).round().rem_euclid(4.0) as usize;
    let seat = seats.first().map(|s| format!("one sitting in it looks to {}", ["-Z", "-X", "+Z", "+X"][quarter(s.facing)]));
    let light = el.preview_scene.lights.first().map(|l| {
        let ground = std::fs::read(root.join(GROUND)).unwrap_or_default();
        let lasts = goes_out(&ground, bytes, stem).ok().flatten().map_or_else(String::new, |s| format!(" that goes out by itself after {s} s"));
        format!("light from {}{lasts}", corner(l.pos.map(|v| (v * 1000.0).round() as i32)))
    });
    seat.into_iter().chain(light).collect()
}

fn corner(p: [i32; 3]) -> String {
    format!("[{}, {}, {}]", p[0], p[1], p[2])
}

/// The ground about `site` and what stands there, in a design's own axes and in millimetres: for
/// whoever draws one up, and for whoever only wants to know (`plateau blueprint survey`).
pub fn survey(world: &mut World, site: Site, who: &str, size: f32) -> Result<String, String> {
    let words = |e: plateau_engine::Error| format!("{e:#}");
    let place = |x: i32, y: f32, z: i32| site.to_world([x as f32, y, z as f32]);
    let mut out = String::from("The ground's height above the origin, in mm, each metre. `x` goes across, `z` into the ground behind the origin (less) and before it (more); `-`: no ground.\n\n```\n     z\\x");
    for x in -ACROSS..=ACROSS {
        out += &format!("{:>7}", 1000 * x);
    }
    let mut height = |x: i32, z: i32| -> Result<Option<f32>, String> {
        let from = place(x, 24.0, z).map(f64::from);
        let mut down = |from, far| body::look(&mut world.region, from, [0.0, -1.0, 0.0], size, far).map_err(words);
        let Some([x, y, z]) = down(from, 48.0)? else { return Ok(None) };
        // A long look ends a little above what it meets. Again from near by, it does not.
        let y = down([x, y + 0.2 * f64::from(size), z], size)?.map_or(y, |h| h[1]);
        Ok(Some(y as f32 - site.origin[1] as f32 / 1000.0))
    };
    let mut under = Vec::new();
    for z in -BEHIND..=BEFORE {
        out += &format!("\n{:>8}", 1000 * z);
        for x in -ACROSS..=ACROSS {
            let h = height(x, z)?;
            out += &h.map_or_else(|| format!("{:>7}", "-"), |h| format!("{:>7}", (h * 100.0).round() as i32 * 10));
            if let Some(h) = h.filter(|_| x == 0 && [-12, -8, -5, -2, 0, 3].contains(&z)) {
                under.push((z, h));
            }
        }
    }
    out += "\n```\n\nWhat it is of, down from its surface at x = 0:\n\n";
    for (z, h) in under {
        const DOWN: usize = 60;
        let points: Vec<[f32; 3]> = (0..DOWN).map(|k| place(0, h - 0.05 - 0.1 * k as f32, z)).collect();
        let seen = world.survey_points(&points, size).map_err(words)?;
        let mut runs: Vec<(String, usize)> = Vec::new();
        for s in &seen {
            let is = if s.distance > 0.0 { "nothing" } else { s.material.name() };
            match runs.last_mut() {
                Some((of, n)) if of == is => *n += 1,
                _ => runs.push((is.to_string(), 1)),
            }
        }
        let told: Vec<String> = runs.iter().enumerate().map(|(i, (of, n))| if i + 1 == runs.len() { format!("{of} from there on") } else { format!("{} mm of {of}", 100 * n) }).collect();
        out += &format!("- at z = {}: {}\n", 1000 * z, told.join(", "));
    }
    let near: Vec<(u32, [[i32; 3]; 2])> = world.placed.iter().filter_map(|p| {
        let is = world.physics_of(p.id)?;
        let tf = p.transform();
        let corners = (0..8).map(|k| tf.local_to_world_point([0, 1, 2].map(|a| if (k >> a) & 1 == 0 { is.local_lo[a] } else { is.local_hi[a] }))).map(|c| site.of(c));
        let b = corners.fold([[i32::MAX; 3], [i32::MIN; 3]], |b, c| [[0, 1, 2].map(|a| b[0][a].min(c[a])), [0, 1, 2].map(|a| b[1][a].max(c[a]))]);
        let reach = 1000 * BEHIND;
        (b[0][0] < reach && b[1][0] > -reach && b[0][2] < reach && b[1][2] > -reach).then_some((p.id, b))
    }).collect();
    if near.is_empty() {
        return Ok(out + "\nNothing stands there.\n");
    }
    out += "\nWhat stands there, each by the box about it:\n\n";
    for (id, [lo, hi]) in near {
        let whose = match world.owner_of(id) {
            Some(o) if o == who => "their own, and `take` takes it away".to_string(),
            Some(_) => "someone else's: it stays as it is, and so does what it stands on".to_string(),
            None => "no one's, and `take` takes it away".to_string(),
        };
        out += &format!("- {}: {} to {}, {whose}\n", world.element_name(id), corner(lo), corner(hi));
    }
    Ok(out)
}

/// What is wrong with a design at its site.
struct Wrong {
    /// It can be built all the same, and would not look as it was meant to.
    stands: bool,
    /// One thing by itself, or a list of them.
    why: String,
}

impl Wrong {
    /// What keeps it from being tried at all: a line, or more than one.
    fn of(why: String) -> Wrong {
        Wrong { stands: false, why: if why.contains('\n') { format!("\n\n{}", list(why.lines())) } else { why } }
    }

    /// The first thing that is wrong.
    fn first(&self) -> &str {
        self.why.lines().find(|l| !l.trim().is_empty()).unwrap_or_default().trim_start_matches("- ")
    }

    /// For whoever drew it up.
    fn told(&self) -> String {
        format!("{}\n\nAnswer with the whole blueprint again, put right, in one ```json block.", self.why())
    }

    fn why(&self) -> String {
        let opening = if self.stands { "It can be built there, and would not look as it is meant to" } else { "It cannot be built there as it is" };
        format!("{opening}: {}", self.why.trim_end())
    }
}

/// What was built already by a design that is to be made better: the project, and that design.
struct Standing {
    project: u32,
    was: Named,
}

/// A design to be drawn up, and all that is known of where it goes.
pub struct Job<'a> {
    pub root: &'a Path,
    /// Its folder.
    pub dir: &'a Path,
    pub asked: &'a Asked,
    pub around: Option<Named>,
    /// The designs a step may build besides: those it does already.
    known: Vec<String>,
    standing: Option<Standing>,
    ground: Ground<'a>,
    site: Site,
    pieces: Vec<Piece>,
    /// How each step of `around` is found there again: its name, what makes it, the hash of what it
    /// sets down, and the strokes after it that may cover it.
    stays: Vec<(String, Action, Option<String>, Vec<Edit>)>,
}

/// What `words` ask for at the site `args` name (`--at`, `--turn`), by `--player`, `--around` a design,
/// and as tall as whoever builds that, or `--size`; first a rough one, unless `--exact`.
pub fn asked_from(root: &Path, words: &str, args: &[String]) -> Result<Asked, String> {
    let site = site_from(args)?;
    let around = flag(args, "--around")?.map(|r| crate::blueprint::find(root, &r)).transpose()?;
    if let Some(d) = around.as_ref().filter(|d| !Gallery::at(root).has(&d.sha256)) {
        return Err(format!("{} is not in the Gallery, and what is made around it names it by its hash: plateau gallery publish it first", d.name));
    }
    let builder = match (&around, flag(args, "--size")?) {
        (Some(d), _) => d.designs.get(&d.sha256).map_or(0, |d| d.builder),
        (None, size) => (f64::from(size_of(size.as_deref())?) * 1000.0).round() as u32,
    };
    let rough = !args.iter().any(|a| a == "--exact");
    let player = flag(args, "--player")?.unwrap_or_else(|| LOCAL.into());
    Ok(Asked { around: around.map(|d| d.sha256), rough, ..Asked::of(words, site, &player, builder) })
}

/// For whom what was `asked` for is, and where it goes.
pub fn whose(asked: &Asked) -> String {
    let [x, y, z] = asked.origin.map(|c| c as f32 / 1000.0);
    format!("by someone {} tall, at {x},{y},{z}, turned {}", length(asked.builder as f32 / 1000.0), asked.turn)
}

/// All that was said of it, for whoever draws it up: what is answered, and what is not yet.
fn said(asked: &Asked) -> String {
    let said = if asked.said.is_empty() { String::new() } else { format!("Since then they said, and it is still so:\n\n{}\n", list(&asked.said)) };
    said + &asked.open.as_ref().map_or_else(String::new, |w| {
        format!("## What is to be otherwise now\n\nWhoever asked has seen it, and says:\n\n> {}\n\nDo that, and leave the rest of it as it is, but for what has to change with it.\n\n", w.replace('\n', "\n> "))
    })
}

/// How tall `size` says: `tiny`, `person` (as if nothing is said), or so many metres.
pub fn size_of(size: Option<&str>) -> Result<f32, String> {
    let Some(s) = size else { return Ok(Size::Person.height()) };
    match Size::ALL.into_iter().find(|z| z.name() == s) {
        Some(z) => Ok(z.height()),
        None => s.parse().map_err(|e| format!("--size {s}: {e}")),
    }
}

/// Begins the design `name` in its folder: what is `asked`, in the world `save` as it is now, which is
/// kept beside it. The world itself is not touched.
pub fn begin(root: &Path, name: &str, asked: &Asked, save: &Path) -> Result<(), String> {
    named(name)?;
    let dir = &remix_dir(root, Kind::Blueprint, name);
    if Asked::is_in(dir) || [BLUEPRINT, DRAFT, ROUGH].iter().any(|f| dir.join(f).exists()) {
        return Err(format!("{} is there already: give the new one another --name, or go on with it with --on", dir.display()));
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut world = WorldSave::load(save).map_err(|e| format!("{}: {e:#}", save.display()))?;
    world.save_sealed(&dir.join(SITE), root).map_err(|e| format!("{e:#}"))?;
    Asked { world: world.area.clone(), ..asked.clone() }.keep(dir)
}

/// What a command asks to be drawn up: its name, and the world and project it stands in, if it is one
/// that was built already.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub name: String,
    pub built: Option<(PathBuf, u32)>,
}

/// What follows `plateau design` in `args`, kept in its folder: something new, what is said or agreed
/// of one begun before, or a building to be looked at and mended.
pub fn wanted(root: &Path, args: &[String]) -> Result<Wanted, String> {
    const VALUED: &[&str] = &["--save", "--at", "--turn", "--player", "--around", "--from", "--name", "--size", "--on", "--project", "--writer", "--script", "--model", "--root"];
    let words = plain(args, VALUED).into_iter().next().filter(|w| !w.trim().is_empty());
    if let Some(name) = flag(args, "--on")? {
        let dir = remix_dir(root, Kind::Blueprint, &name);
        let mut asked = Asked::read(&dir)?;
        let approved = args.iter().any(|a| a == "--approve");
        if approved && !dir.join(ROUGH).exists() {
            return Err(format!("there is no rough design of {name} to agree to"));
        }
        asked.rough &= !approved;
        asked.open = words.or(asked.open);
        asked.keep(&dir)?;
        return Ok(Wanted { name, built: None });
    }
    let save = PathBuf::from(flag(args, "--save")?.ok_or("in which world? --save WORLD.plateau")?);
    if let Some(id) = flag(args, "--project")? {
        let id: u32 = id.trim_start_matches('#').parse().map_err(|e| format!("--project {id}: {e}"))?;
        return standing(root, &save, id, words, flag(args, "--name")?);
    }
    let words = words.ok_or("what is wanted? say it in words")?;
    let name = flag(args, "--name")?.unwrap_or_else(|| slug(&words));
    let mut asked = asked_from(root, &words, args)?;
    let from = flag(args, "--from")?.map(|r| crate::blueprint::find(root, &r)).transpose()?;
    if let Some(d) = &from {
        let does = d.designs.get(&d.sha256).ok_or("no such design")?;
        asked = Asked { words: does.does.clone(), builder: does.builder, rough: false, open: Some(words), ..asked };
    }
    begin(root, &name, &asked, &save)?;
    if let Some(d) = &from {
        made_from(root, &remix_dir(root, Kind::Blueprint, &name), d)?;
    }
    Ok(Wanted { name, built: None })
}

/// `d` as what is there in the new folder `dir`, and that it is where that comes from.
fn made_from(root: &Path, dir: &Path, d: &Named) -> Result<(), String> {
    write(&dir.join(BLUEPRINT), d.designs.get(&d.sha256).ok_or("no such design")?.to_json())?;
    if Gallery::at(root).has(&d.sha256) {
        let lineage = Lineage { relation: Relation::Remix, parent: Some(d.sha256.clone()) };
        write(&dir.join(LINEAGE), serde_json::to_string_pretty(&lineage).map_err(|e| e.to_string())? + "\n")?;
    }
    Ok(())
}

/// The building of the project `id` in the world `save`, to be made better: in the folder its design was
/// drawn up in for that place, or in a new one.
fn standing(root: &Path, save: &Path, id: u32, words: Option<String>, name: Option<String>) -> Result<Wanted, String> {
    let ground = Ground { root, path: save.to_path_buf(), who: LOCAL.into() };
    let (d, site, owner) = begun(&ground, id)?;
    let made = root.join(FOLDER);
    let is_of = |dir: &Path| {
        let asked = Asked::read(dir).ok().filter(|a| a.origin == site.origin && a.turn == site.turn && !a.rough)?;
        [BLUEPRINT, WAS].iter().any(|f| std::fs::read(dir.join(f)).is_ok_and(|b| sha256_hex(&b) == d.sha256)).then_some(asked)
    };
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&made).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    dirs.sort();
    let (name, asked) = match dirs.iter().find_map(|dir| Some((dir.file_name()?.to_str()?.to_string(), is_of(dir)?))).filter(|(of, _)| name.as_ref().is_none_or(|n| n == of)) {
        Some(found) => found,
        None => {
            let design = d.designs.get(&d.sha256).ok_or("no such design")?;
            let first = name.unwrap_or_else(|| slug(&d.name));
            let free = (1..).map(|n| if n == 1 { first.clone() } else { format!("{first}-{n}") }).find(|n| !made.join(n).exists()).ok_or("no name is left")?;
            let asked = Asked::of(&design.does, site, &owner, design.builder);
            begin(root, &free, &asked, save)?;
            made_from(root, &made.join(&free), &d)?;
            let asked = Asked::read(&made.join(&free))?;
            (free, asked)
        }
    };
    let dir = made.join(&name);
    Asked { open: words.or(asked.open.clone()), mends: Some(d.sha256), ..asked }.keep(&dir)?;
    Ok(Wanted { name, built: Some((save.to_path_buf(), id)) })
}

impl<'a> Job<'a> {
    /// What was begun in `dir`, and the design it goes around found where it is to be; `built` already in
    /// a world, by a project of it, if it was.
    pub fn open(root: &'a Path, dir: &'a Path, asked: &'a Asked, built: Option<&(PathBuf, u32)>) -> Result<Job<'a>, String> {
        let site = asked.site();
        let ground = Ground { root, path: built.map_or_else(|| dir.join(SITE), |(save, _)| save.clone()), who: asked.player.clone() };
        let standing = built.map(|(_, id)| begun(&ground, *id).map(|(was, _, _)| Standing { project: *id, was })).transpose()?;
        let builds = |d: &Blueprint| d.steps.iter().filter_map(|s| if let Work::Build { blueprint, .. } = &s.work { Some(blueprint.clone()) } else { None }).collect::<Vec<_>>();
        let there = [DRAFT, BLUEPRINT].iter().filter_map(|f| Blueprint::parse(&std::fs::read(dir.join(f)).ok()?).ok());
        let known = there.chain(standing.iter().filter_map(|s| s.was.designs.get(&s.was.sha256).cloned())).flat_map(|d| builds(&d)).collect();
        let around = asked.around.as_deref().map(|sha| crate::blueprint::find(root, sha)).transpose()?;
        let mut stays = Vec::new();
        if let Some(d) = &around {
            let e = ground.estimate(d, site, None, &mut |_| {})?;
            // Of what was built since, some of it may have been changed on purpose.
            if let Some(missing) = e.steps.iter().find(|s| s.action.is_some() && !s.there && standing.is_none()) {
                return Err(format!("{} is not built there: {} is missing. Say with --at and --turn where its origin is", d.name, missing.name));
            }
            let after = |i: usize| e.steps[i + 1..].iter().filter_map(|s| if let Some(Action::Sculpt { edit, .. }) = &s.action { Some(*edit) } else { None }).collect();
            stays = e.steps.iter().enumerate().filter(|(_, s)| s.there).filter_map(|(i, s)| Some((s.name.clone(), s.action.clone()?, e.plan.steps[i].work.module_sha256().map(str::to_string), after(i)))).collect();
        }
        Ok(Job { root, dir, asked, around, known, standing, ground, site, pieces: pieces(root), stays })
    }

    fn size(&self) -> f32 {
        self.asked.builder as f32 / 1000.0
    }

    /// What is asked first: the site and how it `looks`, what there is to build with, and what is there
    /// to go around; and what there is of it already (`begun`), with what is wrong with it or wanted of it.
    fn first(&self, looks: &str, begun: Option<&str>) -> Result<String, String> {
        let mut world = self.ground.world(self.size())?;
        let what = match (&self.standing, self.asked.rough) {
            (Some(_), _) => "Make this better, which is built already by a Plateau blueprint of yours",
            (None, true) => "Draw up a rough design first, for a Plateau blueprint",
            (None, false) => "Draw up a Plateau blueprint",
        };
        let mut s = format!("{what}: {}\n\nIt is built by someone {} mm tall (`builder`).\n\n## The site\n\n", self.asked.words, self.asked.builder);
        s += &survey(&mut world, self.site, &self.asked.player, self.size())?;
        if let Some(d) = &self.around {
            let does = d.designs.get(&d.sha256).map_or("", |d| d.does.as_str());
            let steps = d.designs.steps(&d.sha256)?.iter().map(|s| Ok(bare(serde_json::to_value(s)?).to_string() + "\n")).collect::<Result<String, serde_json::Error>>().map_err(|e| e.to_string())?;
            s += &format!(
                "\n## What it goes around\n\n{} is built there already, by hand, at this very origin. {does}\n\n```\n{steps}```\n\nMake it the first step of yours, so that it is found there, and built first where it is not: \
                 `{{\"id\": \"{}\", \"work\": {{\"build\": {{\"blueprint\": \"{}\", \"at\": [0, 0, 0]}}}}}}`. What it made must still be there when everything is built: nothing of yours may dig into it.\n",
                d.name, crate::blueprint::slug(&d.name), d.name
            );
        }
        s += &format!("\n## What there is to set down or fit\n\nBy these names, and nothing else:\n\n{}\n\n{looks}", self.pieces.iter().map(|p| p.told.as_str()).collect::<Vec<_>>().join("\n"));
        let rough = std::fs::read_to_string(self.dir.join(ROUGH)).ok().filter(|_| !self.asked.rough && self.standing.is_none());
        if let Some(rough) = rough {
            s += &format!(
                "## The rough design they agreed to\n\n```json\n{}\n```\n\nThey have seen its shapes where they are to stand. Keep to it: the same rooms and openings in the same places, about as large. \
                 What it leaves out is yours to work out now, and everything has to be exact.\n\n",
                rough.trim_end()
            );
        }
        s += begun.unwrap_or_default();
        s += &said(self.asked);
        if self.asked.rough {
            return Ok(s + &rough_told());
        }
        Ok(s + if begun.is_some() { WHOLE_AGAIN } else { "Answer with the whole blueprint in one ```json block." })
    }

    /// What there is of it, with what is said of that.
    fn begun(&self, text: &str, said: &str) -> String {
        format!("## What there is of it\n\n```json\n{}\n```\n\n{said}\n\n", text.trim_end())
    }

    /// Pictures of the site as it is, and what to say of them.
    fn seen(&self) -> Result<(PathBuf, String), String> {
        let folder = self.dir.join("pictures");
        let shown = pictures_before(&mut self.ground.world(self.size())?, self.site, &folder)?;
        Ok((folder.clone(), format!("## What it looks like\n\nRead them with your Read tool, before you draw anything up:\n\n{}\n", listed(&folder, &shown))))
    }

    /// The design in `text`, as it is kept: what it names by a name given its hash.
    fn read(&self, text: &str) -> Result<String, String> {
        let mut json: Value = serde_json::from_str(text).map_err(|e| format!("it is not JSON: {e}"))?;
        for step in json["steps"].as_array_mut().into_iter().flatten() {
            let id = step["id"].as_str().unwrap_or("?").to_string();
            let Some(work) = step.get_mut("work").and_then(Value::as_object_mut) else { continue };
            for (verb, of) in work.iter_mut() {
                let Some(of) = of.as_object_mut() else { continue };
                match verb.as_str() {
                    "place" | "fit" => {
                        let name = of.get("module").and_then(Value::as_str).unwrap_or_default();
                        let p = self.pieces.iter().find(|p| p.name == name || p.module == name).ok_or_else(|| format!("the step {id:?}: there is no {name:?} to set down"))?;
                        of.insert("module".into(), p.module.clone().into());
                        of.insert("sha256".into(), p.sha256.clone().into());
                    }
                    "build" => {
                        let name = of.get("blueprint").and_then(Value::as_str).unwrap_or_default();
                        let around = self.around.as_ref().filter(|d| d.name == name || d.sha256 == name).map(|d| &d.sha256);
                        let sha256 = around.or_else(|| self.known.iter().find(|k| *k == name)).cloned().ok_or_else(|| format!("the step {id:?}: there is no blueprint {name:?} to build"))?;
                        of.insert("blueprint".into(), sha256.into());
                    }
                    _ => {}
                }
            }
        }
        Ok(Blueprint::parse(json.to_string().as_bytes())?.to_json())
    }

    /// What is wrong with `design` before it is tried.
    fn lacks(&self, design: &Blueprint) -> Vec<String> {
        let mut out = Vec::new();
        if design.builder != self.asked.builder {
            out.push(format!("its `builder` is {} mm tall, and whoever asked is {}", design.builder, self.asked.builder));
        }
        if let Some(d) = &self.around
            && !design.steps.iter().any(|s| matches!(&s.work, Work::Build { blueprint, at: [0, 0, 0], turn: 0 } if *blueprint == d.sha256))
        {
            out.push(format!("it does not build {} at its own origin", d.name));
        }
        if self.asked.rough {
            if design.steps.len() > MOST_ROUGH {
                out.push(format!("it has {} steps, and a rough design at most {MOST_ROUGH}: the main shapes alone", design.steps.len()));
            }
            return out;
        }
        if !design.checks.iter().any(|c| c.walk.as_ref().is_some_and(|w| w.size == self.asked.builder)) {
            out.push(format!("no check walks through it: name one with a `walk` by someone {} mm tall, from outside to the farthest place in it anyone is to go", self.asked.builder));
        }
        out
    }

    /// `text` judged: it as it is kept, and what it comes to in a few words; or what is wrong with it. If
    /// it is as it should be, it is kept in the folder, with its report and its pictures.
    fn judge(&self, text: &str) -> Result<Result<(String, String), Wrong>, String> {
        let json = match self.read(text) {
            Ok(json) => json,
            Err(why) => return Ok(Err(Wrong::of(why))),
        };
        let (sha256, designs) = match whole(self.root, json.as_bytes()) {
            Ok(whole) => whole,
            Err(why) => return Ok(Err(Wrong::of(why))),
        };
        let design = designs.get(&sha256).ok_or("no such design")?.clone();
        let mut wrong = self.lacks(&design);
        let named = Named { name: design.name.clone(), sha256, designs };
        let mut built = None;
        let mut look = |world: &mut World| {
            if !self.asked.rough {
                for (name, action, sha, after) in &self.stays {
                    if let Err(m) = world.found(&self.asked.player, self.size(), action, sha.as_deref(), after) {
                        wrong.push(format!("{name} of what it goes around is no longer as it was: {} at {:?}", m.what, self.site.of(m.at)));
                    }
                }
            }
            built = Some(world.to_save());
        };
        // What is built already is changed where it stands.
        let (e, lines) = match &self.standing {
            Some(s) => match self.ground.change(&s.was, &named, &[], s.project, &mut look)? {
                Ok((_, c)) => {
                    let lines = c.lines();
                    (c.estimate, lines)
                }
                Err(why) => return Ok(Err(Wrong::of(why))),
            },
            None => {
                let e = self.ground.estimate(&named, self.site, None, &mut look)?;
                let lines = e.lines();
                (e, lines)
            }
        };
        let rough = self.asked.rough;
        let stands = wrong.is_empty() && e.trouble.is_empty();
        if !rough {
            wrong.splice(0..0, e.trouble.iter().chain(&e.notes).cloned());
        }
        if !wrong.is_empty() {
            let done = if e.trouble.is_empty() { String::new() } else { format!("\n\nUp to there it came to:\n\n{}", list(lines.iter().filter(|l| !l.starts_with("CANNOT") && !l.starts_with("note")))) };
            return Ok(Err(Wrong { stands: stands && !rough, why: format!("\n\n{}{done}", list(&wrong)) }));
        }
        write(&self.dir.join(if rough { ROUGH } else { BLUEPRINT }), json.clone())?;
        if !rough {
            std::fs::remove_file(self.dir.join(DRAFT)).ok();
        }
        let folder = self.dir.join("pictures");
        std::fs::remove_dir_all(&folder).ok();
        // One that could not be built yet is seen as a ghost, in the world (`plateau_engine::ghost`).
        let built = built.map(|save| self.ground.opened(save, self.size())).transpose()?;
        let shown = pictures(self.ground.world(self.size())?, built.as_ref(), &design, &e, self.site, &folder)?;
        let about = if rough { Some(named.designs.about(&named.sha256)?.told()) } else { None };
        write(&self.dir.join("report.md"), report(&named, about.as_deref(), &lines, &shown))?;
        let said = match about {
            Some(about) => format!("a rough design: {} steps, about {about}", design.steps.len()),
            None => format!("it can be built there: {} steps, {} checks kept", e.steps.len(), e.kept.len()),
        };
        Ok(Ok((json, said)))
    }

    fn came(&self, text: &str, looked: bool) -> Result<Came, String> {
        Ok(match self.judge(text)? {
            Ok((source, said)) => {
                let look = if looked || self.asked.rough { None } else { Some(self.look()?) };
                Came::Kept { source, said, look }
            }
            Err(wrong) => Came::Broke {
                source: Some(text.to_string()),
                said: match (self.asked.rough, wrong.stands) {
                    (true, _) => format!("it is no rough design: {}", wrong.first()),
                    (_, true) => format!("it would not look as it is meant to: {}", wrong.first()),
                    (_, false) => format!("it cannot be built there: {}", wrong.first()),
                },
                next: "mend",
                words: wrong.told(),
            },
        })
    }

    /// Its pictures, for the one look it is given once it can be built.
    fn look(&self) -> Result<(PathBuf, String), String> {
        let folder = self.dir.join("pictures");
        let report = std::fs::read_to_string(self.dir.join("report.md")).map_err(|e| e.to_string())?;
        let shown: String = report.lines().filter(|l| l.starts_with("- `pictures/")).map(|l| l.replace("`pictures/", &format!("`{}/", folder.display())) + "\n").collect();
        let comes: String = report.split("## What it comes to there\n\n").nth(1).and_then(|r| r.split("\n## ").next()).unwrap_or_default().to_string();
        let words = format!(
            "It can be built there, and every check is kept:\n\n{comes}\nThese are pictures of the site as it is, and with it built, as the engine draws them (read them with your Read tool). Within, \
             everything is drawn as if it were lit; in the game it is only as bright as its lights and windows make it:\n\n{shown}\nLook at them as the one who asked would. Is it what was asked for? Does it look made for \
             that hill, and is it a good place to be in: is anything missing, bare, crooked, in the way, or cut off by the ground? Then answer with the whole blueprint again, made better, in one ```json \
             block. If it is already as good as you can make it, answer with it unchanged."
        );
        Ok((folder, words))
    }

    /// What was built, as it stands: its design, and what one is to look at.
    fn as_built(&self, s: &Standing) -> Result<(PathBuf, String), String> {
        let folder = self.dir.join("pictures");
        std::fs::remove_dir_all(&folder).ok();
        let shown = pictures_as_built(&mut self.ground.world(self.size())?, &s.was, self.site, &folder)?;
        let text = s.was.designs.get(&s.was.sha256).ok_or("no such design")?.to_json();
        let said = format!(
            "It is built, and stands as this says. These are pictures of it as it is now, with whatever they did there since (read them with your Read tool, before you answer):\n\n{}\n\
             What you change of it is taken down and built again, with what was done over it, and nothing else: change what makes it better, and leave every other step exactly as it is.",
            listed(&folder, &shown)
        );
        let look = "## What to look for\n\nLook at it as the one who lives there. Is anything missing, bare, crooked, dark, in the way, or cut off by the ground? Mend what is worth it. If nothing is, answer with it unchanged.\n\n";
        Ok((folder, self.begun(&text, &said) + if self.asked.open.is_none() { look } else { "" }))
    }

    /// Asks for it until it keeps everything and was looked at, or was sent back often enough: what
    /// was kept is in the folder. A draft that is there already is judged first, and gone on from; and so
    /// is what is there already and is to be otherwise. A rough design is asked for until it is one.
    pub fn work(&self, writer: &mut dyn Writer, say: &mut dyn FnMut(&str)) -> Result<Made, String> {
        let started = Instant::now();
        std::fs::create_dir_all(self.dir.join("rounds")).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let mut made = Made { kept: None, rounds: Vec::new(), fixes: 0, looked: false, seconds: 0.0, last: None };
        let there = |file: &str| std::fs::read_to_string(self.dir.join(file)).ok().map(|text| (file.to_string(), text));
        let kept = if self.asked.rough { ROUGH } else { BLUEPRINT };
        let before = there(kept).map(|(_, text)| text);
        let draft = if self.asked.rough { there(ROUGH) } else { there(DRAFT).or_else(|| there(BLUEPRINT)) }.filter(|_| self.standing.is_none());
        let mut begun = None;
        if let Some((file, text)) = &draft {
            match self.judge(text)? {
                Ok((json, _)) if self.asked.open.is_none() => {
                    say(if self.asked.rough { "a rough design is there: agree to it, or say what is to be otherwise" } else { "what is there can be built as it is" });
                    made.kept = Some(json);
                }
                Ok(_) => begun = Some(self.begun(text, if self.asked.rough { "It is a rough design." } else { "It can be built as it is." })),
                Err(wrong) => {
                    say(&format!("what is there is not as it should be ({}): going on from it", wrong.first()));
                    // Whatever becomes of the asking, it is there to go on from.
                    if !self.asked.rough {
                        write(&self.dir.join(DRAFT), text.clone())?;
                        if file == BLUEPRINT {
                            std::fs::remove_file(self.dir.join(BLUEPRINT)).ok();
                        }
                    }
                    begun = Some(self.begun(text, &wrong.why()));
                }
            }
        }
        if made.kept.is_none() {
            let first = match &self.standing {
                Some(s) => {
                    let (folder, begun) = self.as_built(s)?;
                    (self.first("", Some(&begun))?, Some(folder))
                }
                None => {
                    let (folder, looks) = self.seen()?;
                    (self.first(&looks, begun.as_deref())?, Some(folder))
                }
            };
            let mut judge = |answer: &str, n: usize, looked: bool| {
                let Some(text) = block_of(answer, "json") else {
                    return Ok(Came::Broke { source: None, said: "no blueprint".into(), next: "mend", words: "There is no ```json block in your answer. Answer with the whole blueprint in one ```json block.".into() });
                };
                std::fs::write(self.dir.join(format!("rounds/{n}.json")), &text).ok();
                self.came(&text, looked)
            };
            // Nothing could be built: the last draft is there to be gone on with, and no blueprint but
            // the one before, if there was one.
            let last = go_round(writer, self.dir, first, &mut made, &mut judge, say)?.or(draft.map(|(_, text)| text));
            if let Some(last) = last.filter(|_| made.kept.is_none() && !self.asked.rough) {
                write(&self.dir.join(DRAFT), last)?;
            }
        }
        if let Some(json) = &made.kept {
            if let Some(before) = before.filter(|b| b != json) {
                write(&self.dir.join(WAS), before)?;
            }
            if let Some(words) = &self.asked.open {
                let said = self.asked.said.iter().chain([words]).cloned().collect();
                Asked { said, open: None, ..self.asked.clone() }.keep(self.dir)?;
            }
        }
        made.seconds = started.elapsed().as_secs_f64();
        let state = match (self.asked.rough, made.kept.is_some()) {
            (true, true) => "A rough design is there to be agreed to",
            (true, false) => "There is no rough design yet",
            (false, true) => "It can be built where it was asked for",
            (false, false) => "It cannot be built where it was asked for yet",
        };
        write(&self.dir.join("log.md"), log(&self.asked.words, self.dir, state, made.last.as_deref()))?;
        Ok(made)
    }
}

const WHOLE_AGAIN: &str = "Answer with the whole blueprint again, as it is to be, in one ```json block.";

/// What to answer with when only a rough design is asked for.
fn rough_told() -> String {
    format!(
        "Answer with a **rough design** in one ```json block (\"A rough design first\" in your guide): a blueprint of the main shapes alone, at most {MOST_ROUGH} steps. Whoever asked sees it see-through \
         where it is to stand, with its steps beside it, and agrees to it or says what is to be otherwise. After that you work it out exactly."
    )
}

/// A step as whoever draws one up writes it: what it sets down by its name alone.
fn bare(mut step: Value) -> Value {
    for of in step["work"].as_object_mut().into_iter().flat_map(|w| w.values_mut()).filter_map(Value::as_object_mut) {
        if of.remove("sha256").is_some()
            && let Some(Value::String(module)) = of.get_mut("module")
        {
            *module = plateau_engine::compose::namespace_of(module).to_string();
        }
    }
    step
}

/// Pictures in `folder`, each where whoever is shown them finds it, and what it shows.
fn listed(folder: &Path, shown: &[(String, String)]) -> String {
    list(shown.iter().map(|(file, what)| format!("`{}`: {what}", folder.join(file).display())))
}

fn list<S: AsRef<str>>(of: impl IntoIterator<Item = S>) -> String {
    of.into_iter().map(|l| format!("- {}\n", l.as_ref())).collect()
}

/// What it came to where it was asked for, and its pictures; `about` what it takes, if it is a rough one.
/// None of it is the prompt.
fn report(design: &Named, about: Option<&str>, lines: &[String], shown: &[(String, String)]) -> String {
    let does = design.designs.get(&design.sha256).map(|d| d.does.clone()).unwrap_or_default();
    let shown: String = shown.iter().map(|(file, what)| format!("- `pictures/{file}`: {what}\n")).collect();
    let is = match about {
        Some(about) => format!("A rough design, `{}`: about {about}. What it is held to there is worked out once it is agreed to.", design.sha256),
        None => format!("Blueprint `{}`.", design.sha256),
    };
    format!("# {}\n\n{is}\n\n{does}\n\n## What it comes to there\n\n{}\n## Pictures\n\n{shown}", design.name, list(lines))
}

/// The guide whoever draws up a design is given.
pub fn blueprint_guide(repo: &Path) -> Result<String, String> {
    std::fs::read_to_string(repo.join("make/BLUEPRINT_GUIDE.md")).map_err(|e| format!("make/BLUEPRINT_GUIDE.md: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_element_is_told_of_without_where_it_is_written() {
        let said = [
            ("Standalone **rowboat** (elements/boat/element.rs).", "Standalone rowboat."),
            ("A small wooden car (elements/car/element.rs), WORLD_PLAN.md phase N: four wheels.", "A small wooden car: four wheels."),
            ("A hanging sign (of `oak`), and what hangs it (PLAN.md, I2). More.", "A hanging sign (of oak), and what hangs it. More."),
        ];
        for (from, to) in said {
            assert_eq!(plainly(from), to);
        }
    }
}

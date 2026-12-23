//! A design drawn up in words (ISLAND_PLAN.md, I4): `plateau design "<words>" --save WORLD --at X,Y,Z`.
//! Whoever asks is given a blueprint for that site (`plateau_engine::blueprint`), and nothing is
//! built. With `--around REF` it is made around a design that is built there already, such as a
//! staircase captured from the ground (`plateau blueprint capture`): what that made stays.
//!
//! The writer is told the ground about the site in the design's own axes (`survey`), what there is to
//! set down (`pieces`), and the design it goes around. It names those by their names, and never by a
//! hash. What it answers is counted out and built on a copy of the world, as the player's own work
//! (`estimate`), its checks tried there; what is wrong, or would not look as it was meant to, goes
//! back to it, at most `MOST_FIXES` times. Once it keeps everything it is shown it from outside and
//! within, to make it better, and may put that right once more.
//!
//! In `made/blueprints/NAME/`: `blueprint.json`, only while it keeps everything, else `draft.json`,
//! to be changed by hand (`plateau design --on NAME` judges it again and goes on from it);
//! `asked.json` and `site.plateau`, what was asked and the world it was asked in; `report.md`,
//! `log.md`, `rounds/` and `pictures/` as `workshop` keeps them. The model is not asked again for
//! anything that is done with the design: `plateau blueprint preview`, `start`, `build`.

use std::path::{Path, PathBuf};
use std::time::Instant;

use plateau_engine::blueprint::{Blueprint, Estimate, Site, Work};
use plateau_engine::body;
use plateau_engine::edit::{Edit, WorldSave};
use plateau_engine::gallery::{Gallery, Kind, observe};
use plateau_engine::laws::length;
use plateau_engine::live::{Action, World};
use plateau_engine::compose::CompiledElement;
use plateau_engine::modules::sha256_hex;
use plateau_engine::revision::GROUND;
use plateau_engine::trial::goes_out;
use plateau_engine::{Limits, Region, Size};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::blueprint::{Ground, LOCAL, Named, pictures, pictures_before, site_from, whole};
use crate::gallery::{BLUEPRINT, everything, find, flag, named, remix_dir};
use crate::workshop::{Came, go_round, log, write};
use crate::{Made, SEED, Writer, block_of};

pub const DRAFT: &str = "draft.json";
pub const ASKED: &str = "asked.json";
const SITE: &str = "site.plateau";
/// How far about the site the ground is told, in metres: to either side, into it and before it.
const ACROSS: i32 = 8;
const BEHIND: i32 = 16;
const BEFORE: i32 = 7;

/// What was asked, and where, kept to go on from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    pub words: String,
    /// The design it is made around, by its hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub around: Option<String>,
    /// Its origin in the world, in millimetres, and how many quarters it is turned.
    pub origin: [i32; 3],
    pub turn: u8,
    pub player: String,
    /// How tall whoever builds it is, in millimetres.
    pub builder: u32,
}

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
            Some(o) if o == who => "their own".to_string(),
            Some(_) => "someone else's: it stays as it is, and so does what it stands on".to_string(),
            None => "no one's".to_string(),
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
        let opening = if self.stands { "It can be built there, and would not look as it is meant to" } else { "It cannot be built there as it is" };
        format!("{opening}: {}\n\nAnswer with the whole blueprint again, put right, in one ```json block.", self.why.trim_end())
    }
}

/// A design to be drawn up, and all that is known of where it goes.
pub struct Job<'a> {
    pub root: &'a Path,
    /// Its folder.
    pub dir: &'a Path,
    pub asked: &'a Asked,
    pub around: Option<Named>,
    ground: Ground<'a>,
    site: Site,
    pieces: Vec<Piece>,
    /// How each step of `around` is found there again: its name, what makes it, the hash of what it
    /// sets down, and the strokes after it that may cover it.
    stays: Vec<(String, Action, Option<String>, Vec<Edit>)>,
}

impl Asked {
    /// What `words` ask for at the site `args` name (`--at`, `--turn`), by `--player`, `--around` a
    /// design, and as tall as whoever builds that, or `--size`.
    pub fn from_args(root: &Path, words: &str, args: &[String]) -> Result<Asked, String> {
        let site = site_from(args)?;
        let around = flag(args, "--around")?.map(|r| crate::blueprint::find(root, &r)).transpose()?;
        if let Some(d) = around.as_ref().filter(|d| !Gallery::at(root).has(&d.sha256)) {
            return Err(format!("{} is not in the Gallery, and what is made around it names it by its hash: plateau gallery publish it first", d.name));
        }
        let builder = match (&around, flag(args, "--size")?) {
            (Some(d), _) => d.designs.get(&d.sha256).map_or(0, |d| d.builder),
            (None, size) => (f64::from(size_of(size.as_deref())?) * 1000.0).round() as u32,
        };
        Ok(Asked { words: words.into(), around: around.map(|d| d.sha256), origin: site.origin, turn: site.turn, player: flag(args, "--player")?.unwrap_or_else(|| LOCAL.into()), builder })
    }

    /// For whom it is, and where it goes.
    pub fn told(&self) -> String {
        let [x, y, z] = self.origin.map(|c| c as f32 / 1000.0);
        format!("by someone {} tall, at {x},{y},{z}, turned {}", length(self.builder as f32 / 1000.0), self.turn)
    }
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
    for there in [BLUEPRINT, DRAFT, ASKED] {
        if dir.join(there).exists() {
            return Err(format!("{} is there already: give the new one another --name, or go on with it with --on", dir.join(there).display()));
        }
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut world = WorldSave::load(save).map_err(|e| format!("{}: {e:#}", save.display()))?;
    world.save_sealed(&dir.join(SITE), root).map_err(|e| format!("{e:#}"))?;
    write(&dir.join(ASKED), serde_json::to_string_pretty(asked).map_err(|e| e.to_string())? + "\n")
}

impl<'a> Job<'a> {
    /// What was begun in `dir`, and the design it goes around found where it is to be.
    pub fn open(root: &'a Path, dir: &'a Path, asked: &'a Asked) -> Result<Job<'a>, String> {
        let site = Site { origin: asked.origin, turn: asked.turn };
        let ground = Ground { root, path: dir.join(SITE), who: asked.player.clone() };
        let around = asked.around.as_deref().map(|sha| crate::blueprint::find(root, sha)).transpose()?;
        let mut stays = Vec::new();
        if let Some(d) = &around {
            let e = ground.estimate(d, site, None, &mut |_| {})?;
            if let Some(missing) = e.steps.iter().find(|s| s.action.is_some() && !s.there) {
                return Err(format!("{} is not built there: {} is missing. Say with --at and --turn where its origin is", d.name, missing.name));
            }
            let after = |i: usize| e.steps[i + 1..].iter().filter_map(|s| if let Some(Action::Sculpt { edit, .. }) = &s.action { Some(*edit) } else { None }).collect();
            stays = e.steps.iter().enumerate().filter_map(|(i, s)| Some((s.name.clone(), s.action.clone()?, e.plan.steps[i].work.module_sha256().map(str::to_string), after(i)))).collect();
        }
        Ok(Job { root, dir, asked, around, ground, site, pieces: pieces(root), stays })
    }

    fn size(&self) -> f32 {
        self.asked.builder as f32 / 1000.0
    }

    /// What is asked first: the site and how it `looks`, what there is to build with, and what is there
    /// to go around; and a draft that is there already, with what is wrong with it.
    fn first(&self, looks: &str, begun: Option<&str>) -> Result<String, String> {
        let mut world = self.ground.world(self.size())?;
        let mut s = format!("Draw up a Plateau blueprint: {}\n\nIt is built by someone {} mm tall (`builder`).\n\n## The site\n\n", self.asked.words, self.asked.builder);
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
        if let Some(said) = begun {
            // It ends with what to answer with.
            return Ok(s + said);
        }
        Ok(s + "Answer with the whole blueprint in one ```json block.")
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
                        let d = self.around.as_ref().filter(|d| d.name == name || d.sha256 == name).ok_or_else(|| format!("the step {id:?}: there is no blueprint {name:?} to build"))?;
                        of.insert("blueprint".into(), d.sha256.clone().into());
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
        if !design.checks.iter().any(|c| c.walk.as_ref().is_some_and(|w| w.size == self.asked.builder)) {
            out.push(format!("no check walks through it: name one with a `walk` by someone {} mm tall, from outside to the farthest place in it anyone is to go", self.asked.builder));
        }
        out
    }

    /// `text` judged: what it comes to, or what is wrong with it. If it is as it should be, it is kept
    /// in the folder, with its report and its pictures.
    fn judge(&self, text: &str) -> Result<Result<(String, Estimate), Wrong>, String> {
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
        let e = self.ground.estimate(&named, self.site, None, &mut |world| {
            for (name, action, sha, after) in &self.stays {
                if let Err(m) = world.found(&self.asked.player, self.size(), action, sha.as_deref(), after) {
                    wrong.push(format!("{name} of what it goes around is no longer as it was: {} at {:?}", m.what, self.site.of(m.at)));
                }
            }
            built = Some(world.to_save());
        })?;
        let stands = wrong.is_empty() && e.trouble.is_empty();
        wrong.splice(0..0, e.trouble.iter().chain(&e.notes).cloned());
        if !wrong.is_empty() {
            let done = if e.trouble.is_empty() { String::new() } else { format!("\n\nUp to there it came to:\n\n{}", list(e.lines().iter().filter(|l| !l.starts_with("CANNOT") && !l.starts_with("note")))) };
            return Ok(Err(Wrong { stands, why: format!("\n\n{}{done}", list(&wrong)) }));
        }
        write(&self.dir.join(BLUEPRINT), json.clone())?;
        std::fs::remove_file(self.dir.join(DRAFT)).ok();
        let folder = self.dir.join("pictures");
        std::fs::remove_dir_all(&folder).ok();
        let built = self.ground.opened(built.ok_or("it was built, and not shown")?, self.size())?;
        let shown = pictures(self.ground.world(self.size())?, Some(&built), &design, &e, self.site, &folder)?;
        write(&self.dir.join("report.md"), report(&named, &e, &shown))?;
        Ok(Ok((json, e)))
    }

    fn came(&self, text: &str, looked: bool) -> Result<Came, String> {
        Ok(match self.judge(text)? {
            Ok((source, e)) => {
                let said = format!("it can be built there: {} steps, {} checks kept", e.steps.len(), e.kept.len());
                let look = if looked { None } else { Some(self.look(&e)?) };
                Came::Kept { source, said, look }
            }
            Err(wrong) => Came::Broke {
                source: Some(text.to_string()),
                said: format!("{}: {}", if wrong.stands { "it would not look as it is meant to" } else { "it cannot be built there" }, wrong.first()),
                next: "mend",
                words: wrong.told(),
            },
        })
    }

    /// Its pictures, for the one look it is given once it can be built.
    fn look(&self, e: &Estimate) -> Result<(PathBuf, String), String> {
        let folder = self.dir.join("pictures");
        let report = std::fs::read_to_string(self.dir.join("report.md")).map_err(|e| e.to_string())?;
        let shown: String = report.lines().filter(|l| l.starts_with("- `pictures/")).map(|l| l.replace("`pictures/", &format!("`{}/", folder.display())) + "\n").collect();
        let words = format!(
            "It can be built there, and every check is kept:\n\n{}\nThese are pictures of the site as it is, and with it built, as the engine draws them (read them with your Read tool). Within, \
             everything is drawn as if it were lit; in the game it is only as bright as its lights and windows make it:\n\n{shown}\nLook at them as the one who asked would. Is it what was asked for? Does it look made for \
             that hill, and is it a good place to be in: is anything missing, bare, crooked, in the way, or cut off by the ground? Then answer with the whole blueprint again, made better, in one ```json \
             block. If it is already as good as you can make it, answer with it unchanged.",
            list(e.lines())
        );
        Ok((folder, words))
    }

    /// Asks for it until it keeps everything and was looked at, or was sent back often enough: what
    /// was kept is in the folder. A draft that is there already is judged first, and gone on from.
    pub fn work(&self, writer: &mut dyn Writer, say: &mut dyn FnMut(&str)) -> Result<Made, String> {
        let started = Instant::now();
        std::fs::create_dir_all(self.dir.join("rounds")).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let mut made = Made { kept: None, rounds: Vec::new(), fixes: 0, looked: false, seconds: 0.0, last: None };
        let mut begun = None;
        let draft = [DRAFT, BLUEPRINT].into_iter().find_map(|f| std::fs::read_to_string(self.dir.join(f)).ok());
        if let Some(text) = &draft {
            match self.judge(text)? {
                Ok((json, _)) => {
                    say("what is there can be built as it is");
                    made.kept = Some(json);
                }
                Err(wrong) => {
                    say(&format!("what is there is not as it should be ({}): going on from it", wrong.first()));
                    // Whatever becomes of the asking, it is there to go on from.
                    write(&self.dir.join(DRAFT), text.clone())?;
                    std::fs::remove_file(self.dir.join(BLUEPRINT)).ok();
                    begun = Some(format!("## What there is of it\n\n```json\n{}\n```\n\n{}", text.trim_end(), wrong.told()));
                }
            }
        }
        if made.kept.is_none() {
            let (folder, looks) = self.seen()?;
            let first = (self.first(&looks, begun.as_deref())?, Some(folder));
            let mut judge = |answer: &str, n: usize, looked: bool| {
                let Some(text) = block_of(answer, "json") else {
                    return Ok(Came::Broke { source: None, said: "no blueprint".into(), next: "mend", words: "There is no ```json block in your answer. Answer with the whole blueprint in one ```json block.".into() });
                };
                std::fs::write(self.dir.join(format!("rounds/{n}.json")), &text).ok();
                self.came(&text, looked)
            };
            // Nothing could be built: the last draft is there to be gone on with, and no blueprint.
            if let Some(last) = go_round(writer, self.dir, first, &mut made, &mut judge, say)?.or(draft).filter(|_| made.kept.is_none()) {
                write(&self.dir.join(DRAFT), last)?;
            }
        }
        made.seconds = started.elapsed().as_secs_f64();
        let state = if made.kept.is_some() { "It can be built where it was asked for" } else { "It cannot be built where it was asked for yet" };
        write(&self.dir.join("log.md"), log(&self.asked.words, self.dir, state, made.last.as_deref()))?;
        Ok(made)
    }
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

/// What it came to where it was asked for, and its pictures. None of it is the prompt.
fn report(design: &Named, e: &Estimate, shown: &[(String, String)]) -> String {
    let does = design.designs.get(&design.sha256).map(|d| d.does.clone()).unwrap_or_default();
    let shown: String = shown.iter().map(|(file, what)| format!("- `pictures/{file}`: {what}\n")).collect();
    format!("# {}\n\nBlueprint `{}`.\n\n{does}\n\n## What it comes to there\n\n{}\n## Pictures\n\n{shown}", design.name, design.sha256, list(e.lines()))
}

/// What a draft in the folder `dir` was asked for.
pub fn asked_in(dir: &Path) -> Result<Asked, String> {
    let path = dir.join(ASKED);
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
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

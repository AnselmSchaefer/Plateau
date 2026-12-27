//! `plateau blueprint …`: something built by hand kept as a design, and a design tried at a site,
//! approved, built there and gone on with (ISLAND_PLAN.md, I4). What a design is, what it comes to
//! and how its next step is worked out are the engine's (`plateau_engine::blueprint`). Here it is
//! asked for from the command line, on a saved world. No step of it asks a model.
//!
//! - `check REF|PATH`: a design counted out, and whether all it builds with is there. REF is a Gallery
//!   entry; PATH a made folder (`made/blueprints/X`) or its file.
//! - `capture --save WORLD --from X,Y,Z --to X,Y,Z --at X,Y,Z --name NAME`: what `--player` built by
//!   hand within that box, as a design with its origin at `--at`, into `made/blueprints/NAME/`. What
//!   was left out of it is said, with why.
//! - `survey --save WORLD --at X,Y,Z [--turn QUARTERS]`: the ground there and what stands on it, in a
//!   design's own axes: for whoever draws one up by hand.
//! - `preview REF|PATH --save WORLD --at X,Y,Z [--turn QUARTERS] [--pictures DIR]`: built on a copy of
//!   the world: every step and what it takes, what is there already, what is wrong, and pictures of
//!   the site as it is and as it would be. The save is not touched.
//! - `start REF --save WORLD --at X,Y,Z [--turn QUARTERS] [--delegate all|STEP,STEP…]`: a project
//!   begun there, if nothing speaks against it, those steps approved to be done without their owner.
//! - `build --save WORLD --project N [--steps K]`: the approved steps done, one after another, until
//!   one is their owner's to do, or something has changed.
//! - `step …`: the next step done by its owner as it was planned. `look …`: the next step was done by
//!   hand: if it is what was planned, it counts.
//! - `down --save WORLD --project N [--from STEP]`: what the project built taken down again, from the
//!   step on, or all of it, which ends it. What it cost comes back; what was there before stays.
//! - `change REF|PATH --save WORLD --project N [--delegate …]`: what it built, finished or not, made into
//!   what this design is: only what differs is taken down, and then built. Without `--yes` it is only
//!   said what that comes to.
//! - `--without STEP,STEP…` with `preview`, `start` and `change`: the design without those steps, which
//!   is kept in the Gallery as a design of its own once it is begun.
//! - `approve … [--delegate all|none|STEP,STEP…]`: what is left of it worked out again on the site as
//!   it is now, and agreed to anew. `cancel …`: given up; what is built stays.
//! - `status --save WORLD [--project N]`: how far each is, and what is left to do and to pay.
//!
//! `--player` is who does it (`local`, unless told). Everything goes through `World::apply`, and each
//! step is saved before the next is begun.

use std::path::{Path, PathBuf};

use plateau_engine::blueprint::{self, Blueprint, Builder, Changed, Designs, Does, Estimate, How, Site};
use plateau_engine::body::{Body, look};
use plateau_engine::edit::WorldSave;
use plateau_engine::gallery::Gallery;
use plateau_engine::live::projects::Then;
use plateau_engine::live::{Action, Actor, Outcome, World};
use plateau_engine::modules::{ModuleCheck, exact_bytes, locate};
use plateau_engine::picture::{Camera, picture};
use plateau_engine::world::OpenWorld;
use plateau_engine::{Limits, SIZES};

use crate::Settings;
use crate::gallery::{BLUEPRINT, flag, named, plain, point};

/// Whose hand it is, unless told.
pub(crate) const LOCAL: &str = "local";
/// The most pictures taken from where someone walks.
const MOST_WALKED: usize = 5;
/// How far about its origin a site is shown before anything is drawn up for it, in metres.
const AROUND: f32 = 7.0;

/// Pictures: each its file, and what it shows.
pub type Shown = Vec<(String, String)>;

/// The design `bytes` counted out, with everything it builds with there: its hash, and it with every
/// design in it.
pub fn whole(root: &Path, bytes: &[u8]) -> Result<(String, Designs), String> {
    let (sha, designs) = Designs::of(root, bytes)?;
    designs.lines(&sha)?;
    for (module, sha256) in designs.modules() {
        exact_bytes(&module, locate(&module, root), root, Some(&sha256), ModuleCheck::Strict).map_err(|e| format!("{e:#}"))?;
    }
    Ok((sha, designs))
}

/// What a design is called, its hash, and it with every design in it.
pub struct Named {
    pub name: String,
    pub sha256: String,
    pub designs: Designs,
}

impl Named {
    pub(crate) fn of(sha256: String, designs: Designs) -> Named {
        Named { name: designs.get(&sha256).map(|d| d.name.clone()).unwrap_or_default(), sha256, designs }
    }
}

/// The design `reference` names: a made folder or its file, or a Gallery entry.
pub fn find(root: &Path, reference: &str) -> Result<Named, String> {
    let on_disk = [PathBuf::from(reference), root.join(reference)].into_iter().find(|p| p.exists());
    let bytes = match on_disk {
        Some(path) => {
            let file = if path.is_dir() { path.join(BLUEPRINT) } else { path };
            std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))?
        }
        None => {
            let gallery = Gallery::at(root);
            let m = gallery.resolve(reference).map_err(|e| format!("{e:#}"))?;
            gallery.fetch(&m.sha256).ok_or_else(|| format!("entry {} is not whole", m.sha256))?.1
        }
    };
    let (sha256, designs) = whole(root, &bytes)?;
    Ok(Named::of(sha256, designs))
}

/// A world opened to be built in by `who`.
pub struct Ground<'a> {
    pub root: &'a Path,
    pub path: PathBuf,
    pub who: String,
}

impl Ground<'_> {
    fn load(&self) -> Result<WorldSave, String> {
        WorldSave::load(&self.path).map_err(|e| format!("{}: {e:#}", self.path.display()))
    }

    /// The world of the save, for someone `size` tall.
    pub(crate) fn world(&self, size: f32) -> Result<World, String> {
        self.opened(self.load()?, size)
    }

    pub(crate) fn opened(&self, save: WorldSave, size: f32) -> Result<World, String> {
        World::open(save, None, self.root, Limits::default(), ModuleCheck::Strict, size).map(|(w, _)| w).map_err(|e| format!("{}: {e:#}", self.path.display()))
    }

    /// The builder of a design, before the site and looking at it.
    fn builder(&self, world: &mut World, site: Site, size: f32) -> Result<Body, String> {
        let [x, y, z] = site.to_world([0.0, 0.0, 2.0 * size]);
        Body::standing(&mut world.combined(), [x as f64, (y + 4.0 * size) as f64, z as f64], size).map_err(|e| format!("{e:#}"))
    }

    /// `design` without the steps `out`, tried at `site`: it as it is then, and what it comes to.
    fn estimate_without(&self, design: &Named, out: &[String], site: Site, look: &mut dyn FnMut(&mut World)) -> Result<(Named, Estimate), String> {
        let size = design.designs.get(&design.sha256).ok_or("no such design")?.builder as f32 / 1000.0;
        let mut world = self.world(size)?;
        let body = self.builder(&mut world, site, size)?;
        let by = Builder { root: self.root, who: &self.who, body: &body };
        let (sha256, designs, e) = blueprint::estimate_without(self.load()?, &by, &design.designs, &design.sha256, out, site, look)?;
        Ok((Named::of(sha256, designs), e))
    }

    /// `design` tried at `site`, or what is left of the project `id`. `look` is shown the copy when it
    /// is built.
    pub fn estimate(&self, design: &Named, site: Site, id: Option<u32>, look: &mut dyn FnMut(&mut World)) -> Result<Estimate, String> {
        let size = design.designs.get(&design.sha256).ok_or("no such design")?.builder as f32 / 1000.0;
        let mut world = self.world(size)?;
        let body = self.builder(&mut world, site, size)?;
        blueprint::estimate(self.load()?, &Builder { root: self.root, who: &self.who, body: &body }, &design.designs, &design.sha256, site, id, look)
    }

    /// What was built by `was`, the project `id`, made into what `now` is without the steps `out`
    /// (`blueprint::change`), if it can be. `look` is shown the copy when it is built.
    pub fn change(&self, was: &Named, now: &Named, out: &[String], id: u32, look: &mut dyn FnMut(&mut World)) -> Result<Result<(Named, Changed), String>, String> {
        let world = self.world(SIZES[1].1)?;
        let p = world.project(id).ok_or_else(|| format!("there is no project {id}"))?;
        let (site, size) = (Site { origin: p.plan.origin, turn: p.plan.turn }, p.plan.size_mm as f32 / 1000.0);
        let mut world = self.world(size)?;
        let body = self.builder(&mut world, site, size)?;
        let by = Builder { root: self.root, who: &self.who, body: &body };
        Ok(blueprint::change_without(self.load()?, &by, &was.designs, &now.designs, &now.sha256, out, id, look).map(|(sha256, designs, c)| (Named::of(sha256, designs), c)))
    }

    /// Asks `action` of the saved world, and saves what came of it: what was said.
    fn ask(&self, world: &mut World, body: &mut Body, action: Action) -> Result<String, String> {
        match world.apply_settled(Actor { id: &self.who, body }, action) {
            Outcome::Done(s) => {
                world.save(&self.path).map_err(|e| format!("{}: {e:#}", self.path.display()))?;
                Ok(s.said.unwrap_or_default())
            }
            other => Err(other.said().unwrap_or("nothing came of it").to_string()),
        }
    }
}

/// A picture to be taken: its file's name, what it shows, and from where.
type View = (String, String, Camera);

/// Two looks at a site `extent` metres about its origin: from before it, wherever that is not hidden
/// by what stands there, and from above.
fn about(world: &mut World, site: Site, extent: f32) -> Result<[View; 2], String> {
    let e = |e: plateau_engine::Error| format!("{e:#}");
    let person = SIZES[1].1;
    let far = (1.3 * extent).max(4.0);
    let at = site.to_world([0.0, 0.6, -0.15 * extent]);
    let mut best: Option<(f32, [f32; 3])> = None;
    for (near, side) in [1.0, 0.7, 0.45].into_iter().flat_map(|n| [0.35, -0.35, 0.0].map(|s| (n * far, s))) {
        let [x, y, z] = site.to_world([side * near, 12.0, near]);
        let stands = Body::standing(&mut world.combined(), [x as f64, y as f64, z as f64], person).map_err(e)?;
        let eye = [x, stands.feet[1] as f32 + 0.94 * person + 0.12 * near, z];
        let way = [0, 1, 2].map(|k| at[k] - eye[k]);
        let long = way.iter().map(|w| w * w).sum::<f32>().sqrt().max(1e-3);
        let seen = look(&mut world.combined(), eye.map(f64::from), way.map(|w| w / long), person, long).map_err(e)?;
        let clear = seen.map_or(1.0, |h| (0..3).map(|k| (h[k] as f32 - eye[k]).powi(2)).sum::<f32>().sqrt() / long);
        // From the first place where nothing stands in the way for most of it, else from the clearest.
        if best.is_none_or(|(c, _)| clear > c) {
            best = Some((clear, eye));
        }
        if clear > 0.7 {
            break;
        }
    }
    let eye = best.map_or(at, |(_, eye)| eye);
    Ok([
        ("outside".into(), "from before it".into(), Camera { eye, at, fov: 55.0, size: person }),
        ("above".into(), "from above, looking down into the hill".into(), Camera { eye: site.to_world([0.0, 1.2 * far, 0.8 * far]), at: site.to_world([0.0, 0.0, -0.3 * extent]), fov: 55.0, size: person }),
    ])
}

/// From each place someone walks through in the checks of `design` towards the next, at eye height.
fn walked(design: &Blueprint, site: Site) -> Vec<View> {
    let mut out = Vec::new();
    for (name, w) in design.checks.iter().filter_map(|c| c.walk.as_ref().map(|w| (&c.name, w))) {
        let size = w.size as f32 / 1000.0;
        let m = |p: [i32; 3], up: f32| site.to_world([p[0] as f32 / 1000.0, p[1] as f32 / 1000.0 + up, p[2] as f32 / 1000.0]);
        for (i, pair) in w.through.windows(2).enumerate() {
            let camera = Camera { eye: m(pair[0], 0.94 * size), at: m(pair[1], 0.8 * size), fov: 75.0, size };
            out.push((format!("{}-{}", slug(name), i + 1), format!("{name}: from {:?} towards {:?}, at eye height", pair[0], pair[1]), camera));
        }
    }
    out.truncate(MOST_WALKED);
    out
}

fn taken(world: &World, views: &[View], state: &str, dir: &Path) -> Result<Shown, String> {
    let e = |e: plateau_engine::Error| format!("{e:#}");
    let (w, h) = (Settings::default().view_width, Settings::default().view_width * 9 / 16);
    let copy = OpenWorld::open(world.to_save(), &world.root, None, SIZES[1].1, Limits::default()).map_err(e)?;
    let mut out = Vec::new();
    for (file, what, camera) in views {
        let pixels = picture(&|| copy.solid(), camera, w, h).map_err(e)?;
        let file = format!("{state}-{file}.png");
        crate::write_png(&dir.join(&file), &pixels, w, h)?;
        out.push((file, format!("{state}, {what}")));
    }
    Ok(out)
}

/// A site as it is, from the two places about it that show what comes to `reach` metres from its
/// origin: the views, and their pictures in `dir`.
fn as_it_is(world: &mut World, site: Site, reach: f32, dir: &Path) -> Result<(Vec<View>, Shown), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let views = about(world, site, reach)?.to_vec();
    let shown = taken(world, &views, "before", dir)?;
    Ok((views, shown))
}

/// Pictures into `dir` of a site before anything is drawn up for it. Each: its file, and what it shows.
pub fn pictures_before(world: &mut World, site: Site, dir: &Path) -> Result<Shown, String> {
    Ok(as_it_is(world, site, AROUND, dir)?.1)
}

/// Pictures into `dir` of a site as it is (`before`) and with `design`, which came to `estimate` there,
/// `built`: from the same two places about it, and along every walk of its checks.
pub fn pictures(mut before: World, built: Option<&World>, design: &Blueprint, estimate: &Estimate, site: Site, dir: &Path) -> Result<Shown, String> {
    let (mut views, mut out) = as_it_is(&mut before, site, extent(estimate, site), dir)?;
    if let Some(built) = built {
        views.extend(walked(design, site));
        out.extend(taken(built, &views, "built", dir)?);
    }
    Ok(out)
}

/// Pictures into `dir` of what was built by `design` as it stands: from the two places about it, and along
/// every walk of its checks.
pub fn pictures_as_built(world: &mut World, design: &Named, site: Site, dir: &Path) -> Result<Shown, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let o = site.origin.map(|c| c as f32 / 1000.0);
    let laid = design.designs.laid(&design.sha256, site)?;
    let reach = laid.iter().filter(|l| l.does != Does::Look).flat_map(|l| l.bounds).flat_map(|p| [0, 2].map(|k| (p[k] - o[k]).abs())).fold(2.0, f32::max);
    let mut views = about(world, site, reach)?.to_vec();
    views.extend(design.designs.get(&design.sha256).into_iter().flat_map(|d| walked(d, site)));
    taken(world, &views, "standing", dir)
}

pub(crate) fn slug(s: &str) -> String {
    let s: String = s.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    s.split('-').filter(|w| !w.is_empty()).take(4).collect::<Vec<_>>().join("-")
}

/// How far a design reaches from its origin, in metres.
fn extent(estimate: &Estimate, site: Site) -> f32 {
    let o = site.origin.map(|c| c as f32 / 1000.0);
    let steps = estimate.steps.iter().filter(|s| s.bounds[0] != s.bounds[1]);
    steps.flat_map(|s| s.bounds).flat_map(|p| [0, 2].map(|k| (p[k] - o[k]).abs())).fold(2.0, f32::max)
}

/// Whether a step of this name is approved to be done without its owner.
type Approved = Box<dyn Fn(&str) -> bool>;

/// `NAME`s of a comma-separated list, or all, or none: which steps are approved to be done without
/// their owner. A name a design gives a nested one stands for every step of that.
fn approving(asked: Option<&str>, steps: &[blueprint::Planned]) -> Result<Approved, String> {
    match asked {
        None | Some("none") => Ok(Box::new(|_| false)),
        Some("all") => Ok(Box::new(|_| true)),
        Some(list) => {
            let names: Vec<String> = list.split(',').map(|n| n.trim().to_string()).collect();
            let is = |step: &str, name: &str| step == name || step.strip_prefix(name).is_some_and(|rest| rest.starts_with('.'));
            if let Some(none) = names.iter().find(|n| !steps.iter().any(|s| is(&s.name, n))) {
                return Err(format!("it has no step {none:?}: {}", steps.iter().map(|s| s.name.as_str()).collect::<Vec<_>>().join(", ")));
            }
            Ok(Box::new(move |step| names.iter().any(|n| is(step, n))))
        }
    }
}

/// The steps left out (`--without`).
fn without(args: &[String]) -> Result<Vec<String>, String> {
    Ok(flag(args, "--without")?.map(|l| l.split(',').map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).collect()).unwrap_or_default())
}

/// `d` is in the Gallery, from where it is gone on with once it is begun; there now, if it is the entry
/// `from` without some of its steps.
fn in_gallery(root: &Path, d: &Named, from: &Named, who: &str) -> Result<(), String> {
    let gallery = Gallery::at(root);
    if !gallery.has(&from.sha256) {
        return Err(format!("{} is not in the Gallery, and what is built of it is gone on with from there: plateau gallery publish it first", from.name));
    }
    if !gallery.has(&d.sha256) {
        let text = d.designs.get(&d.sha256).ok_or("no such design")?.to_json();
        gallery.add_design(&text, who, None, Some(&from.sha256))?;
    }
    Ok(())
}

fn number<T: std::str::FromStr>(args: &[String], name: &str) -> Result<Option<T>, String>
where
    T::Err: std::fmt::Display,
{
    flag(args, name)?.map(|v| v.trim_start_matches('#').parse::<T>().map_err(|e| format!("{name} {v}: {e}"))).transpose()
}

pub(crate) fn site_from(args: &[String]) -> Result<Site, String> {
    let at = point(&flag(args, "--at")?.ok_or("where? --at X,Y,Z: its origin")?)?;
    Ok(Site::at(at, number::<u8>(args, "--turn")?.unwrap_or(0)))
}

fn ground_from<'a>(root: &'a Path, args: &[String]) -> Result<Ground<'a>, String> {
    let path = PathBuf::from(flag(args, "--save")?.ok_or("in which world? --save WORLD.plateau")?);
    Ok(Ground { root, path, who: flag(args, "--player")?.unwrap_or_else(|| LOCAL.into()) })
}

fn lines(of: impl IntoIterator<Item = String>) -> String {
    of.into_iter().map(|l| format!("  {l}\n")).collect()
}

/// `plateau blueprint ARGS…` under `root`: what to print.
pub fn run(root: &Path, args: &[String]) -> Result<String, String> {
    const VALUED: &[&str] = &["--save", "--at", "--turn", "--player", "--pictures", "--delegate", "--project", "--steps", "--from", "--to", "--name", "--size", "--without"];
    let rest = args.get(1..).unwrap_or_default();
    let design = || -> Result<Named, String> { find(root, plain(rest, VALUED).first().ok_or("which design? name a Gallery entry, or a made folder")?) };
    match args.first().map(String::as_str) {
        Some("check") => {
            let d = design()?;
            Ok(format!("{} ({})\n{}", d.name, &d.sha256[..12], lines(d.designs.lines(&d.sha256)?)))
        }
        Some("capture") => {
            let ground = ground_from(root, rest)?;
            let name = flag(rest, "--name")?.ok_or("--name NAME: what it is kept as")?;
            named(&name)?;
            let corner = |f: &str| point(&flag(rest, f)?.ok_or(format!("{f} X,Y,Z: a corner of the box it was built in"))?);
            let (a, b) = (corner("--from")?, corner("--to")?);
            let (lo, hi) = ([0, 1, 2].map(|k| a[k].min(b[k])), [0, 1, 2].map(|k| a[k].max(b[k])));
            let mut world = ground.world(SIZES[1].1)?;
            let taken = blueprint::capture(&mut world, &ground.who, (lo, hi), site_from(rest)?, &name)?;
            let dir = root.join("made/blueprints").join(&name);
            if dir.join(BLUEPRINT).exists() {
                return Err(format!("{} is there already: give this one another --name", dir.display()));
            }
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            std::fs::write(dir.join(BLUEPRINT), taken.design.to_json()).map_err(|e| format!("{}: {e}", dir.display()))?;
            let d = find(root, &dir.to_string_lossy())?;
            let left = lines(taken.left.iter().map(|l| format!("left out: {l}")));
            Ok(format!("{name} ({}), into {}\n{}{left}keep it:  plateau gallery publish {}\n", &d.sha256[..12], dir.join(BLUEPRINT).display(), lines(d.designs.lines(&d.sha256)?), dir.display()))
        }
        Some("survey") => {
            let (ground, size) = (ground_from(root, rest)?, crate::design::size_of(flag(rest, "--size")?.as_deref())?);
            crate::design::survey(&mut ground.world(size)?, site_from(rest)?, &ground.who, size)
        }
        Some("preview") => {
            let (d, ground, site) = (design()?, ground_from(root, rest)?, site_from(rest)?);
            preview(&d, &without(rest)?, &ground, site, flag(rest, "--pictures")?.map(PathBuf::from).as_deref()).map(|(out, _)| out)
        }
        Some("start") => {
            let (whole, ground, site) = (design()?, ground_from(root, rest)?, site_from(rest)?);
            in_gallery(root, &whole, &whole, &ground.who)?;
            let (d, e) = ground.estimate_without(&whole, &without(rest)?, site, &mut |_| {})?;
            let told = lines(e.lines());
            if !e.trouble.is_empty() {
                return Err(format!("{} cannot be built there as it is:\n{told}", d.name));
            }
            in_gallery(root, &d, &whole, &ground.who)?;
            let plan = e.approved(approving(flag(rest, "--delegate")?.as_deref(), &e.steps)?);
            let (id, yours) = (plan.id, plan.steps.iter().filter(|s| !s.delegated).count());
            let size = plan.size_mm as f32 / 1000.0;
            let mut world = ground.world(size)?;
            let mut body = ground.builder(&mut world, site, size)?;
            ground.ask(&mut world, &mut body, Action::StartProject { plan: plan.into() })?;
            Ok(format!("project {id}: {} at {:?}, {} steps, {yours} of them yours to do\n{told}", d.name, site.origin, e.steps.len()))
        }
        Some("down") => {
            let (ground, id) = (ground_from(root, rest)?, project_from(rest)?);
            let mut world = ground.world(SIZES[1].1)?;
            let p = world.project(id).ok_or_else(|| format!("there is no project {id}"))?;
            let (site, size) = (Site { origin: p.plan.origin, turn: p.plan.turn }, p.plan.size_mm as f32 / 1000.0);
            let from = flag(rest, "--from")?;
            let steps = p.steps_from(from.as_deref())?;
            let mut body = ground.builder(&mut world, site, size)?;
            let said = ground.ask(&mut world, &mut body, Action::TakeDown { project: id, steps, then: if from.is_none() { Then::Over } else { Then::Again } })?;
            Ok(if from.is_none() { format!("{said}. Project {id} is over\n") } else { format!("{said}\n{}", told(&world, id)?) })
        }
        Some("change") => {
            let (whole, ground, id) = (design()?, ground_from(root, rest)?, project_from(rest)?);
            in_gallery(root, &whole, &whole, &ground.who)?;
            let (was, site, _) = begun(&ground, id)?;
            let (d, c) = ground.change(&was, &whole, &without(rest)?, id, &mut |_| {})??;
            let told = lines(c.lines());
            if !c.estimate.trouble.is_empty() {
                return Err(format!("it cannot be made into {}:\n{told}", d.name));
            }
            if !rest.iter().any(|a| a == "--yes") {
                return Ok(format!("{told}nothing was changed: with --yes it is\n"));
            }
            in_gallery(root, &d, &whole, &ground.who)?;
            let approved = approving(flag(rest, "--delegate")?.as_deref(), &c.estimate.steps)?;
            let size = c.plan.size_mm as f32 / 1000.0;
            let mut world = ground.world(size)?;
            let mut body = ground.builder(&mut world, site, size)?;
            ground.ask(&mut world, &mut body, c.asked(approved))?;
            Ok(format!("{told}{}", self::told(&world, id)?))
        }
        Some("build") => {
            let most = number::<usize>(rest, "--steps")?.unwrap_or(usize::MAX);
            work(root, rest, How::Delegated, most)
        }
        Some("step") => work(root, rest, How::ByHand, 1),
        Some("look") => work(root, rest, How::Found, 1),
        Some("approve") => {
            let (ground, id) = (ground_from(root, rest)?, project_from(rest)?);
            let (d, site, _) = begun(&ground, id)?;
            let e = ground.estimate(&d, site, Some(id), &mut |_| {})?;
            if !e.trouble.is_empty() {
                return Err(format!("it cannot be gone on with as it is:\n{}", lines(e.lines())));
            }
            let plan = e.approved(approving(flag(rest, "--delegate")?.as_deref(), &e.steps)?);
            let size = plan.size_mm as f32 / 1000.0;
            let mut world = ground.world(size)?;
            let mut body = ground.builder(&mut world, site, size)?;
            ground.ask(&mut world, &mut body, Action::ReviseProject { plan: plan.into() })?;
            status(root, &ground, Some(id))
        }
        Some("cancel") => {
            let (ground, id) = (ground_from(root, rest)?, project_from(rest)?);
            let mut world = ground.world(SIZES[1].1)?;
            let p = world.project(id).ok_or_else(|| format!("there is no project {id}"))?;
            let (site, size, done) = (Site { origin: p.plan.origin, turn: p.plan.turn }, p.plan.size_mm as f32 / 1000.0, p.completed());
            let mut body = ground.builder(&mut world, site, size)?;
            ground.ask(&mut world, &mut body, Action::CancelProject { project: id })?;
            Ok(format!("project {id} is given up. The {done} steps done stay as they are, and nothing is held for the rest\n"))
        }
        Some("status") => status(root, &ground_from(root, rest)?, number(rest, "--project")?),
        _ => Err(USAGE.into()),
    }
}

fn project_from(args: &[String]) -> Result<u32, String> {
    number(args, "--project")?.ok_or("which one? --project N".to_string())
}

/// `design` tried at `site`, without the steps `out`: what it comes to in words, and as it is.
pub fn preview(design: &Named, out: &[String], ground: &Ground<'_>, site: Site, into: Option<&Path>) -> Result<(String, Estimate), String> {
    let mut shown = Vec::new();
    let mut built = None;
    let (design, e) = ground.estimate_without(design, out, site, &mut |world| built = Some(world.to_save()))?;
    if let Some(dir) = into {
        let plain = design.designs.get(&design.sha256).ok_or("no such design")?;
        let built = built.map(|save| ground.opened(save, SIZES[1].1)).transpose()?;
        shown = pictures(ground.world(SIZES[1].1)?, built.as_ref(), plain, &e, site, dir)?;
        shown.iter_mut().for_each(|(file, _)| *file = dir.join(&*file).display().to_string());
    }
    let told = lines(e.lines());
    let pictured = lines(shown.iter().map(|(file, what)| format!("picture {file}: {what}")));
    Ok((format!("{} ({}) at {:?}, turned {}\n{told}{pictured}nothing was changed\n", design.name, &design.sha256[..12], site.origin, site.turn), e))
}

/// The design, site and owner of the project `id`.
pub(crate) fn begun(ground: &Ground<'_>, id: u32) -> Result<(Named, Site, String), String> {
    let world = ground.world(SIZES[1].1)?;
    let p = world.project(id).ok_or_else(|| format!("there is no project {id} in {}", ground.path.display()))?;
    let sha256 = p.plan.blueprint.clone();
    let designs = Designs::read(ground.root, &sha256)?;
    Ok((Named::of(sha256, designs), Site { origin: p.plan.origin, turn: p.plan.turn }, p.owner.clone()))
}

/// Up to `most` steps of a project done, one after another, each saved before the next.
fn work(root: &Path, args: &[String], how: How, most: usize) -> Result<String, String> {
    let (ground, id) = (ground_from(root, args)?, project_from(args)?);
    let (d, site, _) = begun(&ground, id)?;
    let size = d.designs.get(&d.sha256).ok_or("no such design")?.builder as f32 / 1000.0;
    let mut world = ground.world(size)?;
    let mut body = ground.builder(&mut world, site, size)?;
    let mut out = String::new();
    for done in 0..most {
        let asked = blueprint::next(&mut world, root, &d.designs, id, how).and_then(|action| {
            let Action::BuildStep { step, found, .. } = &action else { return Err("no step".into()) };
            let line = format!("  {step}: {}\n", if *found { "it is there already, and counts" } else { "done" });
            ground.ask(&mut world, &mut body, action).map(|_| line)
        });
        match asked {
            Ok(line) => out += &line,
            Err(why) if done == 0 => return Err(why),
            Err(why) => {
                out += &format!("  stopped: {why}\n");
                break;
            }
        }
    }
    Ok(out + &told(&world, id)?)
}

/// A project, in a line.
fn told(world: &World, id: u32) -> Result<String, String> {
    let p = world.project(id).ok_or_else(|| format!("there is no project {id}"))?;
    let next = p.next_step().map_or("it is finished".into(), |s| format!("next is {}, {}", s.name, if s.delegated { "approved to be done" } else { "its owner's to do" }));
    let (spent, held) = (p.spent(), p.reserved());
    let bill = if spent == held { String::new() } else { format!("; {:.1} s of work, {} timber and {} stone spent, {:.1} s, {} and {} held", spent.ticks as f32 / 60.0, spent.timber, spent.stone, held.ticks as f32 / 60.0, held.timber, held.stone) };
    Ok(format!("project {id} of {}: {} of {} steps done, {next}{bill}\n", p.owner, p.completed(), p.plan.steps.len()))
}

fn status(root: &Path, ground: &Ground<'_>, id: Option<u32>) -> Result<String, String> {
    let world = ground.world(SIZES[1].1)?;
    let Some(id) = id else {
        let all: Vec<u32> = world.projects().map(|p| p.plan.id).collect();
        let told: Vec<String> = all.iter().map(|&id| told(&world, id)).collect::<Result<_, _>>()?;
        return Ok(if told.is_empty() { "nothing is being built there\n".into() } else { told.concat() });
    };
    let line = told(&world, id)?;
    let owner = world.project(id).map(|p| p.owner.clone()).unwrap_or_default();
    let mine: Vec<String> = world.project(id).into_iter().flat_map(|p| p.plan.steps[p.completed()..].iter().filter(|s| !s.delegated).map(|s| s.name.clone())).collect();
    drop(world);
    // As its owner would find it, whoever asks.
    let ground = Ground { root, path: ground.path.clone(), who: owner };
    let (d, site, _) = begun(&ground, id)?;
    let e = ground.estimate(&d, site, Some(id), &mut |_| {})?;
    let yours = if mine.is_empty() { String::new() } else { format!("  its owner's to do: {}\n", mine.join(", ")) };
    Ok(format!("{line}{}{yours}", lines(e.lines())))
}

pub const USAGE: &str = "plateau blueprint check REF|PATH\n\
     plateau blueprint capture --save WORLD.plateau --from X,Y,Z --to X,Y,Z --at X,Y,Z [--turn QUARTERS] --name NAME [--player P]\n\
     plateau blueprint survey --save WORLD.plateau --at X,Y,Z [--turn QUARTERS] [--size tiny|person|METRES] [--player P]: the ground there, in a design's axes\n\
     plateau blueprint preview REF|PATH --save WORLD.plateau --at X,Y,Z [--turn QUARTERS] [--pictures DIR] [--without STEP,STEP…] [--player P]\n\
     plateau blueprint start REF --save WORLD.plateau --at X,Y,Z [--turn QUARTERS] [--delegate all|STEP,STEP…] [--without STEP,STEP…] [--player P]\n\
     plateau blueprint build --save WORLD.plateau --project N [--steps K] [--player P]: what is approved, until a step is its owner's\n\
     plateau blueprint step | look --save WORLD.plateau --project N [--player P]: the next step by its owner, or found done by hand\n\
     plateau blueprint approve --save WORLD.plateau --project N [--delegate all|none|STEP,STEP…] | cancel … | status …\n\
     plateau blueprint down --save WORLD.plateau --project N [--from STEP]: what it built taken down again, from that step on, or all\n\
     plateau blueprint change REF|PATH --save WORLD.plateau --project N [--without STEP,STEP…] [--delegate …] [--yes]: made into what that design is\n\
     REF: a Gallery entry; PATH: a made folder, or its blueprint.json; --at: where its origin is; --turn: 0 to 3 quarters";

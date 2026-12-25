//! Building by a design (`F2`; ISLAND_PLAN.md, I4): one of the Gallery's blueprints shown where one
//! points, tried there on a copy of the world, begun, and built by hand, by itself, or some of each.
//!
//! - **`F2`** opens it, first at what one is building already, and leaves it. **`Tab`**: the next one.
//! - Before it is begun, **`R`** turns it a quarter, and **`O`** puts it where one has built some of it by
//!   hand. **`Enter`** tries it there: what it takes, what it gives, and why it cannot be; and once
//!   more, if it can, begins it. **`Esc`** puts it elsewhere.
//! - Begun, a box shows what comes next. **`Enter`** does that with one's own hands. **`F4`** looks
//!   whether one has made it already, one's own way. **`F3`** has all that is left done, one step
//!   after another, each as long as it takes, wherever one goes meanwhile; and stops it again.
//!   **`Shift+F3`** gives it up: what is built stays.
//! - Where materials are real (`real-tools`), **`F6`** brings it what one aims at, taken apart for its wood
//!   and stone, or, aiming at nothing of one's own, what it wants of what is in the pack. Its digging
//!   takes a tool in the hand or a machine beside it, and the next step waits until it is done.
//! - **`Shift+F2`** keeps what one built, all that hangs together with what one points at, as a design
//!   of one's own: where one points is where it is set down by, and the way one looks is into it.
//!
//! What a design comes to (`plateau_engine::blueprint::estimate`) is worked out beside the window, which
//! goes on meanwhile. No model is asked for any of it.
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bevy::prelude::*;
use plateau_engine::blueprint::{self, Builder, Designs, Does, Estimate, How, Laid, Site};
use plateau_engine::body::{self, Body};
use plateau_engine::compose::{PlacementTransform, euler_quat};
use plateau_engine::gallery::{Authored, Gallery, Intake, Kind, Lineage, Query, Reuse};
use plateau_engine::live::projects::{Project, Supplied};
use plateau_engine::Material;
use plateau_engine::live::{Action, World};

use crate::bounds::{Boxed, Tint};
use crate::{Asking, EditCtx, Player, aimed_element};

/// How far off one may point at where a design goes, in one's own heights.
const REACH: f32 = 14.0;
/// The most of what it comes to, and of what is wrong with it, told at once.
const MOST_TOLD: usize = 5;

/// A design there is to build.
struct Choice {
    sha256: String,
    name: String,
    by: String,
    does: String,
    designs: Designs,
}

/// What is shown: a design to begin, or one being built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Design(usize),
    Project(u32),
}

type Answer = Result<Estimate, String>;

/// A design tried at a site, or what is left of a project tried again.
struct Tried {
    site: Site,
    project: Option<u32>,
    /// It is to go on by itself once it is known what is left (`F3`).
    go: bool,
    coming: Mutex<Receiver<Answer>>,
    answer: Option<Answer>,
}

#[derive(Resource, Default)]
pub struct Build {
    open: bool,
    choices: Vec<Choice>,
    shown: Option<Shown>,
    turn: u8,
    site: Option<Site>,
    /// Whether it stays at `site` wherever one points (`O`).
    held: bool,
    tried: Option<Tried>,
    /// The steps of what is shown, where they lie.
    laid: Option<(String, Site, Vec<Laid>)>,
    /// What is being built by itself, and how many seconds until the next of it is done.
    going: Option<(u32, f32)>,
}

/// The designs of the Gallery that this engine can build.
fn choices(world: &World) -> Vec<Choice> {
    let gallery = Gallery::at(&world.root);
    let hits = gallery.search(&Query { kind: Some(Kind::Blueprint), ..Query::default() }).unwrap_or_default();
    let mut out: Vec<Choice> = hits.into_iter().filter(|h| h.row.refused.is_none()).filter_map(|h| {
        let designs = Designs::read(&world.root, &h.row.sha256).ok()?;
        let by = gallery.manifest(&h.row.sha256).map(|m| m.authored.author).unwrap_or_default();
        Some(Choice { name: h.row.name, by, does: h.row.description, designs, sha256: h.row.sha256 })
    }).collect();
    out.sort_by(|a, b| (&a.name, &a.sha256).cmp(&(&b.name, &b.sha256)));
    out
}

/// What `who` has begun and not finished.
fn begun<'a>(world: &'a World, who: &'a str) -> impl Iterator<Item = &'a Project> {
    world.projects().filter(move |p| p.owner == who && p.next_step().is_some())
}

fn seconds(ticks: u32) -> f32 {
    ticks as f32 / 60.0
}

impl Build {
    /// `F2`: what one is building comes first, then the designs there are, turned as one looks: into
    /// them.
    fn open(&mut self, world: &World, who: &str, turn: u8) -> Option<String> {
        self.choices = choices(world);
        (self.turn, self.site, self.held) = (turn, None, false);
        // F2 may have been closed while a delegated step stopped. Keep its
        // estimate attached to that project until the owner reviews it.
        self.tried = self.tried.take().filter(|t| begun(world, who).any(|p| Some(p.plan.id) == t.project));
        self.shown = self.tried.as_ref().and_then(|t| t.project).map(Shown::Project)
            .or_else(|| begun(world, who).next().map(|p| Shown::Project(p.plan.id)))
            .or((!self.choices.is_empty()).then_some(Shown::Design(0)));
        self.open = self.shown.is_some();
        (!self.open).then(|| "there is no design in the Gallery yet: Shift+F2 at something you built keeps it as one, and `plateau design` has one drawn up".into())
    }

    /// `Tab`.
    fn next(&mut self, world: &World, who: &str) {
        let all: Vec<Shown> = begun(world, who).map(|p| Shown::Project(p.plan.id)).chain((0..self.choices.len()).map(Shown::Design)).collect();
        let at = self.shown.and_then(|s| all.iter().position(|&a| a == s)).map_or(0, |i| (i + 1) % all.len().max(1));
        self.shown = all.get(at).copied();
        (self.tried, self.held) = (None, false);
    }

    fn choice(&self, world: &World) -> Option<&Choice> {
        match self.shown? {
            Shown::Design(i) => self.choices.get(i),
            Shown::Project(id) => self.choice_of(world, id).ok(),
        }
    }

    /// The design of the project `id`.
    fn choice_of(&self, world: &World, id: u32) -> Result<&Choice, String> {
        let sha256 = &world.project(id).ok_or("it is not being built any more")?.plan.blueprint;
        self.choices.iter().find(|c| c.sha256 == *sha256).ok_or_else(|| format!("its design {} is not in this Gallery", &sha256[..sha256.len().min(12)]))
    }

    /// Works out beside the window what is shown comes to at `site`, or what is left of `project`.
    fn work_out(&mut self, world: &World, who: &str, body: &Body, site: Site, project: Option<u32>, go: bool) -> Result<(), String> {
        let choice = match project {
            Some(id) => self.choice_of(world, id)?,
            None => self.choice(world).ok_or("nothing is chosen")?,
        };
        let (send, coming) = channel();
        let (root, save, who, body, designs, sha256) = (world.root.clone(), world.to_save(), who.to_string(), body.clone(), choice.designs.clone(), choice.sha256.clone());
        std::thread::spawn(move || {
            let by = Builder { root: &root, who: &who, body: &body };
            // No one listens once it is put elsewhere.
            let _ = send.send(blueprint::estimate(save, &by, &designs, &sha256, site, project, &mut |_| {}));
        });
        self.tried = Some(Tried { site, project, go, coming: Mutex::new(coming), answer: None });
        Ok(())
    }

    /// Takes what was worked out, once it is there. Whether it came just now.
    fn poll(&mut self) -> bool {
        let Some(tried) = self.tried.as_mut().filter(|t| t.answer.is_none()) else { return false };
        tried.answer = Some(match tried.coming.get_mut().map_or(Err(TryRecvError::Disconnected), |c| c.try_recv()) {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err("it could not be tried".into()),
        });
        true
    }

    /// What was worked out, if it is wanted for the project `id`, or for a site, and nothing is wrong
    /// with it.
    fn agreed(&self) -> Option<&Estimate> {
        let tried = self.tried.as_ref()?;
        tried.answer.as_ref()?.as_ref().ok().filter(|e| e.trouble.is_empty())
    }

    /// `Enter`: what is asked of the world now, if anything is. `Err`: why nothing is.
    fn enter(&mut self, world: &mut World, who: &str, body: &Body) -> Result<Option<Action>, String> {
        if self.tried.as_ref().is_some_and(|t| t.answer.is_none()) {
            return Err("it is still being tried".into());
        }
        match (self.shown.ok_or("nothing is chosen")?, self.agreed()) {
            (Shown::Design(_), Some(e)) => Ok(Some(Action::StartProject { plan: e.approved(|_| false).into() })),
            (Shown::Design(_), None) => {
                let site = self.site.ok_or("point at where it goes")?;
                self.work_out(world, who, body, site, None, false)?;
                Ok(None)
            }
            // The site has changed, and what is left is agreed to as it is now.
            (Shown::Project(id), Some(e)) => {
                let was = &world.project(id).ok_or("it is not being built any more")?.plan;
                let plan = e.approved(|name| was.steps.iter().any(|s| s.name == name && s.delegated));
                Ok(Some(Action::ReviseProject { plan: plan.into() }))
            }
            (Shown::Project(_), None) if self.tried.is_some() => Err("the estimate could not be approved. Press Esc to dismiss it".into()),
            (Shown::Project(id), None) => self.step(world, who, body, id, How::ByHand),
        }
    }

    /// The next step of the project `id`, done as `how` says. If it is no longer what was agreed to,
    /// what is left is worked out again.
    fn step(&mut self, world: &mut World, who: &str, body: &Body, id: u32, how: How) -> Result<Option<Action>, String> {
        let root = world.root.clone();
        let designs = &self.choice_of(world, id)?.designs;
        match blueprint::next(world, &root, designs, id, how) {
            Ok(action) => Ok(Some(action)),
            Err(why) if how == How::Found => Err(why),
            Err(why) => {
                let site = world.project(id).map(|p| Site { origin: p.plan.origin, turn: p.plan.turn }).ok_or("it is not being built any more")?;
                // A failed delegated step ends the run. Only the owner can
                // accept a replacement operation, even with the panel closed.
                self.going = None;
                self.shown = Some(Shown::Project(id));
                self.work_out(world, who, body, site, Some(id), false)?;
                Err(why)
            }
        }
    }

    /// `F3`: what is left of the project `id` goes on by itself, or no longer.
    fn go(&mut self, world: &World, who: &str, body: &Body, id: u32) -> Result<(), String> {
        if self.going.take().is_some() {
            return Ok(());
        }
        if self.tried.is_some() {
            return Err("finish reviewing the estimate first, or press Esc to dismiss it".into());
        }
        let p = world.project(id).ok_or("it is not being built any more")?;
        if p.plan.steps[p.completed()..].iter().all(|s| s.delegated) {
            self.going = p.next_step().map(|s| (id, seconds(s.cost.ticks)));
            return Ok(());
        }
        // Its owner is to do some of it: what is left is agreed to be done without them first.
        self.work_out(world, who, body, Site { origin: p.plan.origin, turn: p.plan.turn }, Some(id), true)
    }

    /// What goes on by itself, `dt` later: what is asked of the world for it now, if anything.
    fn go_on(&mut self, world: &mut World, who: &str, body: &Body, dt: f32) -> Result<Option<Action>, String> {
        // F3 authorizes changing who works, but never a different operation or price.
        if let Some(id) = self.tried.as_ref().filter(|t| t.go).and_then(|t| t.project)
            && let Some(e) = self.agreed()
        {
            let was = world.project(id).ok_or("it is not being built any more")?;
            let unchanged = e.approved(|name| was.plan.steps.iter().any(|s| s.name == name && s.delegated));
            if unchanged != *was.plan {
                self.tried.as_mut().expect("pending estimate").go = false;
                return Err("the plan has changed. Review it and press Enter to agree before resuming with F3".into());
            }
            let plan = e.approved(|_| true);
            self.tried = None;
            self.going = plan.steps.get(world.project(id).map_or(0, Project::completed)).map(|s| (id, seconds(s.cost.ticks)));
            let same = world.project(id).is_some_and(|p| *p.plan == plan);
            return Ok((!same).then(|| Action::ReviseProject { plan: plan.into() }));
        }
        let Some((id, left)) = &mut self.going else { return Ok(None) };
        // Work that is real takes the world's own time: what is under way is waited out.
        match world.project(*id).filter(|p| p.is_real()) {
            Some(p) => *left = seconds(p.busy_until().saturating_sub(world.clock) as u32),
            None => *left -= dt,
        }
        if *left > 0.0 {
            return Ok(None);
        }
        let id = *id;
        self.step(world, who, body, id, How::Delegated).inspect_err(|_| self.going = None)
    }

    /// Once `action` was done: what is shown, and what goes on, after it. What to say.
    fn after(&mut self, world: &World, action: &Action) -> Option<String> {
        match action {
            Action::StartProject { plan } => {
                (self.shown, self.tried, self.held) = (Some(Shown::Project(plan.id)), None, false);
                Some("it is begun: Enter does the next of it, F3 has all of it done".into())
            }
            Action::ReviseProject { .. } => {
                self.tried = None;
                None
            }
            Action::Supply { project, .. } => {
                let [timber, stone] = world.project(*project)?.wants();
                Some(if (timber, stone) == (0, 0) { "it has all it takes".into() } else { format!("it wants {} kg of timber and {} kg of stone yet", timber.div_ceil(1000), stone.div_ceil(1000)) })
            }
            Action::CancelProject { project } => {
                self.going = self.going.filter(|(id, _)| id != project);
                self.tried = None;
                None
            }
            Action::BuildStep { project, step, found, .. } => {
                self.tried = None;
                let next = world.project(*project).and_then(Project::next_step);
                self.going = self.going.filter(|(id, _)| id == project).and(next).map(|s| (*project, seconds(s.cost.ticks)));
                let did = format!("{step}: {}", if *found { "it is there already, and counts" } else { "done" });
                Some(if next.is_some() { did } else { format!("{did}. It is finished") })
            }
            _ => None,
        }
    }

    /// Where what is shown lies, kept up with where it is put.
    fn lay(&mut self, world: &World) {
        let site = match self.shown {
            Some(Shown::Project(id)) => world.project(id).map(|p| Site { origin: p.plan.origin, turn: p.plan.turn }),
            _ => self.tried.as_ref().map(|t| t.site).or(self.site),
        };
        let of = site.and_then(|site| Some((self.choice(world)?, site)));
        let Some((choice, site)) = of else {
            self.laid = None;
            return;
        };
        if self.laid.as_ref().is_some_and(|(sha256, at, _)| *sha256 == choice.sha256 && *at == site) {
            return;
        }
        self.laid = Some((choice.sha256.clone(), site, choice.designs.laid(&choice.sha256, site).unwrap_or_default()));
    }

    /// The boxes about what is shown: of what is begun, what is left, the next step plainest.
    pub fn boxes(&self, world: &World) -> Vec<Boxed> {
        let Some((_, _, laid)) = self.laid.as_ref().filter(|_| self.open) else { return Vec::new() };
        let done = match self.shown {
            Some(Shown::Project(id)) => world.project(id).map(Project::completed),
            _ => None,
        };
        let there = |i: usize| self.tried.as_ref().and_then(|t| t.answer.as_ref()?.as_ref().ok()?.steps.get(i)).is_some_and(|s| s.there);
        laid.iter().enumerate().skip(done.unwrap_or(0)).filter(|(i, l)| l.does != Does::Look && !there(*i)).map(|(i, l)| {
            let [lo, hi] = l.bounds;
            let middle = [0, 1, 2].map(|k| 0.5 * (f64::from(lo[k]) + f64::from(hi[k])));
            let half = Vec3::from_array([0, 1, 2].map(|k| 0.5 * (hi[k] - lo[k])));
            let color = match l.does {
                Does::Dig => [0.98, 0.50, 0.30],
                Does::Put => [0.62, 0.84, 0.98],
                Does::Set | Does::Look => [0.60, 0.92, 0.72],
            };
            (middle, half, Tint { color, fill: if done == Some(i) { 0.22 } else { 0.03 } })
        }).collect()
    }

    /// What is to be set down next, and how it will stand.
    pub fn ghost<'a>(&self, world: &'a World) -> Option<(&'a str, PlacementTransform)> {
        let Some(Shown::Project(id)) = self.shown.filter(|_| self.open) else { return None };
        let Action::Place { module, pos, yaw, rot, scale, .. } = world.project(id)?.next_step()?.work.action()? else { return None };
        Some((module, PlacementTransform::with_rot(*pos, rot.unwrap_or_else(|| euler_quat(*yaw, 0.0, 0.0)), *scale)))
    }

    /// What is shown, for the corner of the window.
    pub fn lines(&self, world: &World) -> Option<String> {
        let mut out = match (self.shown.filter(|_| self.open), self.going) {
            (Some(Shown::Design(i)), _) => {
                let c = self.choices.get(i)?;
                let steps = c.designs.steps(&c.sha256).map_or(0, |s| s.len());
                let mut s = format!("BUILD: {} by {} ({} of {}, {steps} steps)\n  {}", c.name, c.by, i + 1, self.choices.len(), short(&c.does, 150));
                if self.tried.is_none() {
                    s += if self.site.is_some() { "\n  (Enter tries it there, " } else { "\n  (point at where it goes; " };
                    s += "R turns it, O puts it where you have built some of it, Tab the next, F2 leaves)";
                }
                s
            }
            (Some(Shown::Project(id)), _) => self.told(world, id)?,
            // It goes on while one is about something else.
            (None, Some((id, _))) => self.told(world, id)?,
            (None, None) => return None,
        };
        let Some(tried) = self.tried.as_ref() else { return Some(out) };
        match &tried.answer {
            None => out += "\n  being tried on a copy of the world... (Esc leaves it)",
            Some(Err(why)) => out += &format!("\n  it cannot be tried: {why}\n  (Esc leaves it)"),
            Some(Ok(e)) => {
                for l in bill(e).into_iter().chain(e.trouble.iter().take(MOST_TOLD).map(|t| format!("CANNOT: {t}"))) {
                    out += &format!("\n  {l}");
                }
                if e.trouble.len() > MOST_TOLD {
                    out += &format!("\n  and {} more", e.trouble.len() - MOST_TOLD);
                }
                out += match (e.trouble.is_empty(), tried.project) {
                    (true, None) => "\n  (Enter begins it there, Esc puts it elsewhere)",
                    (true, Some(_)) => "\n  (that is what is left of it as the place is now: Enter agrees to it, Esc leaves it)",
                    (false, _) => "\n  (Esc leaves it)",
                };
            }
        }
        Some(out)
    }

    /// What is being built, how far it is, and what comes next.
    fn told(&self, world: &World, id: u32) -> Option<String> {
        let p = world.project(id)?;
        let (choice, at, all) = (self.choice_of(world, id), p.completed(), p.plan.steps.len());
        let name = choice.as_ref().map_or_else(|_| format!("project {id}"), |c| c.name.clone());
        let mut s = format!("BUILD: {name}, {at} of {all} steps done");
        let Some(next) = p.next_step() else { return Some(s + ": it is finished") };
        if p.is_real() {
            let ([timber, stone], [wood, rock]) = (p.in_store(), p.wants());
            s += &format!("\n  {} kg of timber and {} kg of stone lie ready; {} and {} more are wanted (F6 brings what you aim at, or what is in your pack)", timber / 1000, stone / 1000, wood.div_ceil(1000), rock.div_ceil(1000));
            let left = p.busy_until().saturating_sub(world.clock);
            if left > 0 {
                s += &format!("\n  being worked on: {:.0} s more", seconds(left as u32).ceil());
            }
        }
        let says = choice.ok().and_then(|c| Some(c.designs.steps(&c.sha256).ok()?.get(at)?.says())).unwrap_or_default();
        let going = self.going.filter(|(of, _)| *of == id);
        s += &match going {
            Some((_, left)) => format!("\n  being done: {}, {says}, {:.0} s more\n  (F3 stops after it{})", next.name, left.max(0.0).ceil(), if self.open { ", F2 leaves it to go on" } else { "; F2 shows it" }),
            None => format!(
                "\n  next: {}, {says} ({:.0} s of work)\n  (Enter does it, F4 looks whether you made it, F3 has all that is left done, Shift+F3 gives it up, Tab the next, F2 leaves)",
                next.name,
                seconds(next.cost.ticks).ceil()
            ),
        };
        Some(s)
    }
}

/// What it takes and gives, in a few lines.
fn bill(e: &Estimate) -> Vec<String> {
    let there = e.steps.iter().filter(|s| s.there).count();
    let mut out: Vec<String> = (there > 0).then(|| format!("{there} of its {} steps are there already", e.steps.len())).into_iter().collect();
    out.extend(e.lines().into_iter().filter(|l| ["in all ", "puts down ", "digs up ", "sets down "].iter().any(|s| l.starts_with(s))));
    match (e.trouble.is_empty(), e.kept.len()) {
        (_, 0) => {}
        (true, 1) => out.push("its one check is kept".into()),
        (true, n) => out.push(format!("all {n} of its checks are kept")),
        (false, n) => out.push(format!("only {n} of its checks {} kept", if n == 1 { "is" } else { "are" })),
    }
    out.extend(e.notes.iter().take(MOST_TOLD).map(|n| format!("note: {n}")));
    out
}

/// The first `most` letters of `text`, whole words of it.
fn short(text: &str, most: usize) -> String {
    let mut out = String::new();
    for word in text.split_whitespace() {
        if out.len() + word.len() > most {
            return out + "...";
        }
        out += if out.is_empty() { "" } else { " " };
        out += word;
    }
    out
}

/// Which quarter turn has one who looks along `yaw` look into a design.
fn quarter(yaw: f32) -> u8 {
    (yaw / std::f32::consts::FRAC_PI_2).round().rem_euclid(4.0) as u8
}

/// `Shift+F2`: all that `who` built and hangs together with what is at `at`, kept as a design with its
/// origin there: in `made/blueprints/`, and in the Gallery. What to say.
fn keep(world: &mut World, who: &str, size: f32, at: [f32; 3], turn: u8) -> Result<String, String> {
    let about = blueprint::together(world, who, at, size).ok_or("point at something you built, by hand or by a design")?;
    let made = world.root.join("made/blueprints");
    let slug: String = who.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let name = (1..).map(|n| format!("{}-{n}", slug.trim_matches('-'))).find(|n| !made.join(n).exists()).ok_or("no name is left")?;
    let taken = blueprint::capture(world, who, about, Site::at(at, turn), &name)?;
    let text = taken.design.to_json();
    let dir = made.join(&name);
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join("blueprint.json"), &text)).map_err(|e| format!("{}: {e}", dir.display()))?;
    let authored = Authored { name: name.clone(), description: taken.design.does.clone(), tags: vec![], author: who.into(), license: "unspecified".into(), reuse: Reuse::Remix, tests: Default::default() };
    let from = format!("made/blueprints/{name}/blueprint.json");
    let intake = Intake { kind: Kind::Blueprint, stem: "blueprint".into(), authored, lineage: Lineage::NEW, source: None, pictures: vec![], prompt: None, imported_from: Some(from), toolchain: "none".into() };
    Gallery::at(&world.root).add(text.as_bytes(), intake).map_err(|e| format!("{e:#}"))?;
    let left = if taken.left.is_empty() { String::new() } else { format!("; left out: {}", taken.left.join("; ")) };
    Ok(format!("kept as {name}, {} steps{left}", taken.design.steps.len()))
}

/// `F2` to `F4` and what goes with them, and what goes on by itself.
pub fn build_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let mut build = std::mem::take(&mut *ctx.build);
    let what = input(&mut build, ctx, player, a);
    match what {
        Ok(Some(action)) => {
            let done = ctx.apply(player, action.clone()).is_done();
            if done && let Some(said) = build.after(&ctx.world.0, &action) {
                player.say(said);
            } else if !done {
                build.going = None;
            }
        }
        Ok(None) => {}
        Err(why) => player.say(why),
    }
    build.lay(&ctx.world.0);
    *ctx.build = build;
}

fn input(build: &mut Build, ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) -> Result<Option<Action>, String> {
    let who = ctx.sculpt.player_id.clone();
    let pressed = |k: KeyCode| !a.ctrl && a.keys.just_pressed(k);
    let shift = a.keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let size = player.body.size;
    let just_estimated = build.poll();
    if pressed(KeyCode::F2) {
        if ctx.world.0.shared().is_some() {
            return Err("in a shared world nothing is built by a design yet".into());
        }
        if shift {
            let hit = pointed(&mut ctx.world.0, a, size).ok_or("point at something you built")?;
            let said = keep(&mut ctx.world.0, &who, size, hit, quarter(player.body.yaw))?;
            build.choices = choices(&ctx.world.0);
            return Err(said);
        }
        if build.open {
            (build.open, build.tried) = (false, build.tried.take().filter(|t| t.go));
            return Ok(None);
        }
        if let Some(why) = build.open(&ctx.world.0, &who, quarter(player.body.yaw)) {
            return Err(why);
        }
        if ctx.carry.is_carrying() {
            ctx.cancel_carry(player, false);
        }
        (ctx.sculpt.active, ctx.sculpt.aim, ctx.place.active, ctx.place.aim) = (false, None, false, None);
        return Ok(None);
    }
    // Another mode was begun since.
    if ctx.sculpt.active || ctx.place.active {
        build.open = false;
    }
    if !build.open {
        return build.go_on(&mut ctx.world.0, &who, &player.body, a.time.delta_secs());
    }
    if pressed(KeyCode::Tab) {
        build.next(&ctx.world.0, &who);
        return Ok(None);
    }
    if a.keys.just_pressed(KeyCode::Escape) && (build.tried.take().is_some() || build.held) {
        build.held = false;
        return Ok(None);
    }
    if let Some(Shown::Design(_)) = build.shown {
        if build.tried.is_none() && !build.held {
            build.site = pointed(&mut ctx.world.0, a, size).map(|at| Site::at(at, build.turn));
        }
        if pressed(KeyCode::KeyR) {
            (build.turn, build.tried, build.held) = ((build.turn + 1) % 4, None, false);
        }
        if pressed(KeyCode::KeyO) {
            let near = player.body.feet.map(|c| c as f32);
            let choice = build.choice(&ctx.world.0).ok_or("nothing is chosen")?;
            let site = blueprint::begun_at(&mut ctx.world.0, &who, &choice.designs, &choice.sha256, near)?.ok_or("none of it is built near you: point at where it goes")?;
            (build.turn, build.site, build.held, build.tried) = (site.turn, Some(site), true, None);
            return Ok(None);
        }
    }
    // Give the estimate a frame on screen before Enter can accept it.
    if !just_estimated && a.keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
        return build.enter(&mut ctx.world.0, &who, &player.body);
    }
    if let Some(Shown::Project(id)) = build.shown {
        if pressed(KeyCode::F3) {
            if shift {
                return Ok(Some(Action::CancelProject { project: id }));
            }
            build.go(&ctx.world.0, &who, &player.body, id)?;
            return Ok(None);
        }
        if pressed(KeyCode::F6) {
            return bring(ctx, &who, a, id).map(Some);
        }
        if pressed(KeyCode::F4) {
            return build.step(&mut ctx.world.0, &who, &player.body, id, How::Found);
        }
        // Given up or finished: the next one begun, if there is one.
        if build.going.is_none() && begun(&ctx.world.0, &who).all(|p| p.plan.id != id) {
            build.shown = begun(&ctx.world.0, &who).next().map(|p| Shown::Project(p.plan.id));
            (build.open, build.tried) = (build.shown.is_some(), None);
        }
    }
    build.go_on(&mut ctx.world.0, &who, &player.body, a.time.delta_secs())
}

/// `F6`: what is brought to the project `id`: the thing aimed at, if it is one's own and loose, or as much
/// as it wants yet of what is in the pack.
fn bring(ctx: &EditCtx<'_>, who: &str, a: &Asking<'_>, id: u32) -> Result<Action, String> {
    let w = &ctx.world.0;
    let p = w.project(id).ok_or("it is not being built any more")?;
    if !p.is_real() {
        return Err("what this builds is not made of what is brought: Enter does the next of it".into());
    }
    if let Some((thing, _)) = aimed_element(ctx, a, a.reach * 4.0)
        && w.owner_of(thing) == Some(who)
        && p.components().all(|(_, c)| c != thing)
    {
        return Ok(Action::Supply { project: id, what: Supplied::Thing { id: thing } });
    }
    let pack = w.inventory(who);
    for (material, wants) in [(Material::Wood, p.wants()[0]), (Material::Stone, p.wants()[1])] {
        let kg = pack.get(material).min(wants.div_ceil(1000) as f32);
        if kg > 0.0 {
            return Ok(Action::Supply { project: id, what: Supplied::Pack { material, kg } });
        }
    }
    Err("aim at wood or stone of your own, within reach, or have some of what it wants in your pack".into())
}

/// Where the `+` is on something.
fn pointed(world: &mut World, a: &Asking<'_>, size: f32) -> Option<[f32; 3]> {
    body::look(&mut world.combined(), a.pivot, a.dir, size, size * REACH).ok().flatten().map(|h| h.map(|c| c as f32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
    use plateau_engine::live::{Actor, SculptTarget};
    use plateau_engine::modules::ModuleCheck;
    use plateau_engine::physics::Tool;
    use plateau_engine::revision::GROUND;
    use plateau_engine::{Limits, Material, SIZES};
    use std::path::PathBuf;

    const PERSON: f32 = SIZES[1].1;
    const LANTERN: &str = "elements/modules/lantern.wasm";

    /// `Shift+F2` at a doorstep built by hand; `F2`, `Enter`, `Enter` for another; its first step by
    /// hand, the next found made, the rest by itself while it is not looked at.
    #[test]
    fn what_was_built_by_hand_is_kept_and_built_again_some_by_hand_and_the_rest_by_itself() {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let root = std::env::temp_dir().join(format!("plateau-build-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        for m in [GROUND, LANTERN] {
            std::fs::create_dir_all(root.join(m).parent().unwrap()).unwrap();
            std::fs::copy(repo.join(m), root.join(m)).unwrap();
        }
        let mut save = WorldSave::new("Built", 1, vec![]);
        save.tiles.push(SavedTile { at: [0, 0], module: GROUND.into(), seed: 1 });
        let mut world = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
        let mut body = Body::standing(&mut world.combined(), [32.0, 60.0, 38.0], PERSON).unwrap();
        let mut foot = |x: f64, z: f64| Body::standing(&mut world.combined(), [x, 60.0, z], PERSON).unwrap().feet.map(|c| c as f32);
        let ([x, y, z], there) = (foot(32.0, 32.0), foot(24.0, 32.0));
        let mut asked = |world: &mut World, action: Action| {
            let out = world.apply_settled(Actor { id: "ann", body: &mut body }, action);
            assert!(out.is_done(), "{out:?}");
        };
        let stroke = |of: Option<Material>, [x, y, z]: [f32; 3], half: [f32; 3]| {
            let shape = Shape::Box { half, round: 0.0 };
            let edit = of.map_or_else(|| Edit::carve(shape, [x, y, z], 0.0, None, PERSON), |of| Edit::add(shape, [x, y, z], 0.0, of, PERSON));
            Action::Sculpt { edit, hit: [x, y, z], tool: Tool::All, target: SculptTarget::Terrain { aimed: None } }
        };
        let slab = |[x, y, z]: [f32; 3]| stroke(Some(Material::Stone), [x, y - 0.1, z], [1.0, 0.3, 0.6]);
        asked(&mut world, stroke(None, [x, y, z], [1.0, 0.4, 0.6]));
        asked(&mut world, slab([x, y, z]));
        asked(&mut world, Action::Place { module: LANTERN.into(), pos: [x, y + 0.2, z], yaw: 0.0, rot: None, scale: 0.5, fitted: false, opening: None, seed: None, params: vec![] });

        let mut build = Build::default();
        assert!(build.open(&world, "ann", 0).unwrap().contains("no design in the Gallery yet"));
        assert_eq!(keep(&mut world, "ann", PERSON, [x, y + 0.2, z + 0.6], 0).unwrap(), "kept as ann-1, 3 steps");
        assert!(keep(&mut world, "bea", PERSON, [x, y, z], 0).unwrap_err().contains("something you built"));
        assert_eq!(build.open(&world, "ann", 0), None);
        let lines = build.lines(&world).unwrap();
        assert!(lines.starts_with("BUILD: ann-1 by ann (1 of 1, 3 steps)") && lines.contains("point at where it goes"), "{lines}");
        assert_eq!(build.enter(&mut world, "ann", &Body::of_size(PERSON)), Err("point at where it goes".into()));

        // Shown where it is put, tried there, and begun.
        let me = Body::of_size(PERSON);
        let site = Site::at([there[0], there[1] + 0.2, there[2]], 1);
        (build.turn, build.site) = (1, Some(site));
        build.lay(&world);
        assert_eq!(build.boxes(&world).len(), 3);
        let before = world.to_save();
        let worked_out = |build: &mut Build, world: &World| {
            assert!(build.lines(world).unwrap().contains("being tried on a copy"));
            let began = std::time::Instant::now();
            while !build.poll() {
                assert!(began.elapsed().as_secs() < 120, "no answer");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        assert_eq!(build.enter(&mut world, "ann", &me), Ok(None));
        assert_eq!(build.enter(&mut world, "ann", &me), Err("it is still being tried".into()));
        worked_out(&mut build, &world);
        let lines = build.lines(&world).unwrap();
        assert!(lines.contains("of work") && lines.contains("sets down Post Lantern") && lines.contains("Enter begins it there"), "{lines}");
        assert_eq!(world.to_save(), before);
        let mut take = |build: &mut Build, world: &mut World, action: Action| {
            asked(world, action.clone());
            let said = build.after(world, &action);
            build.lay(world);
            said
        };
        let begin = build.enter(&mut world, "ann", &me).unwrap().unwrap();
        assert!(take(&mut build, &mut world, begin).unwrap().starts_with("it is begun"));
        assert!(build.lines(&world).unwrap().contains("ann-1, 0 of 3 steps done\n  next: dig-1, dig out 2.00 m wide"), "{:?}", build.lines(&world));

        // The hole with one key; what goes in it her own way, looked at; and the lantern without her.
        let step = build.enter(&mut world, "ann", &me).unwrap().unwrap();
        assert_eq!(take(&mut build, &mut world, step).as_deref(), Some("dig-1: done"));
        assert_eq!(build.boxes(&world).len(), 2);
        assert!(build.step(&mut world, "ann", &me, 1, How::Found).unwrap_err().contains("there is nothing instead of stone"));
        assert!(build.tried.is_none(), "it is only looked for");
        // A quarter turned, the slab lies along Z, behind where it was put.
        take(&mut build, &mut world, stroke(Some(Material::Stone), [there[0] - 0.6, there[1] - 0.1, there[2]], [0.62, 0.32, 0.98]));
        let found = build.step(&mut world, "ann", &me, 1, How::Found).unwrap().unwrap();
        assert!(matches!(found, Action::BuildStep { found: true, .. }), "{found:?}");
        assert_eq!(take(&mut build, &mut world, found).as_deref(), Some("put-2: it is there already, and counts"));
        // A lantern placed by hand changes the estimate. F3 cannot approve that change.
        let lantern = world.project(1).unwrap().next_step().unwrap().work.action().unwrap().clone();
        take(&mut build, &mut world, lantern);
        let id = world.placed.last().unwrap().id;
        build.go(&world, "ann", &me, 1).unwrap();
        worked_out(&mut build, &world);
        assert!(build.go_on(&mut world, "ann", &me, 0.1).unwrap_err().contains("plan has changed"));
        assert!(build.going.is_none());
        assert_eq!(build.go_on(&mut world, "ann", &me, 60.0).unwrap(), None);
        let revision = build.enter(&mut world, "ann", &me).unwrap().unwrap();
        take(&mut build, &mut world, revision);
        build.go(&world, "ann", &me, 1).unwrap();
        worked_out(&mut build, &world);
        let delegate = build.go_on(&mut world, "ann", &me, 0.1).unwrap().unwrap();
        take(&mut build, &mut world, delegate);

        // Taken away before the receipt, it needs new approval even though delegated.
        build.open = false;
        take(&mut build, &mut world, Action::Remove { id });
        assert!(build.go_on(&mut world, "ann", &me, 1.0).unwrap_err().contains("estimated again"));
        assert_eq!(build.open(&world, "ann", 0), None);
        worked_out(&mut build, &world);
        assert_eq!(build.go_on(&mut world, "ann", &me, 60.0).unwrap(), None);
        assert!(build.go(&world, "ann", &me, 1).is_err());
        assert!(build.going.is_none() && build.lines(&world).unwrap().contains("Enter agrees"));
        let revision = build.enter(&mut world, "ann", &me).unwrap().unwrap();
        take(&mut build, &mut world, revision);
        build.go(&world, "ann", &me, 1).unwrap();
        build.open = false;
        let mut said = Vec::new();
        for _ in 0..600 {
            if let Some(action) = build.go_on(&mut world, "ann", &me, 0.1).unwrap() {
                said.extend(take(&mut build, &mut world, action));
            }
        }
        assert_eq!(said.last().map(String::as_str), Some("lantern-3: done. It is finished"), "{said:?}");
        assert!(build.going.is_none() && build.lines(&world).is_none() && begun(&world, "ann").next().is_none());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_way_one_looks_is_into_it() {
        // Along -Z, -X, +Z and +X, and nearly so.
        let quarters = [0.1f32, 1.5, -3.1, -1.6, 6.3].map(quarter);
        assert_eq!(quarters, [0, 1, 2, 3, 0]);
        assert_eq!((short("one two three", 7), short("one", 7)), ("one two...".into(), "one".into()));
    }
}

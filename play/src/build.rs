//! Building by a design (`F2`; ISLAND_PLAN.md, I4): one of the Gallery's blueprints shown where one
//! points, tried there on a copy of the world, begun, and built by hand, by itself, or some of each.
//!
//! - **`F2`** opens it, first at what one is building already, and leaves it. **`Tab`**: the next of
//!   what one builds, what one asked for, something new, what there is in the Gallery, and what one
//!   built. A design is seen see-through where it is to stand (`ghost`), its steps listed beside it;
//!   **`Up`** and **`Down`** choose one of those, which is seen by its box.
//! - **`/`** and words, then **`Enter`**, say what one wants: something new, where one points; or what is
//!   to be otherwise in what is shown, or in the step chosen. It is drawn up beside the window
//!   (`drawing`), first only roughly. **`Enter`** agrees to that, and it is drawn up exactly.
//! - Before it is begun, **`R`** turns it a quarter, and **`O`** puts it where one has built some of it by
//!   hand. **`Delete`** leaves the step chosen out, or in again. **`Enter`** tries it there: what it
//!   takes, what it gives, and why it cannot be; and once more, if it can, begins it. **`Esc`** puts it
//!   elsewhere.
//! - Begun, a box shows what comes next. **`Enter`** does that with one's own hands. **`F4`** looks
//!   whether one has made it already, one's own way. **`F3`** has all that is left done, one step
//!   after another, each as long as it takes, wherever one goes meanwhile; and stops it again.
//!   **`Shift+F3`** gives it up: what is built stays.
//! - Built, finished or not, **`Delete`** twice takes it down from the step chosen on, and
//!   **`Shift+Delete`** all of it. `/` and `Enter` alone have it looked at as it stands and mended; what
//!   comes of that, **`Enter`** makes of it, building only what differs.
//! - **`Shift+F2`** keeps what one built, all that hangs together with what one points at, as a design
//!   of one's own: it is set down by the ground under its middle, and the way one looks is into it.
//!   What is kept already is not kept twice.
//!
//! In a shared world it is all the same: tried on a copy of that world, by its rules, from the modules its
//! server has (`workshop`). What is asked of the server is guessed at once; the next is asked once that is
//! answered, and if the server refuses, what goes on by itself stops.
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bevy::input::keyboard::Key;
use bevy::prelude::*;
use plateau_engine::asked::{Asked, BLUEPRINT, FOLDER, ROUGH, asked_by};
use plateau_engine::blueprint::{self, Blueprint, Builder, Changed, Designs, Does, Estimate, How, Laid, Site};
use plateau_engine::body::{self, Body};
use plateau_engine::compose::{PlacementTransform, euler_quat};
use plateau_engine::gallery::{Gallery, Kind, Query};
use plateau_engine::live::projects::{self, Project, Then};
use plateau_engine::live::{Action, World};

use crate::bounds::{Boxed, Tint};
use crate::drawing::Drawing;
use crate::ghost::{Seen, Set, Showing};
use crate::shared::Held;
use crate::workshop;
use crate::{Asking, EditCtx, Player};

/// How far off one may point at where a design goes, in one's own heights.
const REACH: f32 = 14.0;
/// The most of what it comes to, and of what is wrong with it, told at once.
const MOST_TOLD: usize = 5;
/// The most steps listed at once.
const LISTED: usize = 9;
/// The most letters said of a design at once.
const MOST_SAID: usize = 600;

/// A design there is to build.
struct Choice {
    sha256: String,
    name: String,
    by: String,
    does: String,
    designs: Designs,
}

/// Something one asked for, and what there is of it: the rough design, until one agreed to it, and then
/// the exact one, once it can be built.
struct Wish {
    name: String,
    asked: Asked,
    choice: Option<Choice>,
}

/// What is shown: something new to ask for, what one asked for, a design to begin, or one being built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    New,
    Wish(usize),
    Design(usize),
    Project(u32),
}

/// What a design came to where it was tried, or what is left of a project.
struct Worked {
    /// The design, if it is to be begun: it may be another than was shown, without some of its steps.
    design: Option<(String, Designs)>,
    estimate: Estimate,
    /// What a building there is made into it by.
    change: Option<Changed>,
}

type Answer = Result<Worked, String>;

/// A design tried at a site, or what is left of a project tried again.
struct Tried {
    site: Site,
    project: Option<u32>,
    /// It is to go on by itself once it is known what is left (`F3`).
    go: bool,
    coming: Mutex<Receiver<Answer>>,
    answer: Option<Answer>,
}

/// What is being drawn up is for.
enum For {
    Wish(String),
    Project(u32),
}

/// What is asked to be tried.
enum Trying {
    /// The design without some of its steps.
    Design { sha256: String, designs: Designs, out: Vec<String> },
    /// What is left of a project.
    Left { id: u32, sha256: String, designs: Designs },
    /// What a project built made into another design.
    Change { id: u32, was: Designs, sha256: String, designs: Designs },
}

#[derive(Resource, Default)]
pub struct Build {
    open: bool,
    choices: Vec<Choice>,
    wishes: Vec<Wish>,
    shown: Option<Shown>,
    turn: u8,
    site: Option<Site>,
    /// Whether it stays at `site` wherever one points (`O`).
    held: bool,
    tried: Option<Tried>,
    /// The steps of what is shown, where they lie.
    laid: Option<(String, Site, Vec<Laid>)>,
    /// The step chosen, and the steps left out, of what is shown.
    chosen: Option<usize>,
    out: Vec<String>,
    /// What is shown without those, if there are any.
    pared: Option<(String, Designs)>,
    /// How it would look.
    seen: Option<Seen>,
    /// What is being said of it, and what was said and is still to be asked.
    typing: Option<String>,
    words: Option<String>,
    drawing: Option<(Drawing, For)>,
    /// What `Delete` was asked once, and takes down when it is asked again: from which step on.
    sure: Option<(u32, Option<usize>)>,
    /// What is being built by itself, and how many seconds until the next of it is done.
    going: Option<(u32, f32)>,
    /// Why what is being built by itself waits, if it does: its builder is another size meanwhile.
    waits: Option<String>,
    /// Whether the world is a server's.
    away: bool,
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

/// What `who` asked for in this world, as it is now.
fn wishes(world: &World, who: &str) -> Vec<Wish> {
    asked_by(&world.root, &world.area_name, who).into_iter().map(|(name, asked)| {
        let file = world.root.join(FOLDER).join(&name).join(if asked.rough { ROUGH } else { BLUEPRINT });
        let choice = std::fs::read(file).ok().and_then(|bytes| {
            // As the Gallery will keep it, whoever wrote the file.
            let text = Blueprint::parse(&bytes).ok()?.to_json();
            let (sha256, designs) = Designs::of(&world.root, text.as_bytes()).ok()?;
            let d = designs.get(&sha256)?;
            Some(Choice { name: d.name.clone(), by: who.into(), does: d.does.clone(), sha256, designs })
        });
        Wish { name, asked, choice }
    }).collect()
}

/// What `who` has begun and not finished.
fn begun<'a>(world: &'a World, who: &'a str) -> impl Iterator<Item = &'a Project> {
    world.projects().filter(move |p| p.owner == who && p.next_step().is_some())
}

/// Where the project stands.
fn site_of(p: &Project) -> Site {
    Site { origin: p.plan.origin, turn: p.plan.turn }
}

/// Whether the step `name` is one of the design's own called `of`, or one of a design that builds.
fn is_of(name: &str, of: &str) -> bool {
    name.strip_prefix(of).is_some_and(|rest| rest.is_empty() || rest.starts_with('.'))
}

fn seconds(ticks: u32) -> f32 {
    ticks as f32 / 60.0
}

impl Build {
    /// `F2`: what one is building comes first, then what one asked for, then the designs there are,
    /// turned as one looks: into them.
    fn open(&mut self, world: &World, who: &str, turn: u8) {
        self.look_up(world, who);
        (self.turn, self.site) = (turn, None);
        // F2 may have been closed while a delegated step stopped. Keep its
        // estimate attached to that project until the owner reviews it.
        let tried = self.tried.take().filter(|t| begun(world, who).any(|p| Some(p.plan.id) == t.project));
        let first = tried.as_ref().and_then(|t| t.project).map(Shown::Project).or_else(|| self.ring(world, who).first().copied());
        // Something new is asked for once there is nothing to be shown.
        self.show(first.unwrap_or(if self.choices.is_empty() { Shown::New } else { Shown::Design(0) }));
        self.tried = tried;
        self.open = true;
    }

    fn look_up(&mut self, world: &World, who: &str) {
        (self.choices, self.wishes) = (choices(world), wishes(world, who));
    }

    fn show(&mut self, shown: Shown) {
        (self.shown, self.tried, self.held, self.chosen, self.pared, self.sure, self.typing) = (Some(shown), None, false, None, None, None, None);
        self.out.clear();
    }

    /// What is gone through first: what one builds, and what one asked for and has not built.
    fn ring(&self, world: &World, who: &str) -> Vec<Shown> {
        let built = |w: &Wish| !w.asked.rough && world.projects().any(|p| site_of(p) == w.asked.site());
        let asked = self.wishes.iter().enumerate().filter(|(_, w)| !built(w)).map(|(i, _)| Shown::Wish(i));
        begun(world, who).map(|p| Shown::Project(p.plan.id)).chain(asked).collect()
    }

    /// `Tab`.
    fn next(&mut self, world: &World, who: &str) {
        let mut all = self.ring(world, who);
        all.push(Shown::New);
        all.extend((0..self.choices.len()).map(Shown::Design));
        all.extend(world.projects().filter(|p| p.owner == who && p.next_step().is_none()).map(|p| Shown::Project(p.plan.id)));
        let at = self.shown.and_then(|s| all.iter().position(|&a| a == s)).map_or(0, |i| (i + 1) % all.len());
        self.show(all[at]);
    }

    fn choice(&self, world: &World) -> Option<&Choice> {
        match self.shown? {
            Shown::New => None,
            Shown::Wish(i) => self.wishes.get(i)?.choice.as_ref(),
            Shown::Design(i) => self.choices.get(i),
            Shown::Project(id) => self.choice_of(world, id).ok(),
        }
    }

    /// The design of the project `id`.
    fn choice_of(&self, world: &World, id: u32) -> Result<&Choice, String> {
        let sha256 = &world.project(id).ok_or("it is not being built any more")?.plan.blueprint;
        self.choices.iter().find(|c| c.sha256 == *sha256).ok_or_else(|| format!("its design {} is not in this Gallery", &sha256[..sha256.len().min(12)]))
    }

    /// What was made of the design of the project `id` when what it built was looked at, if it is
    /// another now.
    fn better(&self, world: &World, id: u32) -> Option<&Choice> {
        let of = &world.project(id)?.plan.blueprint;
        let mended = self.wishes.iter().filter(|w| w.asked.mends.as_ref() == Some(of));
        mended.filter_map(|w| w.choice.as_ref()).find(|c| c.sha256 != *of)
    }

    /// Where what is shown stands or is to stand.
    fn where_shown(&self, world: &World) -> Option<Site> {
        match self.shown? {
            Shown::Project(id) => world.project(id).map(site_of),
            Shown::Wish(i) => self.wishes.get(i).map(|w| w.asked.site()),
            Shown::New | Shown::Design(_) => self.tried.as_ref().map(|t| t.site).or(self.site),
        }
    }

    /// Whether what is shown is a rough design, to be agreed to.
    fn is_rough(&self) -> bool {
        matches!(self.shown, Some(Shown::Wish(i)) if self.wishes.get(i).is_some_and(|w| w.asked.rough))
    }

    /// Works out beside the window what `what` comes to at `site`.
    fn work_out(&mut self, world: &World, who: &str, body: &Body, site: Site, what: Trying, go: bool) {
        let (send, coming) = channel();
        let (root, save, who, body) = (world.root.clone(), world.to_save(), who.to_string(), body.clone());
        let lacks = match &what {
            Trying::Design { sha256, designs, out } if self.away => {
                let left = designs.without(sha256, out, &[]).ok().filter(|_| !out.is_empty());
                let (sha256, designs) = left.as_ref().map_or((sha256, designs), |(sha256, designs)| (sha256, designs));
                workshop::lacks(world, designs, sha256)
            }
            Trying::Left { sha256, designs, .. } | Trying::Change { sha256, designs, .. } if self.away => workshop::lacks(world, designs, sha256),
            _ => None,
        };
        let project = match &what {
            Trying::Design { .. } => None,
            Trying::Left { id, .. } | Trying::Change { id, .. } => Some(*id),
        };
        std::thread::spawn(move || {
            if let Some(why) = lacks {
                let _ = send.send(Err(why));
                return;
            }
            let by = Builder { root: &root, who: &who, body: &body };
            let looks = &mut |_: &mut World| {};
            let answer = match what {
                Trying::Design { sha256, designs, out } => blueprint::estimate_without(save, &by, &designs, &sha256, &out, site, looks)
                    .map(|(sha256, designs, estimate)| Worked { design: Some((sha256, designs)), estimate, change: None }),
                Trying::Left { id, sha256, designs } => blueprint::estimate(save, &by, &designs, &sha256, site, Some(id), looks)
                    .map(|estimate| Worked { design: None, estimate, change: None }),
                Trying::Change { id, was, sha256, designs } => blueprint::change(save, &by, &was, &designs, &sha256, id, looks)
                    .map(|c| Worked { design: Some((sha256, designs)), estimate: c.estimate.clone(), change: Some(c) }),
            };
            // No one listens once it is put elsewhere.
            let _ = send.send(answer);
        });
        self.tried = Some(Tried { site, project, go, coming: Mutex::new(coming), answer: None });
    }

    /// Works out what is left of the project `id`.
    fn left_of(&mut self, world: &World, who: &str, body: &Body, id: u32, go: bool) -> Result<(), String> {
        let c = self.choice_of(world, id)?;
        let what = Trying::Left { id, sha256: c.sha256.clone(), designs: c.designs.clone() };
        let site = world.project(id).map(site_of).ok_or("it is not being built any more")?;
        self.work_out(world, who, body, site, what, go);
        Ok(())
    }

    /// Takes what was worked out, once it is there. Whether it came just now.
    fn poll(&mut self) -> bool {
        if let Some(seen) = &mut self.seen {
            seen.poll();
        }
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
    fn agreed(&self) -> Option<&Worked> {
        let tried = self.tried.as_ref()?;
        tried.answer.as_ref()?.as_ref().ok().filter(|w| w.estimate.trouble.is_empty())
    }

    /// The design that was tried, in the Gallery, from where it is gone on with once it is begun; and what
    /// begins it, or makes what one built before into it.
    fn begin(&self, world: &World, who: &str, worked: &Worked) -> Result<Action, String> {
        let gallery = Gallery::at(&world.root);
        if let Some((sha256, designs)) = worked.design.as_ref().filter(|(sha256, _)| !gallery.has(sha256)) {
            let text = designs.get(sha256).ok_or("no such design")?.to_json();
            let from = match self.shown {
                Some(Shown::Project(id)) => world.project(id).map(|p| p.plan.blueprint.clone()),
                _ => self.choice(world).map(|c| c.sha256.clone()).filter(|sha| sha != sha256),
            };
            gallery.add_design(&text, who, None, from.filter(|sha| gallery.has(sha)).as_deref())?;
        }
        Ok(match &worked.change {
            // What was done without its owner is, once more.
            Some(c) => {
                let was = world.project(c.plan.id).map(|p| p.plan.clone()).ok_or("it is not being built any more")?;
                c.asked(|name| was.steps.iter().any(|s| s.name == name && s.delegated))
            }
            None => Action::StartProject { plan: worked.estimate.approved(|_| false).into() },
        })
    }

    /// `Enter`: what is asked of the world now, if anything is. `Err`: why nothing is.
    fn enter(&mut self, world: &mut World, who: &str, body: &Body) -> Result<Option<Action>, String> {
        if self.tried.as_ref().is_some_and(|t| t.answer.is_none()) {
            return Err("it is still being tried".into());
        }
        let shown = self.shown.ok_or("nothing is chosen")?;
        if let Some(worked) = self.agreed() {
            return match shown {
                // The site has changed, and what is left is agreed to as it is now.
                Shown::Project(id) if worked.change.is_none() => {
                    let was = &world.project(id).ok_or("it is not being built any more")?.plan;
                    let plan = worked.estimate.approved(|name| was.steps.iter().any(|s| s.name == name && s.delegated));
                    Ok(Some(Action::ReviseProject { plan: plan.into() }))
                }
                _ => self.begin(world, who, worked).map(Some),
            };
        }
        match shown {
            Shown::New => Err("say what is wanted there: / and words".into()),
            Shown::Wish(i) => {
                let w = self.wishes.get(i).ok_or("nothing is chosen")?;
                let Some(c) = w.choice.as_ref().filter(|_| !w.asked.rough) else {
                    let args = [vec!["--on".to_string(), w.name.clone()], if w.choice.is_some() { vec!["--approve".into()] } else { vec![] }].concat();
                    let (what, name) = (w.asked.words.clone(), w.name.clone());
                    self.draw_up(world, &what, args, For::Wish(name), false)?;
                    return Ok(None);
                };
                let what = Trying::Design { sha256: c.sha256.clone(), designs: c.designs.clone(), out: self.out.clone() };
                self.work_out(world, who, body, w.asked.site(), what, false);
                Ok(None)
            }
            Shown::Design(_) => {
                let site = self.site.ok_or("point at where it goes")?;
                let c = self.choice(world).ok_or("nothing is chosen")?;
                let what = Trying::Design { sha256: c.sha256.clone(), designs: c.designs.clone(), out: self.out.clone() };
                self.work_out(world, who, body, site, what, false);
                Ok(None)
            }
            Shown::Project(_) if self.tried.is_some() => Err("the estimate could not be approved. Press Esc to dismiss it".into()),
            Shown::Project(id) => {
                let p = world.project(id).ok_or("it is not being built any more")?;
                if let Some(to) = self.better(world, id) {
                    let what = Trying::Change { id, was: self.choice_of(world, id)?.designs.clone(), sha256: to.sha256.clone(), designs: to.designs.clone() };
                    self.work_out(world, who, body, site_of(p), what, false);
                    return Ok(None);
                }
                if p.next_step().is_none() {
                    return Err("it is finished: / and Enter have it looked at and mended".into());
                }
                self.step(world, who, body, id, How::ByHand)
            }
        }
    }

    /// The next step of the project `id`, done as `how` says. If it is no longer what was agreed to,
    /// what is left is worked out again.
    fn step(&mut self, world: &mut World, who: &str, body: &Body, id: u32, how: How) -> Result<Option<Action>, String> {
        if let Some(why) = world.project_waits(id, body.size) {
            return Err(why);
        }
        let root = world.root.clone();
        let designs = &self.choice_of(world, id)?.designs;
        match blueprint::next(world, &root, designs, id, how) {
            Ok(action) => Ok(Some(action)),
            Err(why) if how == How::Found => Err(why),
            Err(why) => {
                // A failed delegated step ends the run. Only the owner can
                // accept a replacement operation, even with the panel closed.
                self.going = None;
                self.show(Shown::Project(id));
                self.left_of(world, who, body, id, false)?;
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
        if let Some(why) = world.project_waits(id, body.size) {
            return Err(why);
        }
        let p = world.project(id).ok_or("it is not being built any more")?;
        if p.next_step().is_none() {
            return Err("it is finished".into());
        }
        if p.plan.steps[p.completed()..].iter().all(|s| s.delegated) {
            self.going = p.next_step().map(|s| (id, seconds(s.cost.ticks)));
            return Ok(());
        }
        // Its owner is to do some of it: what is left is agreed to be done without them first.
        self.left_of(world, who, body, id, true)
    }

    /// `go_on`, once a server has answered all that was asked of it before.
    fn goes_on(&mut self, world: &mut Held, who: &str, body: &Body, dt: f32) -> Result<Option<Action>, String> {
        if world.awaits() { Ok(None) } else { self.go_on(world, who, body, dt) }
    }

    /// What goes on by itself, `dt` later: what is asked of the world for it now, if anything. While
    /// its builder is another size than it was planned for it waits (said once), and goes on after.
    fn go_on(&mut self, world: &mut World, who: &str, body: &Body, dt: f32) -> Result<Option<Action>, String> {
        let on = self.going.map(|(id, _)| id).or_else(|| self.tried.as_ref().filter(|t| t.go)?.project);
        let waited = std::mem::replace(&mut self.waits, on.and_then(|id| world.project_waits(id, body.size)));
        if let Some(why) = &self.waits {
            return if waited.is_some() { Ok(None) } else { Err(format!("the building waits: {why}")) };
        }
        // F3 authorizes changing who works, but never a different operation or price.
        if let Some(id) = self.tried.as_ref().filter(|t| t.go).and_then(|t| t.project)
            && let Some(e) = self.agreed().map(|w| &w.estimate)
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
        *left -= dt;
        if *left > 0.0 {
            return Ok(None);
        }
        let id = *id;
        self.step(world, who, body, id, How::Delegated).inspect_err(|_| self.going = None)
    }

    /// What the server refused of what was asked for a building: what goes on by itself stops. Begun by two
    /// at once, both had the same number for it: whoever came second asks again with another.
    fn refused(&mut self, world: &mut Held, who: &str) -> Option<Action> {
        let mut again = None;
        for (action, why) in world.shared_mut()?.take_refused() {
            self.going = None;
            if let Action::StartProject { plan } = action {
                let id = world.next_project_id();
                if why == projects::ID_IN_USE && id != plan.id {
                    again = Some(Action::StartProject { plan: projects::Plan { id, ..(*plan).clone() }.into() });
                }
            }
        }
        // What is shown may not have been begun, or be another's by that number.
        if let Some(Shown::Project(id)) = self.shown
            && world.project(id).is_none_or(|p| p.owner != who)
            && !world.awaits()
        {
            self.look_up(world, who);
            let first = self.ring(world, who).first().copied().unwrap_or(Shown::New);
            self.show(first);
        }
        again
    }

    /// Whatever was made in a server's world is one's own, and found alone too.
    fn bring_back(&self, world: &World, player: &mut Player) {
        if self.away && let Err(e) = workshop::bring_back(&world.root) {
            player.say(format!("what was made stays in {}: {e}", world.root.display()));
        }
    }

    /// Once `action` was done: what is shown, and what goes on, after it. What to say.
    fn after(&mut self, world: &mut World, who: &str, action: &Action) -> Option<String> {
        self.sure = None;
        match action {
            Action::StartProject { plan } => {
                self.look_up(world, who);
                self.show(Shown::Project(plan.id));
                Some("it is begun: Enter does the next of it, F3 has all of it done".into())
            }
            Action::TakeDown { project, then, .. } => {
                self.going = self.going.filter(|(id, _)| id != project);
                (self.tried, self.chosen) = (None, None);
                self.look_up(world, who);
                matches!(then, Then::Into(_)).then(|| "it goes on with what is new: Enter does the next of it, F3 has all of it done".into())
            }
            Action::ReviseProject { .. } => {
                self.tried = None;
                None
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

    /// Where what is shown lies, kept up with where it is put; and how it would look, unless it is being
    /// built: then it is seen by what is there.
    fn lay(&mut self, world: &World) {
        let site = self.where_shown(world);
        let Some((choice, site)) = site.filter(|_| self.open).and_then(|site| Some((self.choice(world)?, site))) else {
            (self.laid, self.seen) = (None, None);
            return;
        };
        let (sha256, designs) = self.pared.as_ref().map_or((&choice.sha256, &choice.designs), |(sha256, designs)| (sha256, designs));
        let is = |s: &Seen| s.sha256 == *sha256 && s.turn == site.turn;
        let seen = match self.shown {
            Some(Shown::Project(_)) => Some(None),
            _ if self.seen.as_ref().is_some_and(is) => None,
            _ => Some(Some(Seen::of(designs, sha256, site.turn))),
        };
        let laid = if self.laid.as_ref().is_some_and(|(sha256, at, _)| *sha256 == choice.sha256 && *at == site) {
            None
        } else {
            let mut laid = choice.designs.laid(&choice.sha256, site).unwrap_or_default();
            // What a building was made into has what was left of it first.
            if let Some(Shown::Project(id)) = self.shown
                && let Some(p) = world.project(id)
            {
                laid.sort_by_key(|l| p.plan.steps.iter().position(|s| s.name == l.name));
            }
            Some((choice.sha256.clone(), site, laid))
        };
        if let Some(seen) = seen {
            self.seen = seen;
        }
        self.laid = laid.or(self.laid.take());
    }

    /// The steps of `c`, which is shown, each its name and what it does, in the order they lie in.
    fn steps_shown(&self, c: &Choice) -> Vec<(String, String)> {
        let mut steps = steps_of(c);
        if let Some((_, _, laid)) = self.laid.as_ref().filter(|(sha256, ..)| *sha256 == c.sha256) {
            steps.sort_by_key(|(name, _)| laid.iter().position(|l| l.name == *name));
        }
        steps
    }

    /// Whether the step `name` is left out.
    fn is_out(&self, name: &str) -> bool {
        self.out.iter().any(|of| is_of(name, of))
    }

    /// Whether the step `name` was there already where it was tried.
    fn is_there(&self, name: &str) -> bool {
        let steps = self.tried.as_ref().and_then(|t| t.answer.as_ref()?.as_ref().ok()).map(|w| &w.estimate.steps);
        steps.is_some_and(|s| s.iter().any(|s| s.name == name && s.there))
    }

    /// The boxes about what is shown: of what is begun, what is left, the next step plainest; of a design
    /// that is seen as it would look, only the step chosen.
    pub fn boxes(&self, world: &World) -> Vec<Boxed> {
        let Some((_, _, laid)) = self.laid.as_ref().filter(|_| self.open) else { return Vec::new() };
        let done = match self.shown {
            Some(Shown::Project(id)) => world.project(id).map(Project::completed),
            _ => None,
        };
        let looks = self.seen.as_ref().is_some_and(|s| s.ghost.is_some());
        let plain = self.chosen.or(done);
        let wanted = |i: usize, l: &Laid| self.chosen == Some(i) || !looks && i >= done.unwrap_or(0) && l.does != Does::Look && !self.is_there(&l.name) && !self.is_out(&l.name);
        laid.iter().enumerate().filter(|(i, l)| wanted(*i, l)).map(|(i, l)| {
            let [lo, hi] = l.bounds;
            let middle = [0, 1, 2].map(|k| 0.5 * (f64::from(lo[k]) + f64::from(hi[k])));
            let half = Vec3::from_array([0, 1, 2].map(|k| 0.5 * (hi[k] - lo[k])));
            let color = match l.does {
                Does::Dig | Does::Take => [0.98, 0.50, 0.30],
                Does::Put => [0.62, 0.84, 0.98],
                Does::Set | Does::Look => [0.60, 0.92, 0.72],
            };
            (middle, half, Tint { color, fill: if plain == Some(i) { 0.22 } else { 0.03 } })
        }).collect()
    }

    /// The design to be seen as it would look, where it is to stand.
    pub fn seen(&self) -> Option<Showing<'_>> {
        let (seen, (_, site, _)) = (self.seen.as_ref().filter(|_| self.open)?, self.laid.as_ref()?);
        let ghost = seen.ghost.as_ref()?;
        let mut set: Vec<Set> = ghost.set.iter().map(|s| Set { module: s.module.clone(), params: s.params.clone(), at: s.at }).collect();
        // What is fitted is measured where it was tried.
        let worked = self.tried.as_ref().and_then(|t| t.answer.as_ref()?.as_ref().ok());
        set.extend(worked.into_iter().flat_map(|w| &w.estimate.steps).filter_map(|s| match s.action.as_ref()? {
            Action::Place { module, pos, yaw, rot, scale, params, fitted: true, .. } => {
                let from = [0, 1, 2].map(|k| (f64::from(pos[k]) - f64::from(site.origin[k]) / 1000.0) as f32);
                Some(Set { module: module.clone(), params: params.clone(), at: PlacementTransform::with_rot(from, rot.unwrap_or_else(|| euler_quat(*yaw, 0.0, 0.0)), *scale) })
            }
            _ => None,
        }));
        Some(Showing { sha256: &seen.sha256, turn: seen.turn, site: *site, ghost, set })
    }

    /// What is to be set down next, and how it will stand.
    pub fn ghost<'a>(&self, world: &'a World) -> Option<(&'a str, &'a [f32], PlacementTransform)> {
        let Some(Shown::Project(id)) = self.shown.filter(|_| self.open) else { return None };
        let Action::Place { module, pos, yaw, rot, scale, params, .. } = world.project(id)?.next_step()?.work.action()? else { return None };
        Some((module, params, PlacementTransform::with_rot(*pos, rot.unwrap_or_else(|| euler_quat(*yaw, 0.0, 0.0)), *scale)))
    }

    /// What is shown, for the corner of the window.
    pub fn lines(&self, world: &World) -> Option<String> {
        let drawing = self.drawing.as_ref().map(|(d, _)| d.told());
        let mut out = match (self.shown.filter(|_| self.open), self.going) {
            (Some(Shown::New), _) => {
                let at = if self.site.is_some() { "" } else { "point at where it goes; " };
                format!("BUILD: something new, where you point\n  ({at}/ and words say what you want there, Tab the next, F2 leaves)")
            }
            (Some(Shown::Wish(i)), _) => self.told_of_wish(self.wishes.get(i)?),
            (Some(Shown::Design(i)), _) => {
                let c = self.choices.get(i)?;
                let mut s = format!("BUILD: {} by {} ({} of {}, {} steps)\n  {}{}", c.name, c.by, i + 1, self.choices.len(), steps_of(c).len(), short(&c.does, 150), self.listed(c, 0));
                if self.tried.is_none() {
                    s += if self.site.is_some() { "\n  (Enter tries it there, " } else { "\n  (point at where it goes; " };
                    s += "R turns it, O puts it where you have built some of it, Up/Down choose a step, Delete leaves it out, / says what is to be otherwise, Tab the next, F2 leaves)";
                }
                s
            }
            (Some(Shown::Project(id)), _) => self.told(world, id)?,
            // It goes on while one is about something else.
            (None, Some((id, _))) => self.told(world, id)?,
            (None, None) => return drawing.map(|d| format!("BUILD: {d}")),
        };
        if let Some(Ok(w)) = self.tried.as_ref().and_then(|t| t.answer.as_ref()) {
            let first = w.change.iter().flat_map(|c| c.down_told().into_iter().chain(c.stays.clone()));
            out += &first.map(|l| format!("\n  {l}")).collect::<String>();
        }
        if let Some(tried) = self.tried.as_ref() {
            match &tried.answer {
                None => out += "\n  being tried on a copy of the world... (Esc leaves it)",
                Some(Err(why)) => out += &format!("\n  it cannot be tried: {why}\n  (Esc leaves it)"),
                Some(Ok(w)) => {
                    let e = &w.estimate;
                    for l in bill(e).into_iter().chain(e.trouble.iter().take(MOST_TOLD).map(|t| format!("CANNOT: {t}"))) {
                        out += &format!("\n  {l}");
                    }
                    if e.trouble.len() > MOST_TOLD {
                        out += &format!("\n  and {} more", e.trouble.len() - MOST_TOLD);
                    }
                    out += match (e.trouble.is_empty(), tried.project, w.change.is_some()) {
                        (true, None, _) => "\n  (Enter begins it there, Esc puts it elsewhere)",
                        (true, _, true) => "\n  (Enter takes that down and begins what is new, Esc leaves it as it is)",
                        (true, ..) => "\n  (that is what is left of it as the place is now: Enter agrees to it, Esc leaves it)",
                        (false, ..) => "\n  (Esc leaves it)",
                    };
                }
            }
        }
        if let Some(line) = &self.typing {
            out += &format!("\n  say {}: {}_\n  (Enter asks Claude, on your own subscription; Esc does not)", self.said_of(), crate::beside::plain(line));
        }
        if let Some(d) = drawing {
            out += &format!("\n  {d}");
        }
        Some(out)
    }

    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    /// A key pressed while it is open: whether it was one of the words said (`/`, words, `Enter`).
    pub fn press(&mut self, key: &Key, text: Option<&str>, again: bool) -> bool {
        match (&mut self.typing, key) {
            (None, Key::Character(c)) if self.open && c == "/" => self.typing = Some(String::new()),
            (None, _) => return false,
            (Some(_), Key::Enter) if !again => self.words = self.typing.take(),
            (Some(_), Key::Escape) => self.typing = None,
            (Some(line), Key::Backspace) => drop(line.pop()),
            (Some(line), _) => {
                let room = MOST_SAID.saturating_sub(line.chars().count());
                line.extend(text.unwrap_or_default().chars().filter(|c| !c.is_control()).take(room));
            }
        }
        true
    }

    /// What was said is asked for: a design of it, or what is shown made otherwise.
    fn say(&mut self, world: &World, who: &str, body: &Body, words: &str) -> Result<(), String> {
        let words = words.trim().trim_start_matches('-').trim();
        let shown = self.shown.ok_or("nothing is chosen")?;
        let looked_at = matches!(shown, Shown::Project(_));
        if words.is_empty() && !looked_at {
            return Err("nothing was said".into());
        }
        let step = self.chosen.and_then(|i| self.laid.as_ref()?.2.get(i)).map(|l| l.name.clone());
        let out = if self.out.is_empty() { String::new() } else { format!(" Leave out {}.", self.out.join(", ")) };
        let about = step.filter(|_| !words.is_empty()).map_or_else(String::new, |s| format!("About the step \"{s}\": "));
        let full = format!("{about}{words}{out}");
        let at = |site: Site| {
            let [x, y, z] = site.origin.map(|c| f64::from(c) / 1000.0);
            vec!["--at".to_string(), format!("{x},{y},{z}"), "--turn".into(), site.turn.to_string(), "--player".into(), who.into(), "--size".into(), body.size.to_string()]
        };
        let new = |site: Site, more: &[String]| {
            let name = free(world, words);
            (For::Wish(name.clone()), [vec![full.clone()], at(site), vec!["--name".into(), name, "--new".into()], more.to_vec()].concat(), true)
        };
        let (of, args, save) = match shown {
            Shown::New => new(self.site.ok_or("point at where it goes")?, &[]),
            Shown::Design(i) => {
                let c = self.choices.get(i).ok_or("nothing is chosen")?;
                new(self.where_shown(world).ok_or("point at where it goes")?, &["--from".into(), c.sha256.clone()])
            }
            Shown::Wish(i) => {
                let name = self.wishes.get(i).ok_or("nothing is chosen")?.name.clone();
                (For::Wish(name.clone()), vec![full, "--on".into(), name], false)
            }
            Shown::Project(id) => {
                let words = if words.is_empty() { vec![] } else { vec![full] };
                (For::Project(id), [words, vec!["--project".into(), id.to_string()]].concat(), true)
            }
        };
        let what = if words.is_empty() { "what you built, looked at".to_string() } else { short(words, 60) };
        self.draw_up(world, &what, args, of, save)
    }

    /// Has it drawn up, beside the window.
    fn draw_up(&mut self, world: &World, what: &str, args: Vec<String>, of: For, save: bool) -> Result<(), String> {
        if self.drawing.is_some() {
            return Err("one thing is drawn up at a time: wait for that".into());
        }
        self.drawing = Some((Drawing::begin(&world.root, &short(what, 60), args, save.then(|| world.to_save()))?, of));
        Ok(())
    }

    /// Whether what is drawn up is over, `dt` later: what to say.
    fn drawn_up(&mut self, world: &World, who: &str, dt: f32) -> Option<String> {
        let (drawing, _) = self.drawing.as_mut()?;
        let over = drawing.poll(dt)?;
        let (_, of) = self.drawing.take()?;
        Some(self.came(world, who, &of, over))
    }

    /// What came of what was drawn up is shown, if nothing else is being looked at.
    fn came(&mut self, world: &World, who: &str, of: &For, over: Result<(), String>) -> String {
        // What is shown is found again among what there is now.
        let was = match self.shown {
            Some(Shown::Wish(i)) => self.wishes.get(i).map(|w| w.name.clone()),
            _ => None,
        };
        self.look_up(world, who);
        let at = |all: &[Wish], name: &str| all.iter().position(|w| w.name == name).map(Shown::Wish);
        if let Some(name) = &was {
            self.shown = at(&self.wishes, name).or(Some(Shown::New));
        }
        if let Err(why) = over {
            return format!("it was not drawn up: {why}");
        }
        let (now, said) = match of {
            For::Project(id) => (Some(Shown::Project(*id)), if self.better(world, *id).is_some() { "what you built was looked at, and there is a better version of it: Enter says what that takes" } else { "what you built was looked at, and is left as it is" }),
            For::Wish(name) => {
                let now = at(&self.wishes, name);
                let rough = matches!(now, Some(Shown::Wish(i)) if self.wishes[i].asked.rough);
                (now, if rough { "a rough design is there: see it, and agree to it with Enter, or say with / what is to be otherwise" } else { "it is drawn up, and can be built there: Enter tries it" })
            }
        };
        if let Some(now) = now.filter(|_| self.open && self.tried.is_none() && self.typing.is_none()) {
            self.show(now);
        }
        if self.open { said.into() } else { format!("{said} (F2)") }
    }

    /// `Up` and `Down`: another step is chosen.
    fn choose(&mut self, world: &World, down: bool) {
        let Some(n) = self.choice(world).map(|c| steps_of(c).len()).filter(|&n| n > 0) else { return };
        let done = match self.shown {
            Some(Shown::Project(id)) => world.project(id).map_or(0, Project::completed).min(n - 1),
            _ => 0,
        };
        self.sure = None;
        self.chosen = Some(match self.chosen {
            None => done,
            Some(i) if down => (i + 1).min(n - 1),
            Some(i) => i.saturating_sub(1),
        });
    }

    /// `Delete`: the step chosen is left out of a design, or in again; what was built is taken down from
    /// there on, or `all` of it, once it is asked twice.
    fn delete(&mut self, world: &World, all: bool) -> Result<Option<Action>, String> {
        let shown = self.shown.ok_or("nothing is chosen")?;
        if let Shown::Project(id) = shown {
            let p = world.project(id).ok_or("it is not being built any more")?;
            let from = if all { None } else { Some(self.chosen.ok_or("choose with Up and Down from which step on it is taken down; Shift+Delete takes all of it down")?) };
            let steps = p.steps_from(from.and_then(|i| p.plan.steps.get(i)).map(|s| s.name.as_str()))?;
            if self.sure != Some((id, from)) {
                self.sure = Some((id, from));
                let first = steps.first().map_or("nothing", String::as_str);
                return Err(if all { "press it again to take all of it down: what it cost comes back".into() } else { format!("press it again to take down {first} and the {} done after it: what they cost comes back", steps.len() - 1) });
            }
            return Ok(Some(Action::TakeDown { project: id, steps, then: if all { Then::Over } else { Then::Again } }));
        }
        if self.is_rough() {
            return Err("it is only a rough design: say with / what is to be otherwise".into());
        }
        let i = self.chosen.ok_or("choose a step with Up and Down first")?;
        let c = self.choice(world).ok_or("nothing is chosen")?;
        let own = c.designs.get(&c.sha256).ok_or("nothing is chosen")?;
        let name = self.steps_shown(c).get(i).map(|(name, _)| name.clone()).ok_or("nothing is chosen")?;
        // A step of a design it builds goes with all of that.
        let of = own.steps.iter().find(|s| is_of(&name, &s.id)).ok_or("nothing is chosen")?.id.clone();
        let mut out = self.out.clone();
        match out.iter().position(|o| *o == of) {
            Some(k) => drop(out.remove(k)),
            None => out.push(of),
        }
        let pared = if out.is_empty() { None } else { Some(c.designs.without(&c.sha256, &out, &[])?) };
        (self.out, self.pared, self.tried) = (out, pared, None);
        Ok(None)
    }

    /// What words said now are about.
    fn said_of(&self) -> String {
        let step = self.chosen.and_then(|i| self.laid.as_ref()?.2.get(i)).map(|l| l.name.as_str());
        match (self.shown, step) {
            (Some(Shown::New), _) => "what you want there".into(),
            (Some(Shown::Project(_)), None) => "what is to be better about it, or nothing to have it looked at".into(),
            (_, Some(step)) => format!("what is to be otherwise with {step}"),
            _ => "what is to be otherwise".into(),
        }
    }

    /// What one asked for, how far it is, and what may be said of it.
    fn told_of_wish(&self, w: &Wish) -> String {
        let named = format!("BUILD: {}, as you asked: {}", w.name, short(&w.asked.words, 70));
        let being = self.drawing.as_ref().is_some_and(|(_, of)| matches!(of, For::Wish(n) if *n == w.name));
        let Some(c) = &w.choice else {
            return named + if being { "" } else { "\n  it is not drawn up (Enter asks for it again, Tab the next, F2 leaves)" };
        };
        let mut s = format!("{named}\n  {}", short(&c.does, 180));
        let about = c.designs.about(&c.sha256).map(|a| a.told()).unwrap_or_default();
        s += &if w.asked.rough { format!("\n  a rough design, to be agreed to: {} steps, about {about}", steps_of(c).len()) } else { format!("\n  {} steps, about {about}", steps_of(c).len()) };
        s += &self.listed(c, 0);
        if self.tried.is_none() && !being {
            s += if w.asked.rough {
                "\n  (Enter agrees to it, and it is drawn up exactly; / says what is to be otherwise, of the step chosen with Up/Down or of all of it; Tab the next, F2 leaves)"
            } else {
                "\n  (Enter tries it there, Up/Down choose a step, Delete leaves it out, / says what is to be otherwise, Tab the next, F2 leaves)"
            };
        }
        s
    }

    /// The steps of `c` about the one chosen, or else about the one at `at`, a line each; in the order a
    /// project has them in, if they are one's.
    fn listed(&self, c: &Choice, at: usize) -> String {
        let steps = self.steps_shown(c);
        let first = self.chosen.unwrap_or(at).saturating_sub(LISTED / 2).min(steps.len().saturating_sub(LISTED));
        let mut s = if first > 0 { format!("\n    ... {first} before") } else { String::new() };
        for (i, (name, says)) in steps.iter().enumerate().skip(first).take(LISTED) {
            let mark = if self.chosen == Some(i) { ">" } else { " " };
            let state = if self.is_out(name) { "LEFT OUT  " } else if i < at || self.is_there(name) { "there  " } else { "" };
            s += &format!("\n  {mark} {}. {state}{name}: {}", i + 1, short(says, 90));
        }
        if steps.len() > first + LISTED {
            s += &format!("\n    ... {} after", steps.len() - first - LISTED);
        }
        s
    }

    /// What is being built, how far it is, and what comes next.
    fn told(&self, world: &World, id: u32) -> Option<String> {
        let p = world.project(id)?;
        let (choice, at, all) = (self.choice_of(world, id), p.completed(), p.plan.steps.len());
        let name = choice.as_ref().map_or_else(|_| format!("project {id}"), |c| c.name.clone());
        let mut s = format!("BUILD: {name}, {at} of {all} steps done");
        let list = if self.open { choice.as_ref().map(|c| self.listed(c, at)).unwrap_or_default() } else { String::new() };
        let down = "Up/Down choose a step, Delete takes it down from there on, Shift+Delete all of it";
        let Some(next) = p.next_step() else {
            let better = if self.better(world, id).is_some() { "a better version of it is there: Enter says what that takes; " } else { "" };
            return Some(s + &format!(": it is finished{list}") + &if self.open { format!("\n  ({better}/ and Enter have it looked at and mended, or say in words what is to be otherwise; {down}, Tab the next, F2 leaves)") } else { String::new() });
        };
        let says = choice.ok().and_then(|c| steps_of(c).into_iter().find(|(name, _)| *name == next.name).map(|(_, says)| says)).unwrap_or_default();
        let going = self.going.filter(|(of, _)| *of == id);
        s += &match going {
            Some(_) if self.waits.is_some() => format!("\n  it waits at {}, {says}: {}", next.name, self.waits.as_deref().unwrap_or_default()),
            Some((_, left)) => format!("\n  being done: {}, {says}, {:.0} s more\n  (F3 stops after it{})", next.name, left.max(0.0).ceil(), if self.open { ", F2 leaves it to go on" } else { "; F2 shows it" }),
            None => format!(
                "\n  next: {}, {says} ({:.0} s of work){list}\n  (Enter does it, F4 looks whether you made it, F3 has all that is left done, Shift+F3 gives it up, {down}, Tab the next, F2 leaves)",
                next.name,
                seconds(next.cost.ticks).ceil()
            ),
        };
        Some(s)
    }
}

/// The steps of the whole of `c`: each its name, and what it does.
fn steps_of(c: &Choice) -> Vec<(String, String)> {
    c.designs.steps(&c.sha256).unwrap_or_default().into_iter().map(|s| (s.id.clone(), s.says())).collect()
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

/// A name for what is wanted, of its first words, that nothing made is called yet.
fn free(world: &World, words: &str) -> String {
    let made = world.root.join(FOLDER);
    let plain: String = words.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let slug = plain.split('-').filter(|w| !w.is_empty()).take(4).collect::<Vec<_>>().join("-");
    let slug = if slug.is_empty() { "design".to_string() } else { slug };
    (1..).map(|n| if n == 1 { slug.clone() } else { format!("{slug}-{n}") }).find(|n| !made.join(n).exists()).unwrap_or(slug)
}

/// Which quarter turn has one who looks along `yaw` look into a design.
fn quarter(yaw: f32) -> u8 {
    (yaw / std::f32::consts::FRAC_PI_2).round().rem_euclid(4.0) as u8
}

/// `Shift+F2`: all that `who` built and hangs together with what is at `at`, kept as a design with its
/// origin on the ground under it: in `made/blueprints/`, and in the Gallery. What to say.
fn keep(world: &mut World, who: &str, size: f32, at: [f32; 3], turn: u8) -> Result<String, String> {
    let about = blueprint::together(world, who, at, size).ok_or("point at something you built, by hand or by a design")?;
    let site = blueprint::standing(world, who, about, size, turn);
    let made = world.root.join("made/blueprints");
    let slug: String = who.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    let name = (1..).map(|n| format!("{}-{n}", slug.trim_matches('-'))).find(|n| !made.join(n).exists()).ok_or("no name is left")?;
    let taken = blueprint::capture(world, who, about, site, &name)?;
    if let Some(c) = choices(world).iter().find(|c| c.designs.get(&c.sha256).is_some_and(|d| d.alike(&taken.design))) {
        return Ok(format!("that is kept already, as {}", c.name));
    }
    let text = taken.design.to_json();
    let dir = made.join(&name);
    std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join("blueprint.json"), &text)).map_err(|e| format!("{}: {e}", dir.display()))?;
    Gallery::at(&world.root).add_design(&text, who, Some(format!("made/blueprints/{name}/blueprint.json")), None)?;
    let left = if taken.left.is_empty() { String::new() } else { format!("; left out: {}", taken.left.join("; ")) };
    Ok(format!("kept as {name}, {} steps{left}", taken.design.steps.len()))
}

/// `F2` to `F4` and what goes with them, and what goes on by itself.
pub fn build_input(ctx: &mut EditCtx<'_>, player: &mut Player, a: &Asking<'_>) {
    let mut build = std::mem::take(&mut *ctx.build);
    build.away = ctx.world.0.shared().is_some();
    let what = match build.refused(&mut ctx.world.0, &ctx.sculpt.player_id) {
        Some(again) => Ok(Some(again)),
        None => input(&mut build, ctx, player, a),
    };
    match what {
        Ok(Some(action)) => {
            let who = ctx.sculpt.player_id.clone();
            let done = ctx.apply(player, action.clone()).is_done();
            if matches!(action, Action::StartProject { .. }) {
                build.bring_back(&ctx.world.0, player);
            }
            if done && let Some(said) = build.after(&mut ctx.world.0, &who, &action) {
                player.say(said);
            } else if !done {
                build.going = None;
            }
        }
        Ok(None) => {}
        Err(why) => player.say(why),
    }
    let who = ctx.sculpt.player_id.clone();
    if let Some(said) = build.drawn_up(&ctx.world.0, &who, a.time.delta_secs()) {
        player.say(said);
        build.bring_back(&ctx.world.0, player);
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
        if build.away && !build.open {
            workshop::set_up(&ctx.world.0.root).map_err(|e| format!("one's own designs could not be brought here: {e}"))?;
        }
        if shift {
            let hit = pointed(&mut ctx.world.0, a, size).ok_or("point at something you built")?;
            let said = keep(&mut ctx.world.0, &who, size, hit, quarter(player.body.yaw))?;
            build.choices = choices(&ctx.world.0);
            build.bring_back(&ctx.world.0, player);
            return Err(said);
        }
        if build.open {
            (build.open, build.typing, build.tried) = (false, None, build.tried.take().filter(|t| t.go));
            return Ok(None);
        }
        build.open(&ctx.world.0, &who, quarter(player.body.yaw));
        if ctx.carry.is_carrying() {
            ctx.cancel_carry(player, false);
        }
        (ctx.sculpt.active, ctx.sculpt.aim, ctx.place.active, ctx.place.aim) = (false, None, false, None);
        return Ok(None);
    }
    // Another mode was begun since.
    if ctx.sculpt.active || ctx.place.active {
        (build.open, build.typing) = (false, None);
    }
    if !build.open {
        return build.goes_on(&mut ctx.world.0, &who, &player.body, a.time.delta_secs());
    }
    if let Some(words) = build.words.take() {
        return build.say(&ctx.world.0, &who, &player.body, &words).map(|()| None);
    }
    if pressed(KeyCode::Tab) {
        build.next(&ctx.world.0, &who);
        return Ok(None);
    }
    if a.keys.just_pressed(KeyCode::Escape) && (build.tried.take().is_some() || build.held) {
        build.held = false;
        return Ok(None);
    }
    if let Some(Shown::Design(_) | Shown::New) = build.shown {
        if build.tried.is_none() && !build.held && !build.is_typing() {
            build.site = pointed(&mut ctx.world.0, a, size).map(|at| Site::at(at, build.turn));
        }
        if pressed(KeyCode::KeyR) {
            (build.turn, build.tried, build.held) = ((build.turn + 1) % 4, None, false);
        }
        if pressed(KeyCode::KeyO) && build.shown != Some(Shown::New) {
            let near = player.body.feet.map(|c| c as f32);
            let choice = build.choice(&ctx.world.0).ok_or("nothing is chosen")?;
            let site = blueprint::begun_at(&mut ctx.world.0, &who, &choice.designs, &choice.sha256, near)?.ok_or("none of it is built near you: point at where it goes")?;
            (build.turn, build.site, build.held, build.tried) = (site.turn, Some(site), true, None);
            return Ok(None);
        }
    }
    for (key, down) in [(KeyCode::ArrowUp, false), (KeyCode::ArrowDown, true)] {
        if pressed(key) {
            build.choose(&ctx.world.0, down);
        }
    }
    if pressed(KeyCode::Delete) {
        return build.delete(&ctx.world.0, shift);
    }
    // Give the estimate a frame on screen before Enter can accept it.
    if !just_estimated && a.keys.any_just_pressed([KeyCode::Enter, KeyCode::NumpadEnter]) {
        if ctx.world.0.awaits() {
            return Err("the server has not answered yet: once more in a moment".into());
        }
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
        if pressed(KeyCode::F4) {
            return build.step(&mut ctx.world.0, &who, &player.body, id, How::Found);
        }
        // Given up or taken down: the next one begun, if there is one.
        if ctx.world.0.project(id).is_none() {
            match begun(&ctx.world.0, &who).next().map(|p| Shown::Project(p.plan.id)) {
                Some(next) => build.show(next),
                None => (build.open, build.tried) = (false, None),
            }
        }
    }
    build.goes_on(&mut ctx.world.0, &who, &player.body, a.time.delta_secs())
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

    /// A world of its own with nothing in it but the ground, and ann, who is asked to do all in it.
    fn yard(name: &str) -> (PathBuf, World, Body) {
        let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_path_buf();
        let root = std::env::temp_dir().join(format!("plateau-build-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        for m in [GROUND, LANTERN] {
            std::fs::create_dir_all(root.join(m).parent().unwrap()).unwrap();
            std::fs::copy(repo.join(m), root.join(m)).unwrap();
        }
        let mut save = WorldSave::new("Built", 1, vec![]);
        save.tiles.push(SavedTile { at: [0, 0], module: GROUND.into(), seed: 1 });
        let mut world = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0;
        let body = Body::standing(&mut world.combined(), [32.0, 60.0, 38.0], PERSON).unwrap();
        (root, world, body)
    }

    /// `Enter` was pressed: until what was asked is worked out, beside the window.
    fn worked_out(build: &mut Build, world: &World) {
        assert!(build.lines(world).unwrap().contains("being tried on a copy"));
        let began = std::time::Instant::now();
        while !build.poll() {
            assert!(began.elapsed().as_secs() < 120, "no answer");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// `Shift+F2` at a doorstep built by hand; `F2`, `Enter`, `Enter` for another; its first step by
    /// hand, the next found made, the rest by itself while it is not looked at.
    #[test]
    fn what_was_built_by_hand_is_kept_and_built_again_some_by_hand_and_the_rest_by_itself() {
        let (root, mut world, mut body) = yard("kept");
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
        build.open(&world, "ann", 0);
        assert!(build.lines(&world).unwrap().contains("something new"));
        assert_eq!(keep(&mut world, "ann", PERSON, [x, y + 0.2, z + 0.6], 0).unwrap(), "kept as ann-1, 3 steps");
        // The same again, pointed at elsewhere and looked at from another side, is not kept twice.
        assert_eq!(keep(&mut world, "ann", PERSON, [x + 0.8, y, z], 1).unwrap(), "that is kept already, as ann-1");
        assert!(keep(&mut world, "bea", PERSON, [x, y, z], 0).unwrap_err().contains("something you built"));
        build.open(&world, "ann", 0);
        let lines = build.lines(&world).unwrap();
        assert!(lines.starts_with("BUILD: ann-1 by ann (1 of 1, 3 steps)") && lines.contains("point at where it goes"), "{lines}");
        assert_eq!(build.enter(&mut world, "ann", &Body::of_size(PERSON)), Err("point at where it goes".into()));

        // Shown where it is put, tried there, and begun.
        let me = Body::of_size(PERSON);
        let site = Site::at(there, 1);
        (build.turn, build.site) = (1, Some(site));
        build.lay(&world);
        assert_eq!(build.boxes(&world).len(), 3);
        let before = world.to_save();
        assert_eq!(build.enter(&mut world, "ann", &me), Ok(None));
        assert_eq!(build.enter(&mut world, "ann", &me), Err("it is still being tried".into()));
        worked_out(&mut build, &world);
        let lines = build.lines(&world).unwrap();
        assert!(lines.contains("of work") && lines.contains("sets down Post Lantern") && lines.contains("Enter begins it there"), "{lines}");
        assert_eq!(world.to_save(), before);
        let mut take = |build: &mut Build, world: &mut World, action: Action| {
            asked(world, action.clone());
            let said = build.after(world, "ann", &action);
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
        // A quarter turned, the slab lies along Z.
        take(&mut build, &mut world, stroke(Some(Material::Stone), [there[0], there[1] - 0.1, there[2]], [0.62, 0.32, 0.98]));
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
        build.open(&world, "ann", 0);
        worked_out(&mut build, &world);
        assert_eq!(build.go_on(&mut world, "ann", &me, 60.0).unwrap(), None);
        assert!(build.go(&world, "ann", &me, 1).is_err());
        assert!(build.going.is_none() && build.lines(&world).unwrap().contains("Enter agrees"));
        let revision = build.enter(&mut world, "ann", &me).unwrap().unwrap();
        take(&mut build, &mut world, revision);
        build.go(&world, "ann", &me, 1).unwrap();
        // While she is tiny it waits, says so once, and is not given up (G55).
        let tiny = Body::of_size(SIZES[0].1);
        let why = "this was planned for a person 1.70 m tall: grow to that size to go on";
        assert_eq!(build.go_on(&mut world, "ann", &tiny, 60.0), Err(format!("the building waits: {why}")));
        assert_eq!(build.go_on(&mut world, "ann", &tiny, 60.0), Ok(None));
        assert!(build.going.is_some() && build.lines(&world).unwrap().contains(why), "{:?}", build.lines(&world));
        assert_eq!(build.step(&mut world, "ann", &tiny, 1, How::Delegated), Err(why.into()));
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

    /// `F2`, `/` and words; the rough design seen and agreed to; a step of the exact one left out, the
    /// rest built; taken down from a step on, and built again; made better; and taken down whole.
    #[test]
    fn what_was_asked_for_in_words_is_agreed_to_built_and_made_better() {
        let (root, mut world, mut body) = yard("asked");
        let bare = world.edits.len();
        let me = Body::of_size(PERSON);
        let there = Body::standing(&mut world.combined(), [24.0, 60.0, 32.0], PERSON).unwrap().feet.map(|c| c as f32);
        let site = Site::at(there, 1);
        let mut build = Build::default();
        let mut take = |build: &mut Build, world: &mut World, action: Action| {
            let out = world.apply_settled(Actor { id: "ann", body: &mut body }, action.clone());
            assert!(out.is_done(), "{out:?}");
            let said = build.after(world, "ann", &action);
            build.lay(world);
            said
        };
        let shown = |build: &Build, world: &World, wanted: &[&str]| {
            let lines = build.lines(world).unwrap();
            assert!(wanted.iter().all(|w| lines.contains(w)), "{lines}");
        };
        let key = |c: &str| Key::Character(c.into());

        // Asked for in words, which are the window's alone while they are typed.
        assert!(!build.press(&key("/"), Some("/"), false));
        build.open(&world, "ann", 1);
        assert_eq!(build.enter(&mut world, "ann", &me), Err("say what is wanted there: / and words".into()));
        for c in ["/", "a", " ", "p", "o", "x"] {
            assert!(build.press(&key(c), Some(c), false));
        }
        assert!(build.press(&Key::Backspace, None, false) && build.press(&key("st"), Some("st"), false));
        shown(&build, &world, &["say what you want there: a post_"]);
        assert!(build.press(&Key::Enter, None, false) && !build.is_typing());
        let words = build.words.take().unwrap();
        assert_eq!(words, "a post");
        assert_eq!(build.say(&world, "ann", &me, &words), Err("point at where it goes".into()));
        build.site = Some(site);
        // No one is there to draw it up in this world: what they would have made is put there instead.
        assert!(build.say(&world, "ann", &me, &words).unwrap_err().contains("no one to draw it up"));
        let dir = root.join(FOLDER).join("a-post");
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(free(&world, "A post!"), "a-post-2");
        let mut asked = Asked { world: world.area_name.clone(), rough: true, ..Asked::of("a post", site, "ann", 1700) };
        let drawn = |file: &str, tall: i32, more: &str| {
            let text = format!(r#"{{ "name": "a post", "does": "A stone foot with a post on it.", "builder": 1700, "steps": [
                {{ "id": "foot", "work": {{ "add": {{ "of": "stone", "what": {{ "box": {{ "lo": [-600, -200, -300], "hi": [600, 200, 300] }} }} }} }} }},
                {{ "id": "post", "work": {{ "add": {{ "of": "wood", "what": {{ "box": {{ "lo": [-100, 200, -100], "hi": [100, {tall}, 100] }} }} }} }} }}{more} ],
                "checks": [{{ "name": "one walks by", "walk": {{ "size": 1700, "through": [[-1500, 0, 1200], [1500, 0, 1200]] }} }}] }}"#);
            std::fs::write(dir.join(file), &text).unwrap();
            plateau_engine::modules::sha256_hex(Blueprint::parse(text.as_bytes()).unwrap().to_json().as_bytes())
        };
        drawn(ROUGH, 1200, "");
        asked.keep(&dir).unwrap();
        let of = For::Wish("a-post".into());
        assert!(build.came(&world, "ann", &of, Err("no answer".into())).contains("no answer"));
        assert!(build.came(&world, "ann", &of, Ok(())).starts_with("a rough design is there"));

        // Seen as it would look, where it was asked for, whatever one points at now.
        build.site = None;
        build.lay(&world);
        assert_eq!(build.boxes(&world).len(), 2, "until it is made, its boxes");
        let began = std::time::Instant::now();
        while build.seen().is_none() {
            assert!(began.elapsed().as_secs() < 60);
            build.poll();
            std::thread::yield_now();
        }
        let seen = build.seen().unwrap();
        assert!(seen.site == site && !seen.ghost.put.indices.is_empty() && seen.ghost.dug.indices.is_empty() && seen.set.is_empty());
        assert!(build.boxes(&world).is_empty());
        shown(&build, &world, &["a-post, as you asked: a post", "a rough design, to be agreed to: 2 steps", "1. foot: ", "Enter agrees to it"]);
        assert!(build.delete(&world, false).unwrap_err().contains("only a rough design"));
        // Agreed to: it is drawn up exactly, and then can be tried.
        assert!(build.enter(&mut world, "ann", &me).unwrap_err().contains("no one to draw it up"));
        asked.rough = false;
        asked.keep(&dir).unwrap();
        let lantern = plateau_engine::modules::sha256_hex(&std::fs::read(root.join(LANTERN)).unwrap());
        let whole = drawn(BLUEPRINT, 1200, &format!(r#", {{ "id": "lantern", "work": {{ "place": {{ "module": "{LANTERN}", "sha256": "{lantern}", "at": [400, 200, 0], "scale": 0.4 }} }} }}"#));
        assert!(build.came(&world, "ann", &of, Ok(())).starts_with("it is drawn up"));
        build.lay(&world);

        // The lantern is left out, in again, and out.
        assert!(build.delete(&world, false).unwrap_err().contains("choose a step"));
        for _ in 0..5 {
            build.choose(&world, true);
        }
        assert_eq!(build.chosen, Some(2));
        for left in [1, 0, 1] {
            assert_eq!(build.delete(&world, false), Ok(None));
            assert_eq!((build.out.len(), build.pared.is_some()), (left, left == 1));
        }
        shown(&build, &world, &["> 3. LEFT OUT  lantern"]);
        assert_eq!(build.enter(&mut world, "ann", &me), Ok(None));
        worked_out(&mut build, &world);
        shown(&build, &world, &["its one check is kept", "Enter begins it there"]);
        let begin = build.enter(&mut world, "ann", &me).unwrap().unwrap();
        take(&mut build, &mut world, begin);
        let id = world.projects().next().unwrap().plan.id;
        let first = world.project(id).unwrap().plan.blueprint.clone();
        assert!(first != whole && Gallery::at(&root).has(&first) && !Gallery::at(&root).has(&whole));
        let finish = |build: &mut Build, world: &mut World, take: &mut dyn FnMut(&mut Build, &mut World, Action) -> Option<String>| {
            while world.project(id).unwrap().next_step().is_some() {
                let step = build.enter(world, "ann", &me).unwrap().unwrap();
                take(build, world, step);
            }
        };
        finish(&mut build, &mut world, &mut take);
        assert_eq!((world.edits.len(), world.placed.len()), (bare + 2, 0));
        shown(&build, &world, &["a post without lantern, 2 of 2 steps done: it is finished", "there  post"]);
        assert!(!build.ring(&world, "ann").contains(&Shown::Wish(0)), "what was asked for is there");

        // Taken down from the post on, once it is asked twice; and built again.
        assert!(build.delete(&world, false).unwrap_err().contains("choose with Up and Down"));
        build.choose(&world, true);
        assert_eq!(build.delete(&world, false), Err("press it again to take down post and the 0 done after it: what they cost comes back".into()));
        build.choose(&world, false);
        assert!(build.delete(&world, false).unwrap_err().contains("foot and the 1 done"), "another step is asked about anew");
        build.choose(&world, true);
        build.delete(&world, false).unwrap_err();
        let down = build.delete(&world, false).unwrap().unwrap();
        take(&mut build, &mut world, down);
        assert_eq!((world.edits.len(), world.project(id).unwrap().completed()), (bare + 1, 1));
        finish(&mut build, &mut world, &mut take);

        // Looked at, it is made better: only what differs is taken down, and it is the same building.
        asked.mends = Some(first.clone());
        asked.keep(&dir).unwrap();
        let better = drawn(BLUEPRINT, 1500, "");
        assert!(build.came(&world, "ann", &For::Project(id), Ok(())).contains("a better version"));
        assert_eq!(build.enter(&mut world, "ann", &me), Ok(None));
        worked_out(&mut build, &world);
        shown(&build, &world, &["post", "Enter takes that down and begins what is new"]);
        let change = build.enter(&mut world, "ann", &me).unwrap().unwrap();
        assert!(matches!(&change, Action::TakeDown { steps, then: Then::Into(_), .. } if steps == &["post"]), "{change:?}");
        assert!(take(&mut build, &mut world, change).unwrap().contains("goes on with what is new"));
        assert_eq!(world.project(id).map(|p| (p.completed(), p.plan.blueprint.clone())), Some((1, better)));
        shown(&build, &world, &["1 of 2 steps done", "next: post"]);
        finish(&mut build, &mut world, &mut take);
        assert_eq!((world.edits.len(), world.projects().count()), (bare + 2, 1));
        assert!(build.enter(&mut world, "ann", &me).unwrap_err().contains("it is finished"));

        // All of it: nothing is left of it, and it can be built there again.
        assert!(build.delete(&world, true).unwrap_err().contains("all of it"));
        let down = build.delete(&world, true).unwrap().unwrap();
        take(&mut build, &mut world, down);
        assert_eq!((world.edits.len(), world.projects().count()), (bare, 0));
        assert_eq!(build.ring(&world, "ann"), [Shown::Wish(0)]);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Two in a server's world, whose folder has none of their designs: each brings the same one, both
    /// begin it at once, and it is built twice, by itself; what the server has not is not begun.
    #[test]
    fn in_a_shared_world_each_builds_by_their_own_designs() {
        use plateau_net::{client, files::Cache, server};
        let (root, world, _) = yard("shared");
        let home = root.join("home");
        let lantern = plateau_engine::modules::sha256_hex(&std::fs::read(root.join(LANTERN)).unwrap());
        let design = |name: &str, module: &str, sha256: &str| {
            let text = format!(r#"{{ "name": "{name}", "does": "A stone foot with a lantern on it.", "builder": 1700, "steps": [
                {{ "id": "foot", "work": {{ "add": {{ "of": "stone", "what": {{ "box": {{ "lo": [-600, -200, -300], "hi": [600, 200, 300] }} }} }} }} }},
                {{ "id": "light", "work": {{ "place": {{ "module": "{module}", "sha256": "{sha256}", "at": [0, 200, 0], "scale": 0.4 }} }} }} ],
                "checks": [{{ "name": "one walks by", "walk": {{ "size": 1700, "through": [[-1500, 0, 1200], [1500, 0, 1200]] }} }}] }}"#);
            Gallery::at(&home).add_design(&text, "ann", None, None).unwrap().sha256
        };
        let (post, strange) = (design("a post", LANTERN, &lantern), design("a strange post", "made/elements/strange/element.wasm", &"ab".repeat(32)));

        let mut save = world.to_save();
        save.rules.set_area(plateau_engine::rules::AreaPolicy { visitor_policy: plateau_engine::rules::RolePolicy::full(), border_guard: 0.0, spawn_guard: 0.0, ..plateau_engine::rules::AreaPolicy::owned([0, 0], "cal") });
        let options = server::Options { listen: "127.0.0.1:0".into(), cache: Cache(root.join("server")), ..server::Options::new(save, root.clone(), root.join("world.plateau")) };
        let server = server::Server::start(options).unwrap();
        let mut all: Vec<(&str, Held, Body, Build)> = ["ann", "bea"].into_iter().map(|name| {
            let who = client::Options { server: server.at.to_string(), name: name.into(), password: String::new(), secret: format!("{name}'s own"), cache: Cache(root.join(name)) };
            let (shared, body) = crate::shared::Shared::join(who).unwrap();
            (name, Held::Shared(Box::new(shared)), body, Build { away: true, ..Build::default() })
        }).collect();
        // What each was told, and what they ask again by themselves.
        let hear = |all: &mut Vec<(&str, Held, Body, Build)>, until: &mut dyn FnMut(&mut Vec<(&str, Held, Body, Build)>) -> bool| {
            let began = std::time::Instant::now();
            while !until(all) {
                assert!(began.elapsed().as_secs() < 120, "it does not come to an end");
                for (who, world, body, build) in all.iter_mut() {
                    world.shared_mut().unwrap().poll(body);
                    world.shared_mut().unwrap().news();
                    if let Some(again) = build.refused(world, who) {
                        assert!(world.apply(Actor { id: who, body }, again.clone()).is_done());
                        build.after(world, who, &again);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        hear(&mut all, &mut |all| all.iter().all(|(_, w, ..)| !w.awaits() && w.players.len() == 2));

        for (i, (who, world, body, build)) in all.iter_mut().enumerate() {
            assert!(choices(world).is_empty(), "the server has none of their designs");
            workshop::set_up_from(&home, &world.root).unwrap();
            let x = body.feet[0] + if i == 0 { -5.0 } else { 5.0 };
            let there = Body::standing(&mut world.combined(), [x, 60.0, body.feet[2]], PERSON).unwrap().feet.map(|c| c as f32);
            build.open(world, who, 0);
            let at = |build: &Build, sha256: &str| build.choices.iter().position(|c| c.sha256 == sha256).map(Shown::Design).unwrap();
            for sha256 in [&strange, &post] {
                build.show(at(build, sha256));
                build.site = Some(Site::at(there, 0));
                assert_eq!(build.enter(world, who, body), Ok(None));
                worked_out(build, world);
                let lines = build.lines(world).unwrap();
                assert!(if *sha256 == strange { lines.contains("this server has no such thing") } else { lines.contains("Enter begins it there") }, "{lines}");
            }
        }
        // Begun before either has heard of the other's: both are number 1.
        for (who, world, body, build) in all.iter_mut() {
            let begin = build.enter(world, who, body).unwrap().unwrap();
            assert!(matches!(&begin, Action::StartProject { plan } if plan.id == 1), "{begin:?}");
            assert!(world.apply(Actor { id: who, body }, begin.clone()).is_done());
            build.after(world, who, &begin);
        }
        hear(&mut all, &mut |all| all.iter().all(|(_, w, ..)| !w.awaits() && w.projects().count() == 2));
        for (who, world, body, build) in all.iter_mut() {
            let Some(Shown::Project(id)) = build.shown else { panic!("{who} is shown {:?}", build.shown) };
            assert_eq!(world.project(id).unwrap().owner, *who, "each is shown their own");
            build.go(world, who, body, id).unwrap();
            worked_out(build, world);
        }
        hear(&mut all, &mut |all| {
            for (who, world, body, build) in all.iter_mut() {
                if let Some(action) = build.goes_on(world, who, body, 1.0).unwrap() {
                    assert!(world.apply(Actor { id: who, body }, action.clone()).is_done(), "{action:?}");
                    build.after(world, who, &action);
                }
            }
            all.iter().all(|(_, w, ..)| !w.awaits() && w.projects().count() == 2 && w.projects().all(|p| p.next_step().is_none()))
        });
        assert!(all.iter().all(|(_, w, ..)| w.placed.len() == 2 && w.edits.len() == 2));

        // What is made there is found at home.
        let made = all[0].1.root.join(FOLDER).join("ann-1");
        std::fs::create_dir_all(&made).unwrap();
        std::fs::write(made.join(BLUEPRINT), "{}").unwrap();
        workshop::bring_designs(&all[0].1.root, &home).unwrap();
        assert_eq!(std::fs::read_to_string(home.join(FOLDER).join("ann-1").join(BLUEPRINT)).unwrap(), "{}");
        drop(all);
        server.stop().unwrap();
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

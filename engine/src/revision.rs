//! What a revised entry of the Gallery changes (ISLAND_PLAN.md, I4), for its maker and for whoever
//! would upgrade to it: told from the two modules' bytes and their tests, never from what an author
//! says was changed.
//!
//! Each version is put down as facts (`facts`: what it is, what it is made of, what can be done
//! with it, what it is tested for), each under its name; what one has and the other has not, or has
//! otherwise, is the change (`changes`).
//!
//! **What it did before it still does**, unless its maker says otherwise: a remix is held to its
//! parent's tests beside its own (`inherit`). One it is meant to break is named with a reason,
//! which is shown with the change.
//!
//! `propose` puts it all before the owner of one thing: the change, its tests run, and the upgrade
//! tried on a copy of their world. Nothing is changed by it.
use std::collections::BTreeMap;
use std::path::Path;

use crate::body::Body;
use crate::character::{AbilityVerb, BodyShape};
use crate::compose::CompiledElement;
use crate::edit::WorldSave;
use crate::gallery::{Gallery, Kind, Manifest, observe};
use crate::live::World;
use crate::trial::{Case, Left, Outlook, Tests, Tried, left_alone, on_copy, run};
use crate::{Limits, Region, Result, Scene};

/// The seed a version is looked at with, as it is judged.
const SEED: u64 = 1;
/// The ground tests are run on, under a world's root.
pub const GROUND: &str = "areas/modules/ground.wasm";
/// How long an upgrade is watched on a copy of the world (seconds of its clock).
pub const WATCHED: f32 = 10.0;

/// What a fact is about, in the order a change is told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum About {
    Property,
    Part,
    Action,
    Test,
}

impl About {
    pub fn name(self) -> &'static str {
        match self {
            About::Property => "property",
            About::Part => "part",
            About::Action => "action",
            About::Test => "test",
        }
    }
}

/// A version's facts: what each is about and its name, and what is so.
pub type Facts = BTreeMap<(About, String), String>;

/// One thing a revision adds (`from` is `None`), removes (`to` is `None`) or replaces.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub about: About,
    pub name: String,
    pub from: Option<String>,
    pub to: Option<String>,
    /// Why its maker changed a test it inherited.
    pub why: Option<String>,
}

impl std::fmt::Display for Change {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (what, name) = (self.about.name(), &self.name);
        // What a test asks is in its file: its name says what it is for.
        let said = |v: &str| if self.about == About::Test || v.is_empty() { String::new() } else { format!(": {v}") };
        match (&self.from, &self.to) {
            (None, Some(to)) => write!(f, "adds {what} {name}{}", said(to))?,
            (Some(from), None) => write!(f, "removes {what} {name}{}", said(from))?,
            (Some(from), Some(to)) if self.about != About::Test => write!(f, "replaces {what} {name}: {from} -> {to}")?,
            _ => write!(f, "replaces {what} {name}")?,
        }
        match &self.why {
            Some(why) => write!(f, " ({why})"),
            None => Ok(()),
        }
    }
}

/// What the module `bytes` is, as a `kind` whose file is named `stem`, held to `tests`.
pub fn facts(bytes: &[u8], kind: Kind, stem: &str, tests: &Tests) -> Result<Facts> {
    let seen = observe(bytes, kind, stem)?;
    let mut out = Facts::new();
    let mut put = |about, name: String, value: String| drop(out.insert((about, name), value));
    use About::{Action, Part, Property, Test};
    put(Property, "name".into(), seen.name);
    put(Property, "for".into(), seen.fits.join(", "));
    for c in &seen.capabilities {
        put(Property, format!("`{c}`"), String::new());
    }
    for p in &seen.params {
        put(Property, format!("parameter {:?}", p.name), format!("{} to {}, first {}", p.low, p.high, p.initial));
    }
    for m in &seen.materials {
        put(Property, format!("material {m}"), String::new());
    }
    for r in &seen.relations {
        put(Property, format!("tie `{r}`"), String::new());
    }
    if let Some([lo, hi]) = seen.bounds {
        put(Property, "bounds".into(), format!("{lo:.3?} to {hi:.3?} m"));
    }
    match kind {
        Kind::Character => {
            let spec = crate::character::CompiledCharacter::load(format!("{stem}.wasm"), bytes, Limits::default())?.eval(SEED, &[])?;
            let (b, c) = (&spec.body, &spec.capabilities);
            let metres = [("height", b.height), ("jump", c.jump), ("reach", c.reach)];
            let speeds = [("walk", c.walk), ("run", c.run), ("swim", c.swim)];
            for (name, v) in metres {
                put(Property, name.into(), format!("{v:.3} m"));
            }
            for (name, v) in speeds {
                put(Property, name.into(), format!("{v:.3} m/s"));
            }
            for (name, v) in [("mass", b.mass), ("strength", c.strength)] {
                put(Property, name.into(), format!("{v:.3} kg"));
            }
            put(Property, "grip".into(), format!("{:.2}", c.grip));
            put(Property, "eyes".into(), format!("{:.2} of its height", b.eye));
            put(Property, "outline".into(), match &b.shape {
                BodyShape::Balls(balls) => format!("{} balls", balls.len()),
                capsule => format!("a capsule {:.3} m round", capsule.radius()),
            });
            for p in &b.parts {
                let mesh = Scene { meshes: vec![p.mesh.clone()], ..Scene::default() };
                put(Part, format!("{:?}", p.joint).to_lowercase(), format!("{} at {:.3?}", drawn(&mesh), p.pivot));
            }
            for a in &spec.abilities {
                put(Action, format!("{:?}", a.name), match a.verb {
                    AbilityVerb::Climb(v) => format!("climbs, grip {v:.2}"),
                    AbilityVerb::Shove(v) => format!("shoves at {v:.2} m/s"),
                    AbilityVerb::Leap(v) => format!("leaps {v:.2} times as high"),
                });
            }
            for h in &spec.hands {
                put(Part, format!("hand {}", h.id), format!("{}, holds {:.1} kg at most, a grip of {:.3} m at most, {:.3} m away at most", h.name, h.load, h.opening, h.reach));
            }
        }
        Kind::Element => {
            if let Some(kg) = seen.mass_kg {
                put(Property, "mass".into(), format!("{kg:.3} kg"));
            }
            let el = CompiledElement::load(format!("{stem}.wasm"), bytes, Limits::default())?;
            let scene = &el.preview_scene;
            if let Some((lo, hi)) = el.definition.mature {
                put(Property, "room to grow".into(), format!("{lo:.3?} to {hi:.3?} m"));
            }
            for form in &el.definition.forms {
                put(Property, format!("form {}", form.id), form.name.clone());
                if form.use_item {
                    put(Action, format!("use, while {}", form.name), String::new());
                }
            }
            if !scene.instances.is_empty() {
                put(Part, "body".into(), format!("{} pieces, {}", scene.instances.len(), drawn(scene)));
            }
            for i in scene.instances.iter().filter(|i| i.id > 0) {
                put(Part, format!("piece {}", i.id), format!("{} at {:.3?}", if i.solid { "solid" } else { "not solid" }, i.pos));
            }
            let mut probe = el.compiled.instantiate(SEED)?;
            for (k, p) in probe.parts()?.parts.iter().enumerate() {
                put(Part, format!("{} {k}", p.kind.name()), format!("{:.2} kg, {:.0} W at {:.3?}", p.mass, p.power, p.at));
            }
            let offers = probe.affordances()?;
            let tall = |lo: f32, hi: f32| format!("for bodies {lo:.3} to {hi:.3} m tall");
            for s in &offers.seats {
                put(Action, format!("sit: {}", s.name), format!("{}, {:.0} kg at most", tall(s.shortest, s.tallest), s.heaviest));
            }
            for c in &offers.controls {
                let works: Vec<&str> = c.axes.iter().chain(&c.buttons).map(String::as_str).collect();
                put(Action, format!("work: {}", c.name), format!("{} ({})", tall(c.shortest, c.tallest), works.join(", ")));
            }
            for c in &offers.climbs {
                put(Action, format!("climb: {}", c.name), tall(c.shortest, c.tallest));
            }
            let w = &el.workings;
            for g in &w.grips {
                put(Part, format!("grip {}", g.id), format!("{}, {:.3} m thick at {:.3?}{}", g.name, g.across, g.at, if g.lasts > 0 { format!(", lasts {} strokes", g.lasts) } else { String::new() }));
            }
            for s in &w.strokes {
                let by = if s.control.is_some() { format!(", from its controls, {:.0} J a stroke", s.spends) } else { String::new() };
                let wears = if s.lasts > 0 { format!(", wears part {} out in {}", s.part, s.lasts) } else { String::new() };
                put(Action, format!("{}: {}", s.deed.name(), s.name), format!("{:.3} m within {:.3} m of {:.3?}, every {} ticks{by}{wears}", s.radius, s.length, s.at, s.every));
            }
            for s in &w.sockets {
                put(Part, format!("socket {}", s.id), format!("{}, takes a {} of {:.1} kg at most at {:.3?}", s.name, s.fits, s.heaviest, s.at));
            }
            if let Some(p) = &w.plug {
                put(Part, "plug".into(), format!("fits a {} at {:.3?}", p.fits, p.at));
            }
            if let Some(t) = w.tank {
                put(Property, "tank".into(), format!("{:.0} J, made with {:.0}, filled with {}", t.holds, t.begins, crate::edit::Mask(t.burns as u16).names()));
            }
            if let Some(h) = w.hearth {
                put(Property, "gives heat".into(), format!("{:.0} W within {:.2} m{}", h.watts, h.reach, if h.lit { ", while lit" } else { "" }));
            }
            if let Some(t) = w.tinder {
                put(Property, "burns".into(), format!("at {:.0} degrees, made {:.2} damp, {:.2} of it left", t.ignites, t.damp, t.keeps));
            }
            if let Some(m) = &w.mill {
                put(Action, format!("mill: {}", m.name), format!("into {:.2} m, wasting {:.3} m a cut, {:.0} J a square metre, of {}", m.piece, m.kerf, m.work, crate::edit::Mask(m.takes as u16).names()));
            }
            if let Some(x) = w.water_wheel {
                put(Property, "water wheel".into(), format!("{:.2} m by {:.2} m", x.radius, x.width));
            }
            if let Some(s) = w.seeding {
                put(Property, "seeds".into(), format!("{} each of {} at most, within {:.1} m of the first of its family{}", s.costs, s.holds, s.spread, s.ends.map_or_else(String::new, |f| format!(", ends in form {f}"))));
            }
        }
        Kind::Area => {}
        Kind::Blueprint => {
            let design = crate::blueprint::Blueprint::parse(bytes).map_err(|why| wasmtime::format_err!("{why}"))?;
            put(Property, "builder".into(), format!("{} mm tall", design.builder));
            for (what, b) in &design.keep {
                put(Property, format!("keeps {what}"), format!("{:?} to {:?}", b.lo, b.hi));
            }
            for (i, step) in design.steps.iter().enumerate() {
                put(Part, format!("step {}", step.id), format!("{}, {}", i + 1, serde_json::to_string(&step.work).unwrap_or_default()));
            }
            for c in &design.checks {
                put(Test, format!("{:?}", c.name), serde_json::to_string(c).unwrap_or_default());
            }
        }
    }
    for case in &tests.cases {
        put(Test, format!("{:?}", case.name), serde_json::to_string(case).unwrap_or_default());
    }
    Ok(out)
}

/// How much `scene` draws, with a mark that is another for any other drawing.
fn drawn(scene: &Scene) -> String {
    let mut bytes = Vec::new();
    let mut triangles = 0;
    for i in &scene.instances {
        bytes.extend(i.mesh.to_le_bytes());
        bytes.extend(i.pos.iter().chain(&i.rot).chain(&i.scale).flat_map(|v| v.to_bits().to_le_bytes()));
        bytes.push(i.solid as u8);
    }
    for m in &scene.meshes {
        triangles += m.indices.len() / 3;
        bytes.extend(m.indices.iter().flat_map(|i| i.to_le_bytes()));
        for v in &m.vertices {
            bytes.extend(v.pos.iter().flat_map(|c| c.to_bits().to_le_bytes()));
            bytes.extend(v.material.name().bytes());
        }
    }
    format!("{triangles} triangles, {}", &crate::modules::sha256_hex(&bytes)[..8])
}

/// What of `from` is otherwise in `to`, held to `tests`.
pub fn changes(from: &Facts, to: &Facts, tests: &Tests) -> Vec<Change> {
    let keys: std::collections::BTreeSet<_> = from.keys().chain(to.keys()).collect();
    keys.into_iter()
        .filter(|k| from.get(k) != to.get(k))
        .map(|k| {
            let why = (k.0 == About::Test).then(|| tests.changed.iter().find(|c| format!("{:?}", c.name) == k.1).map(|c| c.why.clone())).flatten();
            Change { about: k.0, name: k.1.clone(), from: from.get(k).cloned(), to: to.get(k).cloned(), why }
        })
        .collect()
}

/// The tests a thing made of `parent`'s (the tests `had` of it) is held to: its own, and each of
/// those it does not name. One of them changed or left out without a reason is refused.
pub fn inherit(parent: &str, had: &Tests, own: Tests) -> std::result::Result<Tests, String> {
    for c in &own.changed {
        if !had.cases.iter().any(|h| h.name == c.name) {
            return Err(format!("{parent} has no test {:?} to change", c.name));
        }
    }
    let mut cases: Vec<Case> = Vec::new();
    for h in &had.cases {
        let meant = own.changed.iter().any(|c| c.name == h.name);
        match own.cases.iter().find(|c| c.name == h.name) {
            Some(c) if c != h && !meant => {
                return Err(format!("the test {:?} of {parent} is another here: say why in `changed`, or give the new one its own name", h.name));
            }
            Some(_) => {}
            None if meant => {}
            None => cases.push(h.clone()),
        }
    }
    cases.extend(own.cases);
    Ok(Tests { cases, changed: own.changed })
}

/// One thing's upgrade put before its owner: what the version changes, how it did in its tests, and
/// what came of it on a copy of their world.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub changes: Vec<Change>,
    pub tried: Vec<Tried>,
    pub outlook: std::result::Result<Outlook, String>,
}

impl Proposal {
    /// Why it should not be made, if it should not: a test it broke, or what the copy showed.
    pub fn refusal(&self) -> Option<String> {
        let broke = self.tried.iter().find_map(|t| t.broke.as_ref().map(|why| format!("it broke the test {:?}: {why}", t.name)));
        broke.or_else(|| self.outlook.as_ref().err().cloned())
    }

    /// All of it, a line each.
    pub fn lines(&self) -> Vec<String> {
        let mut out: Vec<String> = self.changes.iter().map(Change::to_string).collect();
        out.extend(told(&self.tried));
        match &self.outlook {
            Ok(o) => out.extend(o.upgrade.notes.iter().chain(&o.seen).map(|l| format!("on a copy: {l}"))),
            Err(why) => out.push(format!("on a copy: refused: {why}")),
        }
        out
    }
}

/// How each test went, in lines.
pub fn told(tried: &[Tried]) -> Vec<String> {
    tried.iter().flat_map(Tried::told).collect()
}

/// `trial::left_alone` on `root`'s open ground: copies of the element `bytes`, with the params of its
/// first test, left to themselves for `seconds`.
pub fn leave(root: &Path, bytes: &[u8], stem: &str, tests: &Tests, seconds: f32) -> std::result::Result<Left, String> {
    let path = root.join(GROUND);
    let ground = std::fs::read(&path).map_err(|e| format!("it is left alone on open ground: {}: {e}", path.display()))?;
    left_alone(&ground, bytes, stem, tests.cases.first(), seconds)
}

/// `to`'s tests run on `root`'s open ground.
pub fn try_tests(root: &Path, bytes: &[u8], kind: Kind, stem: &str, tests: &Tests) -> std::result::Result<Vec<Tried>, String> {
    if tests.cases.is_empty() {
        return Ok(Vec::new());
    }
    let path = root.join(GROUND);
    let ground = std::fs::read(&path).map_err(|e| format!("its tests need open ground: {}: {e}", path.display()))?;
    run(&ground, bytes, kind, stem, tests)
}

/// The upgrade of `who`'s element `id` (`None`: the character they are), whose bytes are `from`, to
/// the Gallery's `to`, given `params` (none: what it has): `save` is the world as it is, `body`
/// where they stand in it. Only what was made from what the thing is, however far back, is
/// proposed. `look`: `trial::on_copy`.
#[allow(clippy::too_many_arguments)]
pub fn propose(root: &Path, save: WorldSave, who: &str, body: Body, id: Option<u32>, from: &str, to: &Manifest, params: &[f32], look: &mut dyn FnMut(&mut World, bool)) -> std::result::Result<Proposal, String> {
    let gallery = Gallery::at(root);
    let was = gallery.manifest(from).map_err(|_| format!("the version it is ({}) is not in the Gallery: publish it first", &from[..from.len().min(12)]))?;
    if !gallery.descendants(from).iter().any(|m| m.sha256 == to.sha256) {
        return Err(format!("{} was not made from {} ({})", to.authored.name, was.authored.name, &from[..12]));
    }
    let read = |m: &Manifest| gallery.fetch(&m.sha256).map(|(_, bytes)| bytes).ok_or_else(|| format!("the Gallery entry {} is not whole", m.sha256));
    let (old, new) = (read(&was)?, read(to)?);
    let known = |m: &Manifest, bytes: &[u8]| facts(bytes, m.kind, m.stem(), &m.authored.tests).map_err(|e| format!("{e:#}"));
    let changes = changes(&known(&was, &old)?, &known(to, &new)?, &to.authored.tests);
    let tried = try_tests(root, &new, to.kind, to.stem(), &to.authored.tests)?;
    let outlook = on_copy(save, root, who, body, id, &to.placed_path(), params, WATCHED, look);
    Ok(Proposal { changes, tried, outlook })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trial::{Changed, Expect, Step};

    fn case(name: &str, wait: f32) -> Case {
        let expect = Expect { can: vec!["solid".into()], ..Expect::default() };
        Case { name: name.into(), wet: false, size: 1.7, scale: 1.0, params: BTreeMap::new(), steps: vec![Step::Wait(wait), Step::Expect(expect)] }
    }

    #[test]
    fn a_remix_is_held_to_what_its_parent_did_unless_it_says_why_not() {
        let had = Tests { cases: vec![case("stands", 1.0), case("burns", 2.0)], changed: vec![] };
        let names = |t: &Tests| t.cases.iter().map(|c| c.name.clone()).collect::<Vec<_>>();

        let own = Tests { cases: vec![case("grows", 3.0)], changed: vec![] };
        assert_eq!(names(&inherit("Oak", &had, own).unwrap()), ["stands", "burns", "grows"]);
        assert_eq!(names(&inherit("Oak", &had, Tests::default()).unwrap()), ["stands", "burns"]);
        assert_eq!(names(&inherit("Oak", &had, had.clone()).unwrap()), ["stands", "burns"], "copied, each is there once");

        let quiet = Tests { cases: vec![case("burns", 9.0)], changed: vec![] };
        assert!(inherit("Oak", &had, quiet.clone()).unwrap_err().contains("say why"));
        let because = |name: &str| vec![Changed { name: name.into(), why: "it is wet through".into() }];
        let said = inherit("Oak", &had, Tests { changed: because("burns"), ..quiet }).unwrap();
        assert_eq!((names(&said), &said.cases[1]), (vec!["stands".into(), "burns".into()], &case("burns", 9.0)));
        let dropped = inherit("Oak", &had, Tests { cases: vec![], changed: because("burns") }).unwrap();
        assert_eq!(names(&dropped), ["stands"]);
        assert!(inherit("Oak", &had, Tests { cases: vec![], changed: because("floats") }).is_err());

        let facts = |t: &Tests| t.cases.iter().map(|c| ((About::Test, format!("{:?}", c.name)), format!("{c:?}"))).collect::<Facts>();
        let told: Vec<String> = changes(&facts(&had), &facts(&dropped), &dropped).iter().map(|c| c.to_string()).collect();
        assert_eq!(told, ["removes test \"burns\" (it is wet through)"]);
    }
}

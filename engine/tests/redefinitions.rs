//! I0 reference model for independent revisions. Only the terrain stroke is live.
//! I4 needs checked WASM upgrades and I5 needs real hand and blade transforms.
use plateau_engine::body::{Body, look};
use plateau_engine::edit::{Edit, SavedTile, Shape, WorldSave};
use plateau_engine::live::{Action, Actor, Outcome, SculptTarget, World};
use plateau_engine::math::Exact;
use plateau_engine::modules::{ModuleCheck, sha256_hex};
use plateau_engine::physics::{MaterialProps, Tool, WorldMode, material_props};
use plateau_engine::rules::AreaPolicy;
use plateau_engine::{Limits, Material, Region, SIZES};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::path::Path;

const CHARACTERS: &str = include_str!("corpus/smart/characters.jsonl");
const SHOVELS: &str = include_str!("corpus/smart/shovels.jsonl");
const BLADE: &[u8] = include_bytes!("corpus/smart/blade.json");
const HELD: &str = include_str!("corpus/smart/held.json");
const PERSON: f32 = SIZES[1].1;
type Checked<T> = Result<T, &'static str>;

// Each line stands in for one immutable definition. Line numbers are only
// shorthand for test inputs. Restoring a placement resolves the actual hash.
fn pin(rows: &str, index: usize) -> String {
    sha256_hex(rows.lines().nth(index).unwrap().as_bytes())
}

fn resolve<T: DeserializeOwned>(rows: &str, hash: &str) -> Checked<T> {
    let line = rows.lines().find(|line| sha256_hex(line.as_bytes()) == hash).ok_or("missing definition")?;
    serde_json::from_str(line).map_err(|_| "bad definition")
}

#[derive(Deserialize)]
struct Character {
    hand: Option<Hand>,
}

#[derive(Deserialize)]
struct Hand {
    id: u16,
    opening_mm: u16,
    load_g: u16,
    reach_mm: u16,
}

#[derive(Deserialize)]
struct Grip {
    id: u16,
    part: u16,
    diameter_mm: u16,
    hands: u8,
}

#[derive(Deserialize)]
struct Dig {
    grip: u16,
    part: u16,
    length_mm: u16,
    radius_mm: u16,
    interval: u16,
    cost: u16,
}

impl Dig {
    fn validate(&self) -> Checked<()> {
        if !(1..=150).contains(&self.radius_mm) || !(15..=600).contains(&self.interval)
            || !(3..=30).contains(&self.cost) || !(1..=1200).contains(&self.length_mm)
        {
            return Err("bad stroke");
        }
        Ok(())
    }
}

#[derive(Deserialize)]
enum Wear {
    None,
    Whole,
    Parts,
}

#[derive(Deserialize)]
struct Definition {
    grip: Option<Grip>,
    dig: Option<Dig>,
    wear: Wear,
}

#[derive(Deserialize)]
struct Blade {
    base: Material,
    density_permille: u16,
    friction_permille: u16,
    hardness: u8,
}

fn blade(bytes: &[u8], hash: &str) -> Checked<MaterialProps> {
    if sha256_hex(bytes) != hash {
        return Err("wrong material");
    }
    let b: Blade = serde_json::from_slice(bytes).map_err(|_| "bad material")?;
    let mut p = material_props(b.base);
    if b.base != Material::Stone || !(900..=1100).contains(&b.density_permille)
        || !(750..=1250).contains(&b.friction_permille) || !(3..=p.hardness).contains(&b.hardness)
    {
        return Err("bad material");
    }
    p.density_kg_m3 *= f32::from(b.density_permille) / 1000.0;
    p.grip *= f32::from(b.friction_permille) / 1000.0;
    p.hardness = b.hardness;
    Ok(p)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Damage {
    Whole(u8),
    Parts { handle: u8, blade: u8 },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Item {
    id: u32,
    owner: String,
    definition: String,
    blade: String,
    scale: f32,
    head: bool,
    damage: Option<Damage>,
    ready: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Hold {
    hand: u16,
    item: u32,
    grip: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Snapshot {
    player: String,
    character: String,
    hold: Option<Hold>,
    tick: u64,
    effort: u16,
    spares: u8,
    items: Vec<Item>,
}

impl Snapshot {
    fn item(&self, id: u32) -> Checked<&Item> {
        self.items.iter().find(|i| i.id == id).ok_or("missing placement")
    }

    fn pairing(&self, body: &Body, id: u32) -> Checked<(Hold, Hand, Definition)> {
        let item = self.item(id)?;
        if item.owner != self.player {
            return Err("not owner");
        }
        let character: Character = resolve(CHARACTERS, &self.character)?;
        let hand = character.hand.ok_or("no hand")?;
        let def: Definition = resolve(SHOVELS, &item.definition)?;
        let grip = def.grip.as_ref().ok_or("no grip")?;
        if !item.scale.is_finite() || item.scale <= 0.0 {
            return Err("bad scale");
        }
        let scale = body.size / PERSON;
        let head_kg = if item.head { 0.0005 * blade(BLADE, &item.blade)?.density_kg_m3 } else { 0.0 };
        let kg = (0.5 + head_kg) * item.scale * item.scale * item.scale;
        if kg > body.strength_kg() || kg > f32::from(hand.load_g) * 0.001 * scale * scale * scale {
            return Err("too heavy");
        }
        if grip.part != 1 || grip.hands != 1 || f32::from(grip.diameter_mm) * item.scale > f32::from(hand.opening_mm) * scale {
            return Err("incompatible grip");
        }
        Ok((Hold { hand: hand.id, item: id, grip: grip.id }, hand, def))
    }

    fn equip(&mut self, body: &Body, id: u32) -> Checked<()> {
        if self.hold.is_some() {
            return Err("busy hand");
        }
        self.hold = Some(self.pairing(body, id)?.0);
        Ok(())
    }

    fn held(&self, body: &Body, id: u32) -> Checked<(Hand, Definition)> {
        let link = self.hold.ok_or("empty hand")?;
        let (expected, hand, def) = self.pairing(body, id)?;
        if link != expected {
            return Err("wrong hold");
        }
        Ok((hand, def))
    }

    // Preview only. Caller can commit the checked copy or discard it.
    fn upgrade(&self, body: &Body, id: u32, expected: &str, new: &str) -> Checked<Self> {
        let mut next = self.clone();
        let item = next.items.iter_mut().find(|i| i.id == id).ok_or("missing placement")?;
        if item.owner != self.player {
            return Err("not owner");
        }
        if item.definition != expected {
            return Err("stale definition");
        }
        let old: Definition = resolve(SHOVELS, expected)?;
        let new_def: Definition = resolve(SHOVELS, new)?;
        item.damage = match (old.wear, &item.damage, new_def.wear) {
            (Wear::None, None, Wear::None) => None,
            (Wear::None, None, Wear::Whole) => Some(Damage::Whole(0)),
            (Wear::Whole, Some(Damage::Whole(n)), Wear::Parts) => Some(Damage::Parts { handle: 0, blade: *n }),
            _ => return Err("unmapped wear"),
        };
        item.definition = new.into();
        if let Some(link) = self.hold {
            next.held(body, link.item)?;
        }
        Ok(next)
    }

    fn change_character(&self, body: &Body, new: &str) -> Checked<Self> {
        resolve::<Character>(CHARACTERS, new)?;
        let mut next = self.clone();
        next.character = new.into();
        if let Some(link) = self.hold {
            next.held(body, link.item).map_err(|_| "put it down first")?;
        }
        Ok(next)
    }

    fn repair(&mut self, id: u32) -> Checked<()> {
        let item = self.items.iter_mut().find(|i| i.id == id).ok_or("missing placement")?;
        if item.head || self.spares == 0 || item.owner != self.player {
            return Err("cannot replace");
        }
        let Some(Damage::Parts { blade, .. }) = &mut item.damage else { return Err("fixed head") };
        self.spares -= 1;
        item.head = true;
        *blade = 0;
        Ok(())
    }

    // An authored action names the grip and working part. Only the host
    // determines the ray, terrain target, brush, clock and charge.
    fn stroke(&mut self, world: &mut World, body: &mut Body, id: u32) -> Checked<()> {
        let (hand, def) = self.held(body, id)?;
        let dig = def.dig.ok_or("no action")?;
        let item = self.item(id)?;
        if !item.head || dig.part != 2 || dig.grip != self.hold.unwrap().grip {
            return Err("missing blade");
        }
        if self.tick < item.ready {
            return Err("cooldown");
        }
        dig.validate()?;
        let radius = (f32::from(dig.radius_mm) * 0.001 * item.scale).least(0.15 * body.size / PERSON);
        let reach = (f32::from(hand.reach_mm) * 0.001 * body.size / PERSON).least(body.reach_distance());
        let length = (f32::from(dig.length_mm) * 0.001 * item.scale).least(reach);
        // Fixed upright pose facing north, with a downward stroke.
        let [x, y, z] = body.feet;
        let from = [x, y + 0.5 * f64::from(body.size), z - 0.35 * f64::from(body.size)];
        let hit = look(&mut world.combined(), from, [0.0, -1.0, 0.0], body.size, length)
            .unwrap().ok_or("out of reach")?.map(|v| v as f32);
        let edit = Edit::carve(Shape::Sphere { radius }, hit, 0.0, None, body.size);
        let action = Action::Sculpt { edit, hit, tool: Tool::Shovel, target: SculptTarget::Terrain { aimed: None } };

        let mut next = self.clone();
        next.effort = self.effort.checked_sub(dig.cost).ok_or("effort")?;
        let tool = next.items.iter_mut().find(|i| i.id == id).unwrap();
        tool.ready = self.tick.checked_add(u64::from(dig.interval)).ok_or("clock")?;
        match (def.wear, &mut tool.damage) {
            (Wear::None, None) => {}
            (Wear::Whole, Some(Damage::Whole(blade))) | (Wear::Parts, Some(Damage::Parts { blade, .. })) if *blade < 2 => {
                *blade += 1;
                tool.head = *blade < 2;
            }
            _ => return Err("worn out"),
        }
        match world.apply_settled(Actor { id: &self.player, body }, action) {
            Outcome::Done(_) => {
                *self = next;
                Ok(())
            }
            Outcome::Denied(why) if why.contains("sculpting") => Err("protected"),
            Outcome::Denied(why) if why.contains("stone") => Err("stone"),
            Outcome::Unchanged(_) => Err("unchanged"),
            other => panic!("unexpected native outcome {other:?}"),
        }
    }
}

fn open(save: WorldSave) -> World {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    World::open(save, None, root, Limits::default(), ModuleCheck::Strict, PERSON).unwrap().0
}

fn lawn(owner: &str, size: f32) -> (World, Body) {
    let mut save = WorldSave::new("The walled garden", 7, Vec::new());
    save.tiles.push(SavedTile { at: [0, 0], module: "areas/modules/garden.wasm".into(), seed: 7 });
    save.mode = WorldMode::World;
    save.rules.economy = true;
    save.rules.set_area(AreaPolicy::owned([0, 0], owner));
    let mut world = open(save);
    let body = Body::standing(&mut world.combined(), [38.0, 40.0, 50.0], size).unwrap();
    (world, body)
}

fn held() -> Snapshot {
    serde_json::from_str(HELD).unwrap()
}

#[test]
fn the_hand_and_the_grip_are_independent_at_both_sizes() {
    for (_, size) in SIZES {
        let (mut world, mut body) = lawn("ann", size);
        for character in 0..2 {
            for revision in 0..5 {
                let mut s = held();
                s.character = pin(CHARACTERS, character);
                s.items[0].scale = size / PERSON;
                s.items[0].definition = pin(SHOVELS, revision);
                s.items[0].damage = match revision {
                    3 => Some(Damage::Whole(0)),
                    4 => Some(Damage::Parts { handle: 0, blade: 0 }),
                    _ => None,
                };
                s.hold = None;
                s.tick = 90;
                let before = world.edits.len();
                let equipped = s.equip(&body, 31);
                let result = if character == 0 { Err("no hand") } else if revision == 0 { Err("no grip") } else { Ok(()) };
                assert_eq!(equipped, result);
                let use_result = if result.is_err() { Err("empty hand") } else if revision == 1 { Err("no action") } else { Ok(()) };
                let original = s.clone();
                assert_eq!(s.stroke(&mut world, &mut body, 31), use_result, "{character} × {revision}, size {size}");
                assert_eq!(world.edits.len(), before + usize::from(use_result.is_ok()));
                if use_result.is_ok() {
                    let edit = world.edits.edits()[before];
                    assert_eq!((edit.tool, edit.stamp_size), (Tool::Shovel, size));
                    assert_eq!(edit.shape.radius(), 0.1 * (size / PERSON));
                    let mut sample = Vec::new();
                    world.region.sample(&[edit.center], size, &mut sample).unwrap();
                    assert!(sample[0].distance > 0.0);
                    body.feet[0] += 0.5;
                } else {
                    assert_eq!(s, original);
                }
            }
        }
    }
}

#[test]
fn adding_a_hand_then_a_grip_then_an_action_keeps_the_same_placement() {
    let (mut world, mut body) = lawn("ann", PERSON);
    let mut s = held();
    s.character = pin(CHARACTERS, 0);
    s.items[0].definition = pin(SHOVELS, 0);
    s.items[0].ready = 0;
    s.effort = 12;
    s.hold = None;
    assert_eq!(s.equip(&body, 31), Err("no hand"));
    s = s.change_character(&body, &pin(CHARACTERS, 1)).unwrap();
    assert_eq!(s.equip(&body, 31), Err("no grip"));
    s = s.upgrade(&body, 31, &pin(SHOVELS, 0), &pin(SHOVELS, 1)).unwrap();
    s.equip(&body, 31).unwrap();
    assert_eq!(s.stroke(&mut world, &mut body, 31), Err("no action"));
    s = s.upgrade(&body, 31, &pin(SHOVELS, 1), &pin(SHOVELS, 2)).unwrap();
    s.stroke(&mut world, &mut body, 31).unwrap();
    assert_eq!(s, held());
    assert_eq!(world.edits.len(), 1);
    assert!(world.inventory("ann").total_mass_kg() > 0.0);
}

#[test]
fn upgrade_one_held_copy_split_its_wear_restart_break_and_replace() {
    let (mut world, mut body) = lawn("ann", PERSON);
    let mut s = held();
    let other = s.items[1].clone();
    let hold = s.hold;
    let [prop, _, dig, wear, parts] = [0, 1, 2, 3, 4].map(|i| pin(SHOVELS, i));
    let plain = pin(CHARACTERS, 0);
    assert_eq!(s.equip(&body, 32), Err("busy hand"));
    assert_eq!(s.stroke(&mut world, &mut body, 32), Err("not owner"));
    assert_eq!(s.change_character(&body, &plain), Err("put it down first"));
    assert_eq!(s.upgrade(&body, 32, &dig, &wear), Err("not owner"));
    assert_eq!(s.upgrade(&body, 31, &dig, &prop), Err("no grip"));
    let preview = s.upgrade(&body, 31, &dig, &wear).unwrap();
    assert_eq!(s, held());
    s = preview;
    assert_eq!(s.upgrade(&body, 31, &dig, &wear), Err("stale definition"));
    assert_eq!(s.stroke(&mut world, &mut body, 31), Err("cooldown"));
    assert_eq!(s.items[0].damage, Some(Damage::Whole(0)));
    s.tick = 90;
    s.stroke(&mut world, &mut body, 31).unwrap();
    assert_eq!(s.items[0].damage, Some(Damage::Whole(1)));
    assert_eq!(s.upgrade(&body, 31, &wear, &dig), Err("unmapped wear"));
    // The fixed blade can also break before the creator splits the parts.
    let mut broken = s.clone();
    broken.tick = 120;
    let mut trial = open(world.to_save());
    let mut actor = body.clone();
    actor.feet[0] += 0.5;
    broken.stroke(&mut trial, &mut actor, 31).unwrap();
    let migrated = broken.upgrade(&actor, 31, &wear, &parts).unwrap();
    assert!(!migrated.items[0].head);
    assert_eq!(migrated.items[0].damage, Some(Damage::Parts { handle: 0, blade: 2 }));
    assert_eq!(migrated.hold, hold);

    s = s.upgrade(&body, 31, &wear, &parts).unwrap();
    assert_eq!(s.items[0].damage, Some(Damage::Parts { handle: 0, blade: 1 }));

    let saved = world.to_save().to_text();
    let mut cold = open(WorldSave::from_text(&saved).unwrap());
    let mut copy: Snapshot = serde_json::from_slice(&serde_json::to_vec(&s).unwrap()).unwrap();
    body.feet[0] += 0.5;
    s.tick = 120;
    copy.tick = 120;
    copy.stroke(&mut cold, &mut body.clone(), 31).unwrap();
    s.stroke(&mut world, &mut body, 31).unwrap();
    assert_eq!(copy, s);
    assert_eq!(world.to_save().to_text(), cold.to_save().to_text());
    assert_eq!(s.hold, hold);
    assert!(!s.items[0].head);
    assert_eq!(s.items[0].damage, Some(Damage::Parts { handle: 0, blade: 2 }));
    s.tick = 150;
    assert_eq!(s.stroke(&mut world, &mut body, 31), Err("missing blade"));
    s.hold = None;
    s.equip(&body, 31).unwrap();
    s.repair(31).unwrap();
    assert_eq!(s.repair(31), Err("cannot replace"));
    body.feet[0] += 0.5;
    s.stroke(&mut world, &mut body, 31).unwrap();
    assert_eq!((world.edits.len(), s.effort, s.spares), (3, 0, 0));
    assert_eq!(s.items[1], other);
    assert_eq!(s.items[0].definition, parts);
    assert_eq!(s.hold, hold);
    s.hold = None;
    assert_eq!(s.stroke(&mut world, &mut body, 31), Err("empty hand"));
    s.change_character(&body, &plain).unwrap();
}

#[test]
fn a_refused_stroke_spends_nothing() {
    for reason in ["protected", "stone", "out of reach", "too heavy", "wrong hold", "effort", "cooldown", "clock", "bad scale", "missing definition", "incompatible grip"] {
        let (mut world, mut body) = lawn(if reason == "protected" { "bea" } else { "ann" }, PERSON);
        let mut s = held().upgrade(&body, 31, &pin(SHOVELS, 2), &pin(SHOVELS, 3)).unwrap();
        s.tick = 90;
        match reason {
            "stone" => {
                let at = [38.0, 0.1, 50.0 - 0.35 * PERSON];
                let edit = Edit::add(Shape::Sphere { radius: 0.25 }, at, 0.0, Material::Stone, PERSON);
                let mut save = world.to_save();
                save.edits.push(Edit { tool: Tool::Pickaxe, mode: WorldMode::World, ..edit });
                world = open(save);
            }
            "out of reach" => body.feet[1] += 2.0,
            "too heavy" => body = Body::of_size(SIZES[0].1),
            "wrong hold" => s.hold.as_mut().unwrap().grip += 1,
            "effort" => s.effort = 2,
            "cooldown" => s.tick -= 1,
            "clock" => s.tick = u64::MAX,
            "bad scale" => s.items[0].scale = 0.0,
            "missing definition" => s.items[0].definition.clear(),
            "incompatible grip" => s.items[0].scale = 1.45,
            _ => {}
        }
        let before = (s.clone(), world.to_save().to_text());
        assert_eq!(s.stroke(&mut world, &mut body, 31), Err(reason));
        assert_eq!((s, world.to_save().to_text()), before);
    }
}

#[test]
fn the_host_bounds_the_stroke_even_for_a_new_definition() {
    let def: Definition = resolve(SHOVELS, &held().items[0].definition).unwrap();
    let dig = def.dig.unwrap();
    for invalid in [
        Dig { interval: 14, ..dig },
        Dig { cost: 0, ..dig },
        Dig { radius_mm: 151, ..dig },
        Dig { length_mm: 1201, ..dig },
    ] {
        assert_eq!(invalid.validate(), Err("bad stroke"));
    }
}

#[test]
fn stone_can_vary_within_limits_without_becoming_diggable() {
    let hash = &held().items[0].blade;
    let props = blade(BLADE, hash).unwrap();
    assert_eq!((props.density_kg_m3, props.grip, props.hardness), (2090.0, 0.8 * 0.9, 3));
    assert!(!props.earthy);
    for (old, new) in [("950", "1"), ("900", "1251"), (":3}", ":1}"), ("Stone", "Soil")] {
        let changed = std::str::from_utf8(BLADE).unwrap().replace(old, new);
        let bytes = changed.as_bytes();
        assert_eq!(blade(bytes, hash), Err("wrong material"));
        assert_eq!(blade(bytes, &sha256_hex(bytes)), Err("bad material"));
    }
}

#[test]
fn the_home_needs_its_anchor_in_the_wood_that_survived() {
    use plateau_engine::graph::{Node, Relation};

    // The stump and cavity are real. The home's edge and proposed anchor
    // are review inputs. This conversion keeps the exact same clipped body.
    let saved = WorldSave::from_text(include_str!("corpus/machines/island-final.plateau")).unwrap();
    let mut world = open(saved.clone());
    let stump = world.find(2).unwrap().clone();
    let old = &saved.modules.iter().find(|m| m.path == stump.module).unwrap().sha256;
    assert_eq!(stump.author.as_deref(), Some("ann"));
    assert_eq!((stump.clips.len(), stump.local_edits.len()), (1, 1));
    let cavity = stump.local_edits[0].center;
    let foot = [0.05, cavity[1], 0.0];
    let home = Relation::attached_to(40, Node::Element(stump.id));
    let preview = |world: &mut World, expected: &str, anchors: &[(u16, [f32; 3])]| {
        if old != expected {
            return Err("stale definition");
        }
        let &(_, point) = anchors.iter().find(|(id, _)| *id == 8).ok_or("lost anchor")?;
        let mut sample = Vec::new();
        let at = stump.transform().local_to_world_point(point);
        world.combined().sample(&[at], SIZES[0].1, &mut sample).unwrap();
        if sample[0].material != Material::Wood || sample[0].distance >= 0.0 {
            return Err("lost wood");
        }
        if point != foot {
            return Err("would move home");
        }
        // The new behaviour may wake to check for water. No regrowth or
        // new resource credit is part of the migration.
        Ok((home.clone(), world.find(stump.id).unwrap().clone(), 60_u64))
    };
    assert_eq!(preview(&mut world, "stale", &[(8, foot)]), Err("stale definition"));
    assert_eq!(preview(&mut world, old, &[(9, foot)]), Err("lost anchor"));
    assert_eq!(preview(&mut world, old, &[(8, cavity)]), Err("lost wood"));
    assert_eq!(preview(&mut world, old, &[(8, [0.0, 0.9, 0.0])]), Err("lost wood"));
    assert_eq!(preview(&mut world, old, &[(8, [-0.05, foot[1], 0.0])]), Err("would move home"));
    assert_eq!(preview(&mut world, old, &[(8, foot)]), Ok((home, stump, 60)));
    assert_eq!(world.to_save(), saved);
}

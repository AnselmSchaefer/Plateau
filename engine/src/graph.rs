//! The world graph (`WORLD_PLAN.md`, phase F): what each placed object comes from, rests on, and
//! belongs to, as typed relations between nodes.
//!
//! Nodes are the terrain (the base areas with their sculpting), placed elements by id, players by
//! id, the terrain's edits by their place in the edit log, and water bodies by id. A relation is `kind from → to`, at most one of each kind between two nodes, kept in an
//! ordered map, so every machine walks the graph alike and a save writes it the same each time:
//!
//! | Kind | From → to | Written by | Data |
//! |---|---|---|---|
//! | `derived_from` | a piece → the element it was cut from | `Cut`, and the support check (a part come away, a trunk broken at a notch) | the piece's own side of the cut (`clip`), or `split` for a non-planar component mask |
//! | `rests_on` | an element → what holds it up (terrain, an element, or an area's object) | `Place`, `Drop`, `Cut`, and the support check (where what falls comes to rest, and what the world changed under), from real contacts | — |
//! | `owned_by` | an element → a player | `Place`; a cut piece inherits its original's owner, not the cutter | — |
//! | `attached_to` | an element → what it is fixed to (terrain or an element): held up by it | `Place` fitted to an opening | — |
//! | `fills` | an element → what the opening it fills is in | `Place` fitted to an opening | where the opening was measured |
//! | `carved_into` | a terrain edit → what it carved (the terrain, elements it cut) | `Sculpt` (a carve) | — |
//! | `flooded_by` | a water body → the carve that let it in | `Sculpt` (a carve that floods) | — |
//! | `uprooted` | an element rooted by its shape → the terrain its roots no longer hold in | the support check, when nothing of its roots touches the terrain (dug round, or carved away) | — |
//! | `plays_as` | a player → the character module they are | `Become` (phase L) | — |
//! | `seated_in` | a player → the element they sit in | `Sit`; ended by `Leave`, by the element cut apart, carried or removed, or the character no longer fitting (phase M) | which of its seats |
//! | `works` | a player → the element whose control they work | `Work`; ended as `seated_in` is, and by `Leave` (phase M) | which of its controls |
//! | `holds` | a player → the element in their hand | `Hold`; ended by `Release`, by leaving the world, by the element cut, burnt or gone, by a character without that hand (I5) | the hand and the grip |
//! | `fitted_to` | an element → the one it is fitted on and goes with | `Fit`, and an upgrade that parts it; ended by `Unfit` (I5) | the socket |
//! | `turns` | an element → the one its shaft turns | `Couple`; ended by `Uncouple`, or either end gone or moved off (I5) | — |
//!
//! The graph changes only by `World::apply`: each change is a `GraphDelta` (relations added and
//! removed), reported in the action's `Summary` and kept with its undo, which reverts it. Saved as
//! `rel <kind> <from> <to> [data]` lines in `plateau-world 15`, where `3` is element 3, `terrain`
//! the terrain, `@name` a player, `edit:4` the terrain's fifth edit, `water:2` water body 2, and
//! `obj:0:100` the object 100 of the first area's own scene (the pond's raft).

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use wasmtime::{bail, format_err};

use crate::Result;
use crate::cut::ClipPlane;

/// Something a relation joins.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Node {
    /// The base areas with the sculpting over them.
    Terrain,
    /// A placed element, by id (one still in the world, or, as the original of a piece, one that was).
    Element(u32),
    /// A player, by id.
    Player(String),
    /// One of the terrain's edits, by its place in the edit log (from 0).
    Edit(u32),
    /// A water body, by id.
    Water(u32),
    /// A solid object of an area's own scene, by its owner (the area's tile) and its id there: the
    /// pond's raft (`WORLD_PLAN.md`, phase P). What rests on it is held up by it, as by the terrain.
    Object(u32, u32),
    /// A player-made character module (`WORLD_PLAN.md`, phase L), named by its module path.
    Character(String),
}

impl Node {
    pub fn element(self) -> Option<u32> {
        match self {
            Node::Element(id) => Some(id),
            _ => None,
        }
    }

    /// The node with its edit renumbered by `to` (`Graph::renumber_edits`): `None` if it was an
    /// edit `to` takes away.
    pub fn renumbered(self, to: &dyn Fn(u32) -> Option<u32>) -> Option<Node> {
        match self {
            Node::Edit(i) => to(i).map(Node::Edit),
            other => Some(other),
        }
    }

    /// As a save writes it: `3`, `terrain`, `@name`, `char:<module>`.
    pub fn to_token(&self) -> String {
        match self {
            Node::Terrain => "terrain".into(),
            Node::Element(id) => id.to_string(),
            Node::Player(p) => format!("@{p}"),
            Node::Edit(i) => format!("edit:{i}"),
            Node::Water(i) => format!("water:{i}"),
            Node::Object(o, i) => format!("obj:{o}:{i}"),
            Node::Character(m) => format!("char:{m}"),
        }
    }

    pub fn from_token(s: &str) -> Option<Node> {
        if s == "terrain" {
            Some(Node::Terrain)
        } else if let Some(p) = s.strip_prefix('@') {
            valid_player(p).then(|| Node::Player(p.to_string()))
        } else if let Some(i) = s.strip_prefix("edit:") {
            i.parse().ok().map(Node::Edit)
        } else if let Some(i) = s.strip_prefix("water:") {
            i.parse().ok().map(Node::Water)
        } else if let Some(rest) = s.strip_prefix("obj:") {
            let (o, i) = rest.split_once(':')?;
            Some(Node::Object(o.parse().ok()?, i.parse().ok()?))
        } else if let Some(m) = s.strip_prefix("char:") {
            valid_player(m).then(|| Node::Character(m.to_string()))
        } else {
            s.parse().ok().map(Node::Element)
        }
    }
}

impl std::fmt::Display for Node {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Node::Terrain => f.write_str("the terrain"),
            Node::Element(id) => write!(f, "#{id}"),
            Node::Player(p) => write!(f, "{p}"),
            Node::Edit(i) => write!(f, "edit {i}"),
            Node::Water(i) => write!(f, "water body {i}"),
            Node::Object(0, i) => write!(f, "the area's object {i}"),
            Node::Object(o, i) => write!(f, "area {o}'s object {i}"),
            Node::Character(m) => write!(f, "character {m}"),
        }
    }
}

fn valid_player(p: &str) -> bool {
    !p.is_empty() && !p.chars().any(char::is_whitespace)
}

/// What kind of relation: one the engine writes, or one declared by an element module or a world's
/// rule book (`WORLD_PLAN.md`, phase O), named `module/name`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    DerivedFrom,
    RestsOn,
    OwnedBy,
    AttachedTo,
    Fills,
    CarvedInto,
    FloodedBy,
    Uprooted,
    PlaysAs,
    /// A player sits in one of an element's seats (phase M).
    SeatedIn,
    /// A player works one of an element's controls (phase M).
    Works,
    /// A player holds an element in a hand, by one of its grips (ISLAND_PLAN.md, I5).
    Holds,
    /// An element fits on another, its plug in one of the other's sockets, and is carried by it (I5).
    FittedTo,
    /// An element's shaft turns another's (I5).
    Turns,
    /// A kind declared by a module or a rule book (phase O): what it means is its `Declaration`.
    Declared(KindName),
}

impl Serialize for Kind {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Kind {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Kind, D::Error> {
        let s = String::deserialize(d)?;
        Kind::from_name(&s).ok_or_else(|| serde::de::Error::custom(format!("unknown relation `{s}`")))
    }
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::DerivedFrom,
        Kind::RestsOn,
        Kind::OwnedBy,
        Kind::AttachedTo,
        Kind::Fills,
        Kind::CarvedInto,
        Kind::FloodedBy,
        Kind::Uprooted,
        Kind::PlaysAs,
        Kind::SeatedIn,
        Kind::Works,
        Kind::Holds,
        Kind::FittedTo,
        Kind::Turns,
    ];

    pub fn name(&self) -> &str {
        match self {
            Kind::Declared(n) => n.as_str(),
            Kind::DerivedFrom => "derived_from",
            Kind::RestsOn => "rests_on",
            Kind::OwnedBy => "owned_by",
            Kind::AttachedTo => "attached_to",
            Kind::Fills => "fills",
            Kind::CarvedInto => "carved_into",
            Kind::FloodedBy => "flooded_by",
            Kind::Uprooted => "uprooted",
            Kind::PlaysAs => "plays_as",
            Kind::SeatedIn => "seated_in",
            Kind::Works => "works",
            Kind::Holds => "holds",
            Kind::FittedTo => "fitted_to",
            Kind::Turns => "turns",
        }
    }

    /// Whether an element is held up by being the `from` of this engine kind (a declared kind's
    /// answer is its declaration's: `Graph::holds_up`).
    pub fn holds_up(self) -> bool {
        matches!(self, Kind::RestsOn | Kind::AttachedTo)
    }

    /// The kind named `s`: one of the engine's, or a declared one (`module/name`).
    pub fn from_name(s: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.name() == s).or_else(|| KindName::new(s).map(Kind::Declared))
    }

    /// Whether `s` names one of the engine's kinds: no module or rule book may declare it.
    pub fn is_engine_name(s: &str) -> bool {
        Kind::ALL.iter().any(|k| k.name() == s)
    }

    pub fn declared(self) -> Option<KindName> {
        match self {
            Kind::Declared(n) => Some(n),
            _ => None,
        }
    }

    /// Whether `from → to` makes sense for this kind.
    fn joins(self, from: &Node, to: &Node) -> bool {
        match self {
            Kind::DerivedFrom => matches!((from, to), (Node::Element(a), Node::Element(b)) if a != b),
            Kind::RestsOn => {
                matches!((from, to), (Node::Element(a), Node::Terrain | Node::Element(_) | Node::Object(..) | Node::Player(_)) if Node::Element(*a) != *to)
            }
            Kind::AttachedTo | Kind::Fills => {
                matches!((from, to), (Node::Element(a), Node::Terrain) | (Node::Element(a), Node::Element(_)) if Node::Element(*a) != *to)
            }
            Kind::OwnedBy => matches!((from, to), (Node::Element(_), Node::Player(_))),
            Kind::CarvedInto => matches!((from, to), (Node::Edit(_), Node::Terrain | Node::Element(_))),
            Kind::FloodedBy => matches!((from, to), (Node::Water(_), Node::Edit(_))),
            Kind::Uprooted => matches!((from, to), (Node::Element(_), Node::Terrain)),
            Kind::PlaysAs => matches!((from, to), (Node::Player(_), Node::Character(_))),
            Kind::SeatedIn | Kind::Works | Kind::Holds => matches!((from, to), (Node::Player(_), Node::Element(_))),
            Kind::FittedTo | Kind::Turns => matches!((from, to), (Node::Element(a), Node::Element(b)) if a != b),
            // Its declaration says (`Graph::check`); only its ends' sorts are asked here.
            Kind::Declared(_) => Ends::of(from) != 0 && Ends::of(to) != 0 && from != to,
        }
    }
}

/// The longest a declared kind's name may be (`module/name`), in bytes.
pub const LONGEST_KIND: usize = 48;
/// The most numbers a declared relation carries.
pub const MOST_VALUES: usize = 4;
/// The most kinds one module, or a world's rule book, may declare.
pub const MOST_KINDS_A_MODULE: usize = 8;
/// The most kinds a world may have declared.
pub const MOST_KINDS: usize = 64;
/// The most declared relations an element (or a player, or an area's object) may be an end of.
pub const MOST_DECLARED_AN_END: usize = 16;
/// The most declared relations a world may hold.
pub const MOST_DECLARED: usize = 4096;
/// The namespace of the kinds a world's rule book declares.
pub const WORLD_NAMESPACE: &str = "world";

/// A declared kind's name, `module/name`: lower-case letters, digits, `_` and `-` on each side of
/// one `/`. Kept inline, so a `Kind` stays a plain value.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct KindName {
    len: u8,
    bytes: [u8; LONGEST_KIND],
}

impl KindName {
    /// The least possible `KindName` (lower bound for `BTreeSet` range scans of `Kind::Declared`).
    const MIN: KindName = KindName { len: 0, bytes: [0; LONGEST_KIND] };

    /// `s` as a declared kind's name, if it is one.
    pub fn new(s: &str) -> Option<KindName> {
        let (ns, name) = s.split_once('/')?;
        let part = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-');
        if s.len() > LONGEST_KIND || !part(ns) || !part(name) {
            return None;
        }
        let mut bytes = [0u8; LONGEST_KIND];
        bytes[..s.len()].copy_from_slice(s.as_bytes());
        Some(KindName { len: s.len() as u8, bytes })
    }

    /// `name` declared by `namespace` (a module's name, or `world`): a bare name, not one of the
    /// engine's, or refused, and why.
    pub fn declared_by(namespace: &str, name: &str) -> std::result::Result<KindName, String> {
        if Kind::is_engine_name(name) {
            return Err(format!("`{name}` is a relation only the engine writes"));
        }
        if name.contains('/') {
            return Err(format!("`{name}` names another's relation: a kind is declared by its bare name, `{namespace}/` put before it"));
        }
        KindName::new(&format!("{namespace}/{name}"))
            .ok_or_else(|| format!("`{namespace}/{name}` is not a relation's name (lower-case letters, digits, `_` and `-`, at most {LONGEST_KIND} bytes)"))
    }

    pub fn as_str(&self) -> &str {
        // Made only from a `&str` checked to be ASCII.
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }

    /// Who declared it: a module's name, or `world`.
    pub fn namespace(&self) -> &str {
        self.as_str().split_once('/').map_or("", |(ns, _)| ns)
    }
}

impl std::fmt::Debug for KindName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

impl std::fmt::Display for KindName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Which sorts of node a declared kind's end may be, one bit each.
pub struct Ends;

impl Ends {
    pub const ELEMENT: u8 = 1;
    /// An area's own solid object (the pond's raft).
    pub const OBJECT: u8 = 2;
    /// A player, as whatever character they are.
    pub const CHARACTER: u8 = 4;
    pub const TERRAIN: u8 = 8;
    pub const ALL: u8 = 15;
    const NAMES: [(u8, &'static str); 4] = [(Ends::ELEMENT, "element"), (Ends::OBJECT, "object"), (Ends::CHARACTER, "character"), (Ends::TERRAIN, "terrain")];

    /// The sort of `node`, or 0 if no declared kind may join it.
    pub fn of(node: &Node) -> u8 {
        match node {
            Node::Element(_) => Ends::ELEMENT,
            Node::Object(..) => Ends::OBJECT,
            Node::Player(_) => Ends::CHARACTER,
            Node::Terrain => Ends::TERRAIN,
            _ => 0,
        }
    }

    pub fn to_token(bits: u8) -> String {
        Ends::NAMES.iter().filter(|(b, _)| bits & b != 0).map(|(_, n)| *n).collect::<Vec<_>>().join(",")
    }

    pub fn from_token(s: &str) -> Option<u8> {
        let mut bits = 0;
        for part in s.split(',') {
            bits |= Ends::NAMES.iter().find(|(_, n)| *n == part)?.0;
        }
        Some(bits)
    }

    /// In words: "an element or an area's object".
    pub fn words(bits: u8) -> String {
        let w: Vec<&str> = [(Ends::ELEMENT, "an element"), (Ends::OBJECT, "an area's object"), (Ends::CHARACTER, "a character"), (Ends::TERRAIN, "the terrain")]
            .iter()
            .filter(|(b, _)| bits & b != 0)
            .map(|(_, n)| *n)
            .collect();
        w.join(" or ")
    }
}

/// How many of a declared kind an end may have.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cardinality {
    Many,
    /// Each `from` relates so to one `to` at most (a rope tied to one thing).
    OnePerFrom,
    /// Each `to` is related so by one `from` at most (a lantern powered by one crank).
    OnePerTo,
    /// Both.
    OneToOne,
}

/// What becomes of a declared relation when one of its ends is cut apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnCut {
    /// It ends (a rope cut through no longer tethers).
    Ends,
    /// Each piece keeps it (only for kinds of `many`).
    Each,
    /// The piece holding its anchor on that end keeps it (a crank's socket); with no anchor given
    /// for that end, it ends.
    Anchor,
}

/// Whether a declared relation lasts when one of its ends is taken away, or moved by an action (not
/// carried along by it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lasting {
    Ends,
    /// It stays: on removal, as history (as `derived_from` does).
    Stays,
}

/// A kind declared by a module or a rule book (`WORLD_PLAN.md`, phase O): properties, not code. The
/// engine handles every declared kind by these answers alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Declaration {
    pub name: KindName,
    /// The sorts each end may be (`Ends`).
    pub from: u8,
    pub to: u8,
    pub cardinality: Cardinality,
    /// The `from` (an element) is held up by its `to`, as by `attached_to`.
    pub holds_up: bool,
    /// The `from` (an element) goes with its `to` when the one move moves it (phase P).
    pub moves_with: bool,
    /// No chain of it leads back where it began.
    pub acyclic: bool,
    pub on_cut: OnCut,
    pub on_remove: Lasting,
    pub on_move: Lasting,
    /// Its first number is the tie's length (metres, at least nought): what `moves_with` goes with
    /// its `to` only once farther from it than that, drawn back to it along the tie
    /// (`World::draw_tethers`); and it may then go with a character. Without it a tie is rigid.
    #[serde(default)]
    pub length: bool,
    /// How many numbers each relation of it carries (at most `MOST_VALUES`).
    pub values: u8,
}

impl Serialize for KindName {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for KindName {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<KindName, D::Error> {
        let s = String::deserialize(d)?;
        KindName::new(&s).ok_or_else(|| serde::de::Error::custom(format!("`{s}` is not a declared relation's name")))
    }
}

impl Declaration {
    /// A rigid, single-support tie that can carry a stable body anchor ID
    /// when its declaring element sits on a growing placement.
    pub fn mounts_at_anchor(&self) -> bool {
        self.from == Ends::ELEMENT && self.to == Ends::ELEMENT && self.cardinality == Cardinality::OnePerFrom
            && self.holds_up && self.moves_with && self.acyclic && !self.length && self.values == 1
            && self.on_cut == OnCut::Ends && self.on_move == Lasting::Ends && self.on_remove == Lasting::Ends
    }

    /// Whether its properties make sense together.
    pub fn check(&self) -> Result<()> {
        let n = self.name;
        let bare = n.as_str().split_once('/').map_or("", |(_, b)| b);
        if Kind::is_engine_name(bare) {
            bail!("`{n}`: `{bare}` is a relation only the engine writes");
        }
        if self.from & !Ends::ALL != 0 || self.to & !Ends::ALL != 0 || self.from == 0 || self.to == 0 {
            bail!("`{n}`: each end must be an element, an area's object, a character or the terrain");
        }
        if self.values as usize > MOST_VALUES {
            bail!("`{n}` carries {} numbers, more than the {MOST_VALUES} a relation may", self.values);
        }
        if (self.holds_up || self.moves_with) && self.from != Ends::ELEMENT {
            bail!("`{n}`: only an element is held up by, or moves with, what it relates to");
        }
        if self.holds_up && self.to & Ends::CHARACTER != 0 {
            bail!("`{n}`: a character holds nothing up");
        }
        if self.moves_with && self.to & !(Ends::ELEMENT | Ends::OBJECT | Ends::CHARACTER) != 0 {
            bail!("`{n}`: what moves with something moves with an element, an area's object or a character");
        }
        if self.moves_with && self.to & Ends::CHARACTER != 0 && !self.length {
            bail!("`{n}`: what moves with a character is drawn along by a tie of some length (`length`)");
        }
        if self.length && (!self.moves_with || self.values == 0) {
            bail!("`{n}`: a length is a tie's: its kind moves with, and its first number is the length");
        }
        if self.on_cut == OnCut::Each && self.cardinality != Cardinality::Many {
            bail!("`{n}`: only a kind of `many` may be kept by each piece of a cut");
        }
        Ok(())
    }

    /// The save's record: `relkind <name> from <ends> to <ends> <cardinality> [holds_up]
    /// [moves_with] [acyclic] [length] cut <ends|each|anchor> remove <ends|stays> move <ends|stays> values <n>`.
    pub fn to_record(&self) -> String {
        let mut s = format!("relkind {} from {} to {} {}", self.name, Ends::to_token(self.from), Ends::to_token(self.to), cardinality_name(self.cardinality));
        for (on, word) in [(self.holds_up, "holds_up"), (self.moves_with, "moves_with"), (self.acyclic, "acyclic"), (self.length, "length")] {
            if on {
                s.push(' ');
                s.push_str(word);
            }
        }
        let lasting = |l: Lasting| if l == Lasting::Ends { "ends" } else { "stays" };
        let cut = match self.on_cut {
            OnCut::Ends => "ends",
            OnCut::Each => "each",
            OnCut::Anchor => "anchor",
        };
        s.push_str(&format!(" cut {cut} remove {} move {} values {}", lasting(self.on_remove), lasting(self.on_move), self.values));
        s
    }

    pub fn parse_record(line: &str, line_no: usize) -> Result<Declaration> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        let bad = || format_err!("line {line_no}: expected `relkind <module/name> from <ends> to <ends> <cardinality> [holds_up] [moves_with] [acyclic] [length] cut <how> remove <how> move <how> values <n>`, got `{line}`");
        if tok.len() < 15 || tok[0] != "relkind" || tok[2] != "from" || tok[4] != "to" {
            return Err(bad());
        }
        let name = match KindName::new(tok[1]) {
            Some(n) if !Kind::is_engine_name(tok[1]) => n,
            _ => bail!("line {line_no}: `{}` is not a declared relation's name", tok[1]),
        };
        let ends = |s: &str| Ends::from_token(s).ok_or_else(|| format_err!("line {line_no}: `{s}` is not a list of ends (element, object, character, terrain)"));
        let (from, to) = (ends(tok[3])?, ends(tok[5])?);
        let cardinality = cardinality_from(tok[6]).ok_or_else(|| format_err!("line {line_no}: `{}` is not a cardinality (many, one_per_from, one_per_to, one_to_one)", tok[6]))?;
        let mut d = Declaration { name, from, to, cardinality, holds_up: false, moves_with: false, acyclic: false, on_cut: OnCut::Ends, on_remove: Lasting::Ends, on_move: Lasting::Ends, length: false, values: 0 };
        let mut rest = &tok[7..];
        while let [flag, more @ ..] = rest {
            match *flag {
                "holds_up" => d.holds_up = true,
                "moves_with" => d.moves_with = true,
                "acyclic" => d.acyclic = true,
                "length" => d.length = true,
                _ => break,
            }
            rest = more;
        }
        let lasting = |s: &str| match s {
            "ends" => Ok(Lasting::Ends),
            "stays" => Ok(Lasting::Stays),
            _ => Err(format_err!("line {line_no}: `{s}` is not `ends` or `stays`")),
        };
        match rest {
            ["cut", cut, "remove", rm, "move", mv, "values", n] => {
                d.on_cut = match *cut {
                    "ends" => OnCut::Ends,
                    "each" => OnCut::Each,
                    "anchor" => OnCut::Anchor,
                    s => bail!("line {line_no}: `{s}` is not `ends`, `each` or `anchor`"),
                };
                d.on_remove = lasting(rm)?;
                d.on_move = lasting(mv)?;
                d.values = n.parse().map_err(|e| format_err!("line {line_no}: bad count of values `{n}`: {e}"))?;
            }
            _ => return Err(bad()),
        }
        d.check().map_err(|e| format_err!("line {line_no}: {e}"))?;
        Ok(d)
    }
}

pub fn cardinality_name(c: Cardinality) -> &'static str {
    match c {
        Cardinality::Many => "many",
        Cardinality::OnePerFrom => "one_per_from",
        Cardinality::OnePerTo => "one_per_to",
        Cardinality::OneToOne => "one_to_one",
    }
}

pub fn cardinality_from(s: &str) -> Option<Cardinality> {
    [Cardinality::Many, Cardinality::OnePerFrom, Cardinality::OnePerTo, Cardinality::OneToOne].into_iter().find(|c| cardinality_name(*c) == s)
}

/// What a declared relation carries: its numbers (as many as its kind declares), and where it is
/// fixed on each end that is an element, in that element's own frame (its anchor: the piece of a
/// cut holding it keeps the relation, if its kind says so).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Values {
    pub n: u8,
    pub v: [f32; MOST_VALUES],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_at: Option<[f32; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_at: Option<[f32; 3]>,
}

impl Values {
    /// `values` (at most `MOST_VALUES`, each finite) with the anchors given, or why not.
    pub fn new(values: &[f32], from_at: Option<[f32; 3]>, to_at: Option<[f32; 3]>) -> std::result::Result<Values, String> {
        if values.len() > MOST_VALUES {
            return Err(format!("{} numbers given, more than the {MOST_VALUES} a relation carries", values.len()));
        }
        let mut v = [0.0; MOST_VALUES];
        v[..values.len()].copy_from_slice(values);
        let out = Values { n: values.len() as u8, v, from_at, to_at };
        out.validate()?;
        Ok(out)
    }

    pub fn values(&self) -> &[f32] {
        &self.v[..(self.n as usize).min(MOST_VALUES)]
    }

    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.n as usize > MOST_VALUES || self.v[self.n as usize..].iter().any(|&x| x != 0.0) {
            return Err(format!("a relation carries at most {MOST_VALUES} numbers"));
        }
        let anchors = self.from_at.iter().chain(&self.to_at).flatten();
        if !self.values().iter().chain(anchors).all(|x| x.is_finite() && x.abs() <= 1e6) {
            return Err("a relation's numbers and anchors must be finite".into());
        }
        Ok(())
    }

    /// The plain data of a relation carrying `self`: none if it carries nothing.
    pub fn data(self) -> Data {
        if self.n == 0 && self.from_at.is_none() && self.to_at.is_none() { Data::None } else { Data::Declared(self) }
    }
}

/// What a relation carries beside its ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum Data {
    #[default]
    None,
    /// The plane a piece was cut along, facing away from the piece (the clip it carries).
    Cut(ClipPlane),
    /// Where an opening was measured: enough to measure it again (`site::SiteProbe`, unseen).
    Opening(Opening),
    /// Come apart without a single plane between the pieces (each keeps its own carve mask in `local_edits`).
    Split,
    /// Which of an element's seats (`seated_in`, phase M).
    Seat(u32),
    /// Which of an element's controls (`works`, phase M).
    Control(u32),
    /// Which hand holds it, and by which of its grips (`holds`, I5): their modules' own ids.
    Grip { hand: u16, grip: u16 },
    /// Which of the other's sockets it is in (`fitted_to`, I5).
    Socket(u16),
    /// A declared relation's numbers and anchors (phase O).
    Declared(Values),
}

impl Data {
    /// A declared relation's numbers and anchors (none for a relation carrying nothing).
    pub fn declared(&self) -> Values {
        match self {
            Data::Declared(v) => *v,
            _ => Values::default(),
        }
    }
}

/// An opening as it was pointed at when an element was fitted to it: a point of its wall, the way
/// out of that wall, and the height of whoever measured it.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    pub target: [f32; 3],
    pub normal: [f32; 3],
    pub size: f32,
}

impl Opening {
    pub fn validate(&self) -> Result<()> {
        if !self.target.iter().chain(&self.normal).all(|c| c.is_finite()) || !(self.size.is_finite() && self.size > 0.0) {
            bail!("an opening must be finite, with a size above nought, got {self:?}");
        }
        Ok(())
    }
}

/// One relation: `kind from → to`, with its data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relation {
    pub kind: Kind,
    pub from: Node,
    pub to: Node,
    #[serde(default, skip_serializing_if = "is_none_data")]
    pub data: Data,
}

fn is_none_data(d: &Data) -> bool {
    matches!(d, Data::None)
}

impl Relation {
    pub fn new(kind: Kind, from: Node, to: Node) -> Relation {
        Relation { kind, from, to, data: Data::None }
    }

    pub fn derived_from(piece: u32, original: u32, cut: ClipPlane) -> Relation {
        Relation { kind: Kind::DerivedFrom, from: Node::Element(piece), to: Node::Element(original), data: Data::Cut(cut) }
    }

    pub fn derived_from_split(piece: u32, original: u32) -> Relation {
        Relation { kind: Kind::DerivedFrom, from: Node::Element(piece), to: Node::Element(original), data: Data::Split }
    }

    pub fn rests_on(a: u32, b: Node) -> Relation {
        Relation::new(Kind::RestsOn, Node::Element(a), b)
    }

    pub fn owned_by(id: u32, player: &str) -> Relation {
        Relation::new(Kind::OwnedBy, Node::Element(id), Node::Player(player.to_string()))
    }

    pub fn attached_to(a: u32, host: Node) -> Relation {
        Relation::new(Kind::AttachedTo, Node::Element(a), host)
    }

    pub fn fills(a: u32, host: Node, opening: Opening) -> Relation {
        Relation { kind: Kind::Fills, from: Node::Element(a), to: host, data: Data::Opening(opening) }
    }

    pub fn carved_into(edit: u32, what: Node) -> Relation {
        Relation::new(Kind::CarvedInto, Node::Edit(edit), what)
    }

    pub fn flooded_by(water: u32, edit: u32) -> Relation {
        Relation::new(Kind::FloodedBy, Node::Water(water), Node::Edit(edit))
    }

    pub fn uprooted(id: u32) -> Relation {
        Relation::new(Kind::Uprooted, Node::Element(id), Node::Terrain)
    }

    pub fn seated_in(player: &str, id: u32, seat: u32) -> Relation {
        Relation { kind: Kind::SeatedIn, from: Node::Player(player.to_string()), to: Node::Element(id), data: Data::Seat(seat) }
    }

    pub fn works(player: &str, id: u32, control: u32) -> Relation {
        Relation { kind: Kind::Works, from: Node::Player(player.to_string()), to: Node::Element(id), data: Data::Control(control) }
    }

    pub fn holds(player: &str, id: u32, hand: u16, grip: u16) -> Relation {
        Relation { kind: Kind::Holds, from: Node::Player(player.to_string()), to: Node::Element(id), data: Data::Grip { hand, grip } }
    }

    pub fn fitted_to(id: u32, host: u32, socket: u16) -> Relation {
        Relation { kind: Kind::FittedTo, from: Node::Element(id), to: Node::Element(host), data: Data::Socket(socket) }
    }

    pub fn turns(driver: u32, driven: u32) -> Relation {
        Relation::new(Kind::Turns, Node::Element(driver), Node::Element(driven))
    }

    pub fn plays_as(player: &str, module: &str) -> Relation {
        Relation::new(Kind::PlaysAs, Node::Player(player.to_string()), Node::Character(module.to_string()))
    }

    fn key(&self) -> (Kind, Node, Node) {
        (self.kind, self.from.clone(), self.to.clone())
    }

    pub fn validate(&self) -> Result<()> {
        if !self.kind.joins(&self.from, &self.to) {
            bail!("a `{}` relation cannot join {} to {}", self.kind.name(), self.from, self.to);
        }
        match (self.kind, self.data) {
            (Kind::DerivedFrom, Data::Cut(c)) => c.validate(),
            (Kind::DerivedFrom, Data::Split) => Ok(()),
            (Kind::DerivedFrom, _) => bail!("a `derived_from` relation needs its cut or `split`"),
            (Kind::Fills, Data::Opening(o)) => o.validate(),
            (Kind::Fills, _) => bail!("a `fills` relation needs its opening"),
            (Kind::SeatedIn, Data::Seat(_)) | (Kind::Works, Data::Control(_)) => Ok(()),
            (Kind::Holds, Data::Grip { hand, grip }) if hand != 0 && grip != 0 => Ok(()),
            (Kind::FittedTo, Data::Socket(k)) if k != 0 => Ok(()),
            (Kind::Holds, _) => bail!("a `holds` relation needs its hand and its grip"),
            (Kind::FittedTo, _) => bail!("a `fitted_to` relation needs its socket"),
            (Kind::SeatedIn, _) => bail!("a `seated_in` relation needs its seat"),
            (Kind::Works, _) => bail!("a `works` relation needs its control"),
            (Kind::Declared(_), Data::Declared(v)) => v.validate().map_err(|e| format_err!("`{}`: {e}", self.kind.name())),
            (_, Data::None) => Ok(()),
            (k, _) => bail!("a `{}` relation carries no data", k.name()),
        }
    }

    /// The save's record: `rel <kind> <from> <to> [data]`.
    pub fn to_record(&self) -> String {
        let mut s = format!("rel {} {} {}", self.kind.name(), self.from.to_token(), self.to.to_token());
        match self.data {
            Data::None => {}
            Data::Cut(c) => s.push_str(&format!(" clip {} {} {} {}", c.normal[0], c.normal[1], c.normal[2], c.offset)),
            Data::Opening(o) => {
                let [t, n] = [o.target, o.normal];
                s.push_str(&format!(" opening {} {} {} normal {} {} {} size {}", t[0], t[1], t[2], n[0], n[1], n[2], o.size));
            }
            Data::Split => s.push_str(" split"),
            Data::Seat(k) => s.push_str(&format!(" seat {k}")),
            Data::Control(k) => s.push_str(&format!(" control {k}")),
            Data::Grip { hand, grip } => s.push_str(&format!(" hand {hand} grip {grip}")),
            Data::Socket(k) => s.push_str(&format!(" socket {k}")),
            Data::Declared(v) => {
                if v.n > 0 {
                    s.push_str(" values");
                    for x in v.values() {
                        s.push_str(&format!(" {x}"));
                    }
                }
                for (word, at) in [("from_at", v.from_at), ("to_at", v.to_at)] {
                    if let Some(a) = at {
                        s.push_str(&format!(" {word} {} {} {}", a[0], a[1], a[2]));
                    }
                }
            }
        }
        s
    }

    pub fn parse_record(line: &str, line_no: usize) -> Result<Relation> {
        let tok: Vec<&str> = line.split_whitespace().collect();
        if tok.len() < 4 || tok[0] != "rel" {
            bail!("line {line_no}: expected `rel <kind> <from> <to> [data]`, got `{line}`");
        }
        let kind = Kind::from_name(tok[1]).ok_or_else(|| format_err!("line {line_no}: unknown relation `{}`", tok[1]))?;
        let node = |s: &str| Node::from_token(s).ok_or_else(|| format_err!("line {line_no}: `{s}` is not a node (an element id, `terrain`, or `@player`)"));
        let (from, to) = (node(tok[2])?, node(tok[3])?);
        let f = |s: &str| s.parse::<f32>().map_err(|e| format_err!("line {line_no}: bad number `{s}`: {e}"));
        let data = match &tok[4..] {
            [] => Data::None,
            ["clip", nx, ny, nz, off] => Data::Cut(ClipPlane { normal: [f(nx)?, f(ny)?, f(nz)?], offset: f(off)? }),
            ["opening", tx, ty, tz, "normal", nx, ny, nz, "size", size] => {
                Data::Opening(Opening { target: [f(tx)?, f(ty)?, f(tz)?], normal: [f(nx)?, f(ny)?, f(nz)?], size: f(size)? })
            }
            ["split"] => Data::Split,
            ["seat", k] => Data::Seat(k.parse().map_err(|e| format_err!("line {line_no}: bad seat `{k}`: {e}"))?),
            ["control", k] => Data::Control(k.parse().map_err(|e| format_err!("line {line_no}: bad control `{k}`: {e}"))?),
            ["hand", h, "grip", g] => {
                let id = |s: &str| s.parse::<u16>().map_err(|e| format_err!("line {line_no}: bad id `{s}`: {e}"));
                Data::Grip { hand: id(h)?, grip: id(g)? }
            }
            ["socket", k] => Data::Socket(k.parse().map_err(|e| format_err!("line {line_no}: bad socket `{k}`: {e}"))?),
            rest if matches!(kind, Kind::Declared(_)) => {
                let (mut values, mut from_at, mut to_at) = (Vec::new(), None, None);
                let mut rest = rest;
                while let [word, more @ ..] = rest {
                    match (*word, more) {
                        ("values", more) => {
                            let n = more.iter().take_while(|t| t.parse::<f32>().is_ok()).count();
                            values = more[..n].iter().map(|t| f(t)).collect::<Result<_>>()?;
                            rest = &more[n..];
                        }
                        ("from_at" | "to_at", [x, y, z, more @ ..]) => {
                            let at = Some([f(x)?, f(y)?, f(z)?]);
                            if *word == "from_at" { from_at = at } else { to_at = at }
                            rest = more;
                        }
                        _ => bail!("line {line_no}: unknown relation data `{}`", rest.join(" ")),
                    }
                }
                Values::new(&values, from_at, to_at).map_err(|e| format_err!("line {line_no}: {e}"))?.data()
            }
            rest => bail!("line {line_no}: unknown relation data `{}`", rest.join(" ")),
        };
        let rel = Relation { kind, from, to, data };
        rel.validate().map_err(|e| format_err!("line {line_no}: {e}"))?;
        Ok(rel)
    }
}

impl std::fmt::Display for Relation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let verb = match self.kind {
            Kind::Declared(n) => return write!(f, "{} {n} {}", self.from, self.to),
            Kind::DerivedFrom => "was cut from",
            Kind::RestsOn => "rests on",
            Kind::OwnedBy => "is owned by",
            Kind::AttachedTo => "is attached to",
            Kind::Fills => "fills an opening in",
            Kind::CarvedInto => "carved into",
            Kind::FloodedBy => "came in through",
            Kind::Uprooted => "no longer has its roots in",
            Kind::PlaysAs => "plays as",
            Kind::SeatedIn => "sits in",
            Kind::Works => "works",
            Kind::Holds => "holds",
            Kind::FittedTo => "is fitted to",
            Kind::Turns => "turns",
        };
        write!(f, "{} {verb} {}", self.from, self.to)
    }
}

/// What an action did to the graph: relations added and removed, in the order it did them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphDelta {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub added: Vec<Relation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<Relation>,
}

impl GraphDelta {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// Combines `other` (made after `self`) into `self`, cancelling opposite edits.
    pub(crate) fn extend(&mut self, other: GraphDelta) {
        for rel in other.added {
            self.note_added(rel);
        }
        for rel in other.removed {
            self.note_removed(rel);
        }
    }

    /// Records `rel` added: if it was removed earlier in the same delta, the two cancel.
    fn note_added(&mut self, rel: Relation) {
        if let Some(i) = self.removed.iter().position(|r| *r == rel) {
            self.removed.remove(i);
        } else {
            self.added.push(rel);
        }
    }

    fn note_removed(&mut self, rel: Relation) {
        if let Some(i) = self.added.iter().position(|r| *r == rel) {
            self.added.remove(i);
        } else {
            self.removed.push(rel);
        }
    }

    /// The terrain's edits in it renumbered by `to` (`Graph::renumber_edits`); what names an edit
    /// `to` takes away is dropped.
    pub fn renumber_edits(&mut self, to: &dyn Fn(u32) -> Option<u32>) {
        for list in [&mut self.added, &mut self.removed] {
            *list = std::mem::take(list)
                .into_iter()
                .filter_map(|r| {
                    let (from, to_node) = (r.from.clone().renumbered(to)?, r.to.clone().renumbered(to)?);
                    Some(Relation { from, to: to_node, ..r })
                })
                .collect();
        }
    }

    /// The elements it names (either end of a relation added or taken away), in order, once each.
    pub fn elements(&self) -> Vec<u32> {
        let mut out: Vec<u32> = self.added.iter().chain(&self.removed).flat_map(|r| [r.from.clone().element(), r.to.clone().element()]).flatten().collect();
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// The world graph: relations by `(kind, from, to)`, and the kinds declared (phase O).
///
/// Each question about one node reads only the relations that end on it (`WORLD_PLAN.md`, "the
/// graph asks only about what an action touches"): beside the relations, by `(kind, from, to)`,
/// they are kept by `(from, kind, to)` (`out`) and by `(to, kind, from)` (`into`), all three
/// changed together by `put` and `take`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Graph {
    relations: BTreeMap<(Kind, Node, Node), Data>,
    /// The relations by their `from`: `(from, kind, to)`.
    out: BTreeSet<(Node, Kind, Node)>,
    /// The relations by their `to`: `(to, kind, from)`.
    into: BTreeSet<(Node, Kind, Node)>,
    /// How many of the relations are of a declared kind.
    declared: usize,
    kinds: BTreeMap<KindName, Declaration>,
    /// Counts changes to declared relations, so elements are shown theirs again only after one.
    declared_revision: Revision,
}

/// Counts a relation an index read (in tests, which ask how many a question reads); always true.
fn read() -> bool {
    #[cfg(test)]
    tests::READ.with(|n| n.set(n.get() + 1));
    true
}

/// A count of changes, not part of what a graph is: two graphs alike are equal however they came
/// to be.
#[derive(Clone, Copy, Debug, Default)]
struct Revision(u64);

impl PartialEq for Revision {
    fn eq(&self, _: &Revision) -> bool {
        true
    }
}

impl Graph {
    pub fn new() -> Graph {
        Graph::default()
    }

    /// The graph of the kinds declared `kinds` and `relations`, each checked (a declared relation
    /// against its declaration, and the declaration's laws: `Graph::admits`).
    pub fn from_save(kinds: impl IntoIterator<Item = Declaration>, relations: impl IntoIterator<Item = Relation>) -> Result<Graph> {
        let mut g = Graph::new();
        for d in kinds {
            g.declare(d)?;
        }
        let relations: Vec<Relation> = relations.into_iter().collect();
        for rel in &relations {
            rel.validate()?;
            g.check(rel)?;
            if g.put(rel.key(), rel.data).is_some() {
                bail!("relation `{}` given twice", rel.to_record());
            }
        }
        for rel in relations.iter().filter(|r| matches!(r.kind, Kind::Declared(_))) {
            g.take(&rel.key());
            g.admits(rel)?;
            g.put(rel.key(), rel.data);
        }
        Ok(g)
    }

    /// Keeps the relation `key` with `data`, in every index: the data it had, if it was there.
    fn put(&mut self, key: (Kind, Node, Node), data: Data) -> Option<Data> {
        match self.relations.entry(key) {
            Entry::Occupied(mut had) => Some(had.insert(data)),
            Entry::Vacant(new) => {
                let (kind, from, to) = new.key();
                self.out.insert((from.clone(), *kind, to.clone()));
                self.into.insert((to.clone(), *kind, from.clone()));
                self.declared += usize::from(matches!(kind, Kind::Declared(_)));
                new.insert(data);
                None
            }
        }
    }

    /// Takes the relation `key` out of every index: its data, if it was there.
    fn take(&mut self, key: &(Kind, Node, Node)) -> Option<Data> {
        let data = self.relations.remove(key)?;
        let (kind, from, to) = key;
        self.out.remove(&(from.clone(), *kind, to.clone()));
        self.into.remove(&(to.clone(), *kind, from.clone()));
        self.declared -= usize::from(matches!(kind, Kind::Declared(_)));
        Some(data)
    }

    /// The relation `kind` from `from` to `to`, if there is one.
    pub fn get(&self, kind: Kind, from: &Node, to: &Node) -> Option<Relation> {
        let key = (kind, from.clone(), to.clone());
        self.relations.get(&key).map(|data| Relation { kind, from: key.1, to: key.2, data: *data })
    }

    /// The relation `kind` from `from` to `to`, which an index names, so the graph keeps it.
    fn kept(&self, kind: Kind, from: &Node, to: &Node) -> Relation {
        self.get(kind, from, to).expect("an index names only relations the graph keeps")
    }

    /// The least `Kind` in `Ord` order (range-scan lower bound).
    const FIRST: Kind = Kind::DerivedFrom;
    /// The least `Node` in `Ord` order (range-scan lower bound).
    const FIRST_NODE: Node = Node::Terrain;

    /// Relations of `kind`, in order.
    pub fn of_kind(&self, kind: Kind) -> impl Iterator<Item = Relation> + '_ {
        self.relations
            .range((kind, Self::FIRST_NODE, Self::FIRST_NODE)..)
            .take_while(move |((k, _, _), _)| read() && *k == kind)
            .map(|((kind, from, to), data)| Relation { kind: *kind, from: from.clone(), to: to.clone(), data: *data })
    }

    /// Relations of the kinds `keep` takes, in order: the engine's kinds, then the declared ones.
    pub fn of_kinds<'a>(&'a self, keep: impl Fn(Kind) -> bool + 'a) -> impl Iterator<Item = Relation> + 'a {
        let declared = self.kinds.keys().map(|n| Kind::Declared(*n));
        Kind::ALL.into_iter().chain(declared).filter(move |k| keep(*k)).flat_map(|k| self.of_kind(k))
    }

    /// Relations from `node`, of any kind, in order.
    pub fn out_of<'a>(&'a self, node: &'a Node) -> impl Iterator<Item = Relation> + 'a {
        self.out
            .range((node.clone(), Self::FIRST, Self::FIRST_NODE)..)
            .take_while(move |(from, _, _)| read() && from == node)
            .map(move |(from, kind, to)| self.kept(*kind, from, to))
    }

    /// Relations to `node`, of any kind, in order.
    pub fn into_node<'a>(&'a self, node: &'a Node) -> impl Iterator<Item = Relation> + 'a {
        self.into
            .range((node.clone(), Self::FIRST, Self::FIRST_NODE)..)
            .take_while(move |(to, _, _)| read() && to == node)
            .map(move |(to, kind, from)| self.kept(*kind, from, to))
    }

    /// Relations `node` is an end of, in order (by kind, then from, then to), each once.
    pub fn touching(&self, node: &Node) -> Vec<Relation> {
        let mut out: Vec<Relation> = self.out_of(node).chain(self.into_node(node).filter(|r| r.from != *node)).collect();
        out.sort_by(|a, b| (a.kind, &a.from, &a.to).cmp(&(b.kind, &b.from, &b.to)));
        out
    }

    /// Declares `d`: a kind declared already must be declared the same.
    pub fn declare(&mut self, d: Declaration) -> Result<()> {
        d.check()?;
        match self.kinds.get(&d.name) {
            Some(had) if *had == d => Ok(()),
            Some(had) => bail!("`{}` is declared already, otherwise: `{}`, not `{}`", d.name, had.to_record(), d.to_record()),
            None if self.kinds.len() >= MOST_KINDS => bail!("a world may have {MOST_KINDS} kinds of relation declared, no more"),
            None => {
                self.kinds.insert(d.name, d);
                Ok(())
            }
        }
    }

    /// The kinds declared, in order.
    pub fn kinds(&self) -> impl Iterator<Item = &Declaration> {
        self.kinds.values()
    }

    pub fn declaration(&self, kind: Kind) -> Option<&Declaration> {
        kind.declared().and_then(|n| self.kinds.get(&n))
    }

    /// Whether `rel` keeps its kind's declaration: declared, its ends of the sorts it says, as many
    /// numbers as it says. (Engine kinds: `Relation::validate`.)
    pub fn check(&self, rel: &Relation) -> Result<()> {
        let Kind::Declared(name) = rel.kind else { return Ok(()) };
        let Some(d) = self.kinds.get(&name) else { bail!("`{name}` is not a declared kind of relation") };
        for (end, may, which) in [(&rel.from, d.from, "from"), (&rel.to, d.to, "to")] {
            if Ends::of(end) & may == 0 {
                bail!("`{name}` relates {} to {}: its {which} cannot be {end}", Ends::words(d.from), Ends::words(d.to));
            }
        }
        let v = rel.data.declared();
        if !matches!(rel.data, Data::None | Data::Declared(_)) {
            bail!("`{name}` carries numbers and anchors, no other data");
        }
        if v.n != d.values {
            bail!("`{name}` carries {} numbers, not {}", d.values, v.n);
        }
        if d.length && !(v.values()[0].is_finite() && v.values()[0] >= 0.0) {
            bail!("`{name}`: its length ({}) is less than nought", v.values()[0]);
        }
        for (at, end) in [(v.from_at, &rel.from), (v.to_at, &rel.to)] {
            if at.is_some() && !matches!(end, Node::Element(_)) {
                bail!("`{name}`: only an element's end has an anchor");
            }
        }
        Ok(())
    }

    /// Whether `rel` (declared) may be added: kept by its declaration (`check`), its cardinality,
    /// and, if acyclic, leading back to none of its ends; a relation of the same kind and ends is
    /// not counted (it would be replaced).
    pub fn admits(&self, rel: &Relation) -> Result<()> {
        self.check(rel)?;
        let Some(d) = self.declaration(rel.kind) else { return Ok(()) };
        let same = |r: &Relation| r.kind == rel.kind && !(r.from == rel.from && r.to == rel.to);
        let one_from = matches!(d.cardinality, Cardinality::OnePerFrom | Cardinality::OneToOne);
        let one_to = matches!(d.cardinality, Cardinality::OnePerTo | Cardinality::OneToOne);
        if one_from && let Some(r) = self.from_node(rel.kind, &rel.from).find(|r| same(r)) {
            bail!("{} {} {} already, and only one", r.from, d.name, r.to);
        }
        if one_to && let Some(r) = self.to_node(rel.kind, &rel.to).find(|r| same(r)) {
            bail!("{} {} {} already, and only one may", r.from, d.name, r.to);
        }
        if d.acyclic {
            // Does a chain of it lead from `to` back to `from`?
            let mut seen = std::collections::BTreeSet::from([rel.to.clone()]);
            let mut next = vec![rel.to.clone()];
            while let Some(n) = next.pop() {
                if n == rel.from {
                    bail!("`{}` may not lead back where it began: {} already leads to {} through it", d.name, rel.to, rel.from);
                }
                for r in self.from_node(rel.kind, &n).filter(|r| same(r)) {
                    if seen.insert(r.to.clone()) {
                        next.push(r.to);
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether the `from` of `kind` is held up by its `to`.
    pub fn holds_up(&self, kind: Kind) -> bool {
        match kind {
            Kind::Declared(_) => self.declaration(kind).is_some_and(|d| d.holds_up),
            k => k.holds_up(),
        }
    }

    /// Whether the `from` of `kind` goes with its `to` when the one move moves it.
    pub fn moves_with(&self, kind: Kind) -> bool {
        self.declaration(kind).is_some_and(|d| d.moves_with)
    }

    /// The declared relations `node` is an end of, in order: reads only `Kind::Declared` entries
    /// touching `node` (never scanning `RestsOn` or other engine relations on high-degree nodes
    /// such as `Node::Terrain`).
    pub fn declared_of(&self, node: &Node) -> impl Iterator<Item = Relation> + use<> {
        let start = (node.clone(), Kind::Declared(KindName::MIN), Self::FIRST_NODE);
        let out_dec = self
            .out
            .range(start.clone()..)
            .take_while(|(from, kind, _)| read() && from == node && matches!(kind, Kind::Declared(_)))
            .map(|(from, kind, to)| self.kept(*kind, from, to));
        let into_dec = self
            .into
            .range(start..)
            .take_while(|(to, kind, _)| read() && to == node && matches!(kind, Kind::Declared(_)))
            .filter(|(_, _, from)| from != node)
            .map(|(to, kind, from)| self.kept(*kind, from, to));
        let mut of: Vec<Relation> = out_dec.chain(into_dec).collect();
        of.sort_by(|a, b| (a.kind, &a.from, &a.to).cmp(&(b.kind, &b.from, &b.to)));
        of.into_iter()
    }

    /// The declared relations moving `node` ends (its kind's `on_move`).
    pub fn ended_by_moving(&self, node: &Node) -> Vec<Relation> {
        self.declared_of(node).filter(|r| self.declaration(r.kind).is_some_and(|d| d.on_move == Lasting::Ends)).collect()
    }

    /// How many declared relations there are.
    pub fn declared_len(&self) -> usize {
        self.declared
    }

    pub fn len(&self) -> usize {
        self.relations.len()
    }

    pub fn is_empty(&self) -> bool {
        self.relations.is_empty()
    }

    /// Every relation, in order (by kind, then from, then to).
    pub fn relations(&self) -> impl Iterator<Item = Relation> + '_ {
        self.relations.iter().filter(|_| read()).map(|((kind, from, to), data)| Relation { kind: *kind, from: from.clone(), to: to.clone(), data: *data })
    }

    pub fn contains(&self, rel: &Relation) -> bool {
        self.relations.get(&rel.key()) == Some(&rel.data)
    }

    /// How many times its declared relations changed (not saved, not compared).
    pub fn declared_revision(&self) -> u64 {
        self.declared_revision.0
    }

    /// Adds `rel` (replacing one of the same kind and ends), noting what changed in `delta`.
    pub fn add(&mut self, rel: Relation, delta: &mut GraphDelta) {
        if matches!(rel.kind, Kind::Declared(_)) {
            self.declared_revision.0 += 1;
        }
        match self.put(rel.key(), rel.data) {
            Some(old) if old == rel.data => return,
            Some(old) => delta.note_removed(Relation { data: old, ..rel.clone() }),
            None => {}
        }
        delta.note_added(rel);
    }

    /// Takes `rel` away (by kind and ends), noting it in `delta` if it was there.
    pub fn remove(&mut self, rel: &Relation, delta: &mut GraphDelta) {
        if let Some(data) = self.take(&rel.key()) {
            if matches!(rel.kind, Kind::Declared(_)) {
                self.declared_revision.0 += 1;
            }
            delta.note_removed(Relation { data, ..rel.clone() });
        }
    }

    /// The terrain's edits renumbered by `to` (`Node::Edit(i)` becomes `Edit(to(i))`, and goes where
    /// `to` gives `None`): an edit taken out from among the others (one player's undo, R1).
    pub fn renumber_edits(&mut self, to: &dyn Fn(u32) -> Option<u32>) {
        let relations = std::mem::take(&mut self.relations);
        self.out.clear();
        self.into.clear();
        self.declared = 0;
        for ((kind, from, to_node), data) in relations {
            let (Some(from), Some(to_node)) = (from.renumbered(to), to_node.renumbered(to)) else { continue };
            self.put((kind, from, to_node), data);
        }
    }

    /// Does `delta` again.
    pub fn redo(&mut self, delta: &GraphDelta, out: &mut GraphDelta) {
        for r in &delta.removed {
            self.remove(r, out);
        }
        for r in &delta.added {
            self.add(r.clone(), out);
        }
    }

    /// Undoes `delta`.
    pub fn undo(&mut self, delta: &GraphDelta, out: &mut GraphDelta) {
        for r in delta.added.iter().rev() {
            self.remove(r, out);
        }
        for r in delta.removed.iter().rev() {
            self.add(r.clone(), out);
        }
    }

    /// Relations of `kind` from `node`, in order.
    pub fn from_node<'a>(&'a self, kind: Kind, node: &'a Node) -> impl Iterator<Item = Relation> + 'a {
        self.relations
            .range((kind, node.clone(), Node::Terrain)..)
            .take_while(move |((k, from, _), _)| read() && *k == kind && from == node)
            .map(|((kind, from, to), data)| Relation { kind: *kind, from: from.clone(), to: to.clone(), data: *data })
    }

    /// Relations of `kind` to `node`, in order.
    pub fn to_node<'a>(&'a self, kind: Kind, node: &'a Node) -> impl Iterator<Item = Relation> + 'a {
        self.into
            .range((node.clone(), kind, Node::Terrain)..)
            .take_while(move |(to, k, _)| read() && to == node && *k == kind)
            .map(move |(to, kind, from)| self.kept(*kind, from, to))
    }

    /// Who owns the element `id`, if anyone.
    pub fn owner_of(&self, id: u32) -> Option<&str> {
        let from = Node::Element(id);
        self.relations.range((Kind::OwnedBy, from.clone(), Node::Terrain)..).take_while(|((k, f, _), _)| *k == Kind::OwnedBy && *f == from).find_map(|((_, _, to), _)| match to {
            Node::Player(p) => Some(p.as_str()),
            _ => None,
        })
    }

    /// The character module `player` currently plays as, if any.
    pub fn character_of(&self, player: &str) -> Option<&str> {
        let from = Node::Player(player.to_string());
        self.relations.range((Kind::PlaysAs, from.clone(), Node::Terrain)..).take_while(|((k, f, _), _)| *k == Kind::PlaysAs && *f == from).find_map(|((_, _, to), _)| match to {
            Node::Character(m) => Some(m.as_str()),
            _ => None,
        })
    }

    /// What the element `id` rests on, in order.
    pub fn supports_of(&self, id: u32) -> Vec<Node> {
        let from = Node::Element(id);
        self.from_node(Kind::RestsOn, &from).map(|r| r.to).collect()
    }

    /// What rests on the element `id`, in order.
    pub fn resting_on(&self, id: u32) -> Vec<u32> {
        let to = Node::Element(id);
        self.to_node(Kind::RestsOn, &to).filter_map(|r| r.from.element()).collect()
    }

    /// The element `piece` was cut from, and the cut.
    pub fn derived_from(&self, piece: u32) -> Option<(u32, ClipPlane)> {
        let from = Node::Element(piece);
        self.from_node(Kind::DerivedFrom, &from).find_map(|r| match (r.to, r.data) {
            (Node::Element(o), Data::Cut(c)) => Some((o, c)),
            _ => None,
        })
    }

    /// The element `piece` came from, whether by a plane (`Data::Cut`) or a component mask (`Data::Split`).
    pub fn parent_of(&self, piece: u32) -> Option<(u32, Data)> {
        let from = Node::Element(piece);
        self.from_node(Kind::DerivedFrom, &from).find_map(|r| match r.to {
            Node::Element(o) => Some((o, r.data)),
            _ => None,
        })
    }

    /// The pieces cut from `original`, in order.
    pub fn pieces_of(&self, original: u32) -> Vec<u32> {
        let to = Node::Element(original);
        self.to_node(Kind::DerivedFrom, &to).filter_map(|r| r.from.element()).collect()
    }

    /// The relations an element leaving the world takes with it: all its own, and everything held up
    /// by it or filling it (`rests_on`, `attached_to`, `fills` onto it). What is history stays: pieces
    /// cut from it keep their `derived_from`, edits that carved it their `carved_into`.
    /// A declared kind goes from either end as its `on_remove` says.
    pub fn leaving(&self, id: u32) -> Vec<Relation> {
        let node = Node::Element(id);
        self.touching(&node)
            .into_iter()
            .filter(|r| match self.declaration(r.kind) {
                Some(d) => (r.from == node || r.to == node) && d.on_remove == Lasting::Ends,
                None if matches!(r.kind, Kind::Declared(_)) => r.from == node || r.to == node,
                None => r.from == node || (r.to == node && (Graph::rests_on_host(r.kind) || matches!(r.kind, Kind::Holds | Kind::FittedTo | Kind::Turns))),
            })
            .collect()
    }

    /// Kinds that need their `to` where it is: they go when it moves or leaves.
    pub fn rests_on_host(kind: Kind) -> bool {
        matches!(kind, Kind::RestsOn | Kind::AttachedTo | Kind::Fills)
    }

    /// What the element `id` is attached to, in order.
    pub fn attached_of(&self, id: u32) -> Vec<Node> {
        let from = Node::Element(id);
        self.from_node(Kind::AttachedTo, &from).map(|r| r.to).collect()
    }

    /// What is attached to, or fills an opening in, `node`, in order.
    pub fn fixed_to(&self, node: &Node) -> Vec<Relation> {
        self.to_node(Kind::AttachedTo, node).chain(self.to_node(Kind::Fills, node)).collect()
    }

    /// What the terrain edit `edit` carved into.
    pub fn carved_by(&self, edit: u32) -> Vec<Node> {
        let from = Node::Edit(edit);
        self.from_node(Kind::CarvedInto, &from).map(|r| r.to).collect()
    }

    /// The edits that carved into `node`, in order.
    pub fn carves_into(&self, node: &Node) -> Vec<u32> {
        self.to_node(Kind::CarvedInto, node).filter_map(|r| match r.from {
            Node::Edit(i) => Some(i),
            _ => None,
        }).collect()
    }

    /// The carves that let water body `water` in.
    pub fn flooded_through(&self, water: u32) -> Vec<u32> {
        let from = Node::Water(water);
        self.from_node(Kind::FloodedBy, &from).filter_map(|r| match r.to {
            Node::Edit(i) => Some(i),
            _ => None,
        }).collect()
    }

    /// The save's `relkind` records, then its `rel` records, one a line.
    pub fn write_records(&self, out: &mut String) {
        for d in self.kinds() {
            out.push_str(&d.to_record());
            out.push('\n');
        }
        for r in self.relations() {
            out.push_str(&r.to_record());
            out.push('\n');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// Relations the indexes read on this thread (`read`).
        pub(super) static READ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    }

    /// How many relations `ask` reads, and what it answers.
    fn reads<T>(ask: impl FnOnce() -> T) -> (u64, T) {
        READ.with(|n| n.set(0));
        let answer = ask();
        (READ.with(|n| n.get()), answer)
    }

    /// Every question, asked of the indexes and of every relation in turn, answers alike, in order.
    fn answers_as_a_scan(g: &Graph) {
        let all: Vec<Relation> = g.relations().collect();
        let mut nodes: Vec<Node> = all.iter().flat_map(|r| [r.from.clone(), r.to.clone()]).collect();
        nodes.extend([Node::Element(999_999), Node::Player("nobody".into())]);
        nodes.sort();
        nodes.dedup();
        let kinds: Vec<Kind> = Kind::ALL.into_iter().chain(g.kinds().map(|d| Kind::Declared(d.name))).collect();
        let scan = |keep: &dyn Fn(&Relation) -> bool| all.iter().filter(|r| keep(r)).cloned().collect::<Vec<_>>();
        for n in &nodes {
            assert_eq!(g.out_of(n).collect::<Vec<_>>(), scan(&|r| r.from == *n), "out of {n}");
            assert_eq!(g.into_node(n).collect::<Vec<_>>(), scan(&|r| r.to == *n), "into {n}");
            assert_eq!(g.touching(n), scan(&|r| r.from == *n || r.to == *n), "touching {n}");
            assert_eq!(g.declared_of(n).collect::<Vec<_>>(), scan(&|r| matches!(r.kind, Kind::Declared(_)) && (r.from == *n || r.to == *n)), "declared of {n}");
            assert_eq!(g.fixed_to(n), scan(&|r| r.to == *n && matches!(r.kind, Kind::AttachedTo | Kind::Fills)), "fixed to {n}");
            for &k in &kinds {
                assert_eq!(g.from_node(k, n).collect::<Vec<_>>(), scan(&|r| r.kind == k && r.from == *n), "{} from {n}", k.name());
                assert_eq!(g.to_node(k, n).collect::<Vec<_>>(), scan(&|r| r.kind == k && r.to == *n), "{} to {n}", k.name());
            }
        }
        for &k in &kinds {
            assert_eq!(g.of_kind(k).collect::<Vec<_>>(), scan(&|r| r.kind == k), "of {}", k.name());
        }
        assert_eq!(g.of_kinds(|k| k.holds_up()).collect::<Vec<_>>(), scan(&|r| r.kind.holds_up()));
        assert_eq!(g.declared_len(), all.iter().filter(|r| matches!(r.kind, Kind::Declared(_))).count());
        let fresh = Graph::from_save(g.kinds().copied(), all.iter().cloned()).unwrap();
        assert_eq!((&fresh.out, &fresh.into), (&g.out, &g.into), "the indexes are what the relations make");
    }

    /// A graph of `elements` stacked in towers of ten, each owned, some carved into; its delta.
    fn stacks(elements: u32) -> (Graph, GraphDelta) {
        let (mut g, mut d) = (Graph::new(), GraphDelta::default());
        for id in 1..=elements {
            let under = if id % 10 == 1 { Node::Terrain } else { Node::Element(id - 1) };
            g.add(Relation::rests_on(id, under), &mut d);
            g.add(Relation::owned_by(id, ["ann", "bob", "cal"][id as usize % 3]), &mut d);
            if id % 7 == 0 {
                g.add(Relation::carved_into(id / 7, Node::Element(id)), &mut d);
            }
            if id % 10 == 5 {
                g.add(Relation::attached_to(id, Node::Element(id - 1)), &mut d);
            }
        }
        (g, d)
    }

    #[test]
    fn the_indexes_answer_as_every_relation_would() {
        let (mut g, d) = stacks(60);
        answers_as_a_scan(&g);
        // Taken away, replaced, renumbered, undone and done again: the indexes follow.
        let mut out = GraphDelta::default();
        g.remove(&Relation::rests_on(12, Node::Element(11)), &mut out);
        g.add(Relation::rests_on(12, Node::Terrain), &mut out);
        g.add(Relation::seated_in("ann", 30, 1), &mut out);
        g.add(Relation::works("ann", 30, 0), &mut out);
        answers_as_a_scan(&g);
        let mut renumbered = g.clone();
        renumbered.renumber_edits(&|i| (i != 3).then(|| if i > 3 { i - 1 } else { i }));
        answers_as_a_scan(&renumbered);
        g.undo(&out, &mut GraphDelta::default());
        answers_as_a_scan(&g);
        g.undo(&d, &mut GraphDelta::default());
        assert!(g.is_empty() && g.out.is_empty() && g.into.is_empty() && g.declared_len() == 0);
        g.redo(&d, &mut GraphDelta::default());
        answers_as_a_scan(&g);
    }

    #[test]
    fn a_question_reads_only_what_ends_on_its_node() {
        let (g, _) = stacks(5000);
        assert!(g.len() > 10_000, "{}", g.len());
        let mid = Node::Element(2005);
        // What it rests on and what rests on it, its owner, what is fixed to it, what it takes along.
        let (n, under) = reads(|| g.supports_of(2005));
        assert_eq!((under, n <= 2), (vec![Node::Element(2004)], true), "{n} read");
        let (n, over) = reads(|| g.resting_on(2005));
        assert_eq!((over, n <= 2), (vec![2006], true), "{n} read");
        let (n, fixed) = reads(|| g.fixed_to(&Node::Element(2004)));
        assert_eq!((fixed.len(), n <= 3), (1, true), "{n} read");
        let (n, leaving) = reads(|| g.leaving(2005));
        assert!(leaving.len() == 4 && n <= 8, "{} leaving, {n} read", leaving.len());
        let (n, of) = reads(|| g.touching(&mid).len());
        assert!(of == 4 && n <= 8, "{of} touching, {n} read");
        let (n, carves) = reads(|| g.carves_into(&Node::Element(2002)));
        assert!(carves == vec![286] && n <= 2, "{n} read");
        // A cycle check walks the chain it checks, not the world.
        let rope = KindName::new("test/rope").unwrap();
        let mut g = g;
        g.declare(Declaration {
            name: rope,
            from: Ends::ELEMENT,
            to: Ends::ELEMENT,
            cardinality: Cardinality::Many,
            holds_up: false,
            moves_with: false,
            acyclic: true,
            on_cut: OnCut::Ends,
            on_remove: Lasting::Ends,
            on_move: Lasting::Stays,
            length: false,
            values: 0,
        })
        .unwrap();
        let mut d = GraphDelta::default();
        for id in 1..=20 {
            g.add(Relation::new(Kind::Declared(rope), Node::Element(id), Node::Element(id + 1)), &mut d);
        }
        let back = Relation::new(Kind::Declared(rope), Node::Element(21), Node::Element(1));
        let (n, admitted) = reads(|| g.admits(&back));
        assert!(admitted.is_err() && n <= 60, "{n} read");
        // `declared_of(&Node::Terrain)` reads only declared relations touching Terrain, never the
        // 500 `RestsOn(_, Terrain)` edges.
        let stake = KindName::new("test/stake").unwrap();
        g.declare(Declaration {
            name: stake,
            from: Ends::ELEMENT,
            to: Ends::TERRAIN,
            cardinality: Cardinality::Many,
            holds_up: false,
            moves_with: false,
            acyclic: false,
            on_cut: OnCut::Ends,
            on_remove: Lasting::Ends,
            on_move: Lasting::Stays,
            length: false,
            values: 0,
        })
        .unwrap();
        g.add(Relation::new(Kind::Declared(stake), Node::Element(1), Node::Terrain), &mut d);
        let (n, dec) = reads(|| g.declared_of(&Node::Terrain).count());
        assert_eq!((dec, n <= 4), (1, true), "{dec} declared, {n} read");
        // `fixed_to(&Node::Terrain)` reads only AttachedTo/Fills, never the 500 RestsOn edges.
        let (n, fixed_terrain) = reads(|| g.fixed_to(&Node::Terrain).len());
        assert_eq!((fixed_terrain, n <= 2), (0, true), "{fixed_terrain} fixed, {n} read");
    }

    #[test]
    fn records_read_back_and_deltas_undo() {
        let plane = ClipPlane { normal: [0.0, 1.0, 0.0], offset: 0.9 };
        let opening = Opening { target: [1.0, 0.5, 2.0], normal: [0.0, 0.0, 1.0], size: 0.017 };
        let rels = [
            Relation::derived_from(3, 1, plane),
            Relation::rests_on(3, Node::Terrain),
            Relation::owned_by(3, "alice"),
            Relation::attached_to(4, Node::Element(3)),
            Relation::fills(4, Node::Element(3), opening),
            Relation::carved_into(0, Node::Element(3)),
            Relation::flooded_by(1, 0),
        ];
        for r in &rels {
            assert_eq!(&Relation::parse_record(&r.to_record(), 1).unwrap(), r);
        }
        let mut g = Graph::new();
        let mut d = GraphDelta::default();
        for r in &rels {
            g.add(r.clone(), &mut d);
        }
        assert_eq!(g.owner_of(3), Some("alice"));
        assert_eq!(g.supports_of(3), vec![Node::Terrain]);
        assert_eq!(g.derived_from(3), Some((1, plane)));
        assert_eq!(g.attached_of(4), vec![Node::Element(3)]);
        assert_eq!(g.carves_into(&Node::Element(3)), vec![0]);
        assert_eq!(g.flooded_through(1), vec![0]);
        assert_eq!(g.leaving(3).len(), 5, "its own three, and the door fixed to it");
        let mut undone = GraphDelta::default();
        g.undo(&d, &mut undone);
        assert!(g.is_empty());
        g.redo(&d, &mut GraphDelta::default());
        assert_eq!(g.len(), rels.len());
        assert!(Relation::parse_record("rel fills 4 3", 1).is_err(), "a fill names its opening");
        assert!(Relation::parse_record("rel flooded_by water:1 3", 1).is_err(), "water comes in through an edit");
        assert!(Relation::parse_record("rel rests_on 3 3", 1).is_err(), "nothing rests on itself");
        assert!(Relation::parse_record("rel owned_by 3 terrain", 1).is_err());
        assert!(Relation::parse_record("rel derived_from 3 1", 1).is_err(), "a piece names its cut");
        let split = Relation::derived_from_split(5, 3);
        assert_eq!(Relation::parse_record(&split.to_record(), 1).unwrap(), split);
        g.add(split, &mut GraphDelta::default());
        assert_eq!(g.parent_of(5), Some((3, Data::Split)));
    }
}

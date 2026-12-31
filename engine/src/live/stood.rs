//! Where each player last stood: written down as they leave the world (`Action::Depart`) and, of those
//! still in it, as it is saved, and kept in the save. Who comes back stands there again, as tall as
//! they were; where someone built meanwhile, or stands, as near to it as there is room.

use serde::{Deserialize, Serialize};

use super::World;
use crate::body::Body;
use crate::math::{self, Exact};
use crate::rules::tile_of_point;

/// Where a player stood, how they were turned and how tall they were.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Stood {
    pub feet: [f64; 3],
    pub yaw: f32,
    pub size: f32,
}

impl Stood {
    pub fn of(body: &Body) -> Stood {
        Stood { feet: body.feet, yaw: body.yaw, size: body.size }
    }

    /// Whether anyone can stand so.
    pub(crate) fn is_sound(&self) -> bool {
        self.feet.iter().all(|c| c.is_finite()) && self.yaw.is_finite() && (crate::SMALLEST..=crate::LARGEST).contains(&self.size)
    }
}

/// How far about where they stood room is looked for, in their heights, and in how many rings.
const LOOKED: f64 = 8.0;
const RINGS: u32 = 16;
/// How much higher or lower than they stood it is looked for there, in their heights, the nearest
/// first.
const HIGHER: [f64; 9] = [0.0, 0.25, -0.25, 0.5, -0.5, 1.0, -1.0, 2.0, -2.0];

impl World {
    /// Whatever the save says is in the hand of someone who is not in the world is put down where they
    /// stood, or back where they had it from, as when they leave: for whoever opens a world for others,
    /// before anyone comes.
    pub fn put_down_for_the_absent(&mut self) {
        let absent: Vec<String> = self.held.keys().filter(|p| !self.players.contains_key(*p)).cloned().collect();
        for who in absent {
            let there = self.stood.get(&who).copied().or_else(|| self.held.get(&who).map(|h| Stood { feet: h.from.pos.map(f64::from), yaw: 0.0, size: crate::SIZES[1].1 }));
            let Some(Stood { feet, yaw, size }) = there else { continue };
            let mut body = Body { feet, yaw, ..Body::of_size(size) };
            let _ = self.apply(super::Actor { id: &who, body: &mut body }, super::Action::Depart);
        }
    }

    /// Where `player` last stood, if they were ever in the world.
    pub fn stood(&self, player: &str) -> Option<&Stood> {
        self.stood.get(player)
    }

    /// Every player's, as a save keeps it: those in the world stand where they are.
    pub(super) fn all_stood(&self) -> Vec<(String, Stood)> {
        let mut all = self.stood.clone();
        all.extend(self.players.iter().map(|(p, b)| (p.clone(), Stood::of(b))));
        all.into_iter().collect()
    }

    /// `player`, come back: where they last stood, or as near to it as there is room for them. None if
    /// they were never here, or there is no room anywhere near.
    pub fn back_where_they_stood(&mut self, player: &str) -> Option<Body> {
        let last = *self.stood.get(player)?;
        self.as_near_as(player, last)
    }

    /// `player` standing as `last` says, or as near to it as there is room for them, if there is.
    pub fn as_near_as(&mut self, player: &str, last: Stood) -> Option<Body> {
        let mut body = Body { yaw: last.yaw, ..Body::of_size(last.size) };
        if let Some(c) = self.characters.get(player) {
            body.apply_character(&c.spec);
        }
        let size = f64::from(body.size);
        let mut places = vec![(0.0, last.feet)];
        for ring in 1..=RINGS {
            let off = LOOKED * size * f64::from(ring) / f64::from(RINGS);
            for way in 0..8u8 {
                let turned = f32::from(way) * std::f32::consts::FRAC_PI_4;
                let (x, z) = (off * f64::from(math::sin(turned)), off * f64::from(math::cos(turned)));
                places.extend(HIGHER.map(|up| (off * off + up * up * size * size, [last.feet[0] + x, last.feet[1] + up * size, last.feet[2] + z])));
            }
        }
        places.extend(HIGHER[1..].iter().map(|up| (up * up * size * size, [last.feet[0], last.feet[1] + up * size, last.feet[2]])));
        places.sort_by(|a, b| a.0.total_cmp(&b.0));
        places.into_iter().map(|(_, feet)| Body { feet, ..body.clone() }).find(|b| self.has_room_for(player, b))
    }

    /// Whether `player` could stand as `body` does: over land of the world, in no solid, and in no one
    /// else.
    fn has_room_for(&mut self, player: &str, body: &Body) -> bool {
        let tile = tile_of_point(body.feet.map(|c| c as f32));
        if self.atlas.land().is_none() && !self.tiles.is_empty() && !self.tiles.iter().any(|t| t.at == tile) {
            return false;
        }
        let meets = |o: &Body| {
            let (dx, dz) = (body.feet[0] - o.feet[0], body.feet[2] - o.feet[2]);
            let apart = f64::from(body.radius() + o.radius());
            dx * dx + dz * dz < apart * apart && (body.feet[1] - o.feet[1]).abs() < f64::from(body.size.most(o.size))
        };
        !self.players.iter().any(|(p, o)| p != player && meets(o)) && body.is_clear(&mut self.combined()).unwrap_or(false)
    }
}

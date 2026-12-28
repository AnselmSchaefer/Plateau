//! What players see and hear of each other beside the world itself (`WORLD_PLAN.md`, R6): the tool in
//! hand, where a brush or a thing to be placed is aimed, how what is carried is held, and what they
//! say. None of it is the world's: it changes nothing, is not kept, and if some is lost the next makes
//! up for it. So it goes by the server beside the lines, the latest only, and never waits for them.

use plateau_engine::Material;
use plateau_engine::edit::Shape;
use plateau_engine::physics::Tool;
use serde::{Deserialize, Serialize};

/// How far off, in metres, what a player says is heard.
pub const TALK_HEARD: f64 = 30.0;
/// The most characters said at once.
pub const MOST_SAID: usize = 200;
/// How much a player may say a second, and at once.
pub const SAID_A_SECOND: f32 = 1.0;
pub const SAID_AT_ONCE: f32 = 5.0;
/// The farthest from its player, in metres, that anything is shown.
const SHOWN_TO: f64 = 200.0;
/// The largest brush shown, and the largest thing (its scale).
const LARGEST: f32 = 100.0;

/// What a player has in hand, as the others are shown it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Showing {
    pub tool: Tool,
    pub doing: Doing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Doing {
    Nothing,
    /// A brush at `at`, to add `material`, or to carve.
    Sculpts { shape: Shape, at: [f32; 3], material: Option<Material> },
    /// An element of `module` about to be placed so, given `params` to fit where it goes.
    Places { module: String, pos: [f32; 3], rot: [f32; 4], scale: f32, params: Vec<f32> },
    /// What they carry, about to be set down so.
    Carries { pos: [f32; 3], rot: [f32; 4] },
}

impl Default for Showing {
    fn default() -> Showing {
        Showing { tool: Tool::Hands, doing: Doing::Nothing }
    }
}

impl Showing {
    /// Whether it can be shown: numbers that are numbers, of something no larger than there is, near
    /// its player, who stands at `feet`.
    pub fn is_sound(&self, feet: [f64; 3]) -> bool {
        let near = |p: &[f32; 3]| p.iter().zip(feet).all(|(c, f)| c.is_finite() && (f64::from(*c) - f).abs() <= SHOWN_TO);
        let turned = |r: &[f32; 4]| r.iter().all(|c| c.is_finite()) && (r.iter().map(|c| c * c).sum::<f32>() - 1.0).abs() < 0.01;
        match &self.doing {
            Doing::Nothing => true,
            Doing::Sculpts { shape, at, .. } => near(at) && shape.half_extents().iter().all(|h| *h > 0.0 && *h <= LARGEST),
            Doing::Places { module, pos, rot, scale, params } => {
                module.len() <= 256 && near(pos) && turned(rot) && *scale > 0.0 && *scale <= LARGEST && plateau_engine::wasm::check_params(params).is_ok()
            }
            Doing::Carries { pos, rot } => near(pos) && turned(rot),
        }
    }
}

/// What is said, as it is passed on: one line, not too long. None if nothing is left of it.
pub fn said(text: &str) -> Option<String> {
    // Nothing that is not seen: it could turn what stands after it about, or hide.
    let unseen = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let one_line: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !unseen(*c)).take(MOST_SAID).collect();
    let text = one_line.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Whether who stands at `there` hears who speaks at `here`.
pub fn hears(here: [f64; 3], there: [f64; 3]) -> bool {
    (0..3).map(|a| (here[a] - there[a]).powi(2)).sum::<f64>() <= TALK_HEARD * TALK_HEARD
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_shown_is() {
        let at = |doing| Showing { tool: Tool::All, doing }.is_sound([10.0, 0.0, 10.0]);
        let ball = |radius, x| Doing::Sculpts { shape: Shape::Sphere { radius }, at: [x, 0.0, 10.0], material: None };
        assert!(at(ball(0.5, 12.0)));
        assert!(!at(ball(f32::NAN, 12.0)) && !at(ball(0.0, 12.0)) && !at(ball(1e6, 12.0)), "no brush is so");
        assert!(!at(ball(0.5, f32::INFINITY)) && !at(ball(0.5, 5000.0)), "nor there");
        let log = |rot, scale| Doing::Places { module: "elements/modules/log.wasm".into(), pos: [10.0; 3], rot, scale, params: Vec::new() };
        assert!(at(log([0.0, 0.0, 0.0, 1.0], 1.0)));
        assert!(!at(log([0.0; 4], 1.0)) && !at(log([0.0, 0.0, 0.0, 1.0], -1.0)));
    }

    #[test]
    fn what_is_said_is_one_line() {
        assert_eq!(said("  hello\nthere\u{202e} \u{7}").as_deref(), Some("hello there"));
        assert_eq!(said(" \n\t"), None);
        assert_eq!(said(&"ä".repeat(900)).unwrap().chars().count(), MOST_SAID);
    }
}

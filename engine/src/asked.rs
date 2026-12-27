//! What a player asked to have drawn up for a place in their world, and how far it is
//! (docs/BUILD_BY_DESIGN.md): kept beside what came of it in `made/blueprints/NAME/`, by whoever draws
//! it up (`plateau design`), and read by the window (`F2`). The words are private to that folder.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::blueprint::Site;

/// Where every design is drawn up, each in a folder of its own.
pub const FOLDER: &str = "made/blueprints";
/// The exact design, only while it keeps everything.
pub const BLUEPRINT: &str = "blueprint.json";
/// The rough design, its main shapes only.
pub const ROUGH: &str = "rough.json";
/// What the design was before it was last made otherwise.
pub const WAS: &str = "was.json";
const ASKED: &str = "asked.json";

/// What was asked, and where.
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
    /// What the world it is for is called.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub world: String,
    /// Whether only the rough design is wanted yet: whoever asked has not agreed to it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub rough: bool,
    /// What they said of it since, and what they said last, while it is not answered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub said: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
    /// The design of the building that was last looked at to make it better, by its hash.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mends: Option<String>,
}

impl Asked {
    pub fn of(words: &str, site: Site, player: &str, builder: u32) -> Asked {
        Asked { words: words.into(), around: None, origin: site.origin, turn: site.turn, player: player.into(), builder, world: String::new(), rough: false, said: Vec::new(), open: None, mends: None }
    }

    pub fn site(&self) -> Site {
        Site { origin: self.origin, turn: self.turn }
    }

    /// What was asked for in the folder `dir`.
    pub fn read(dir: &Path) -> Result<Asked, String> {
        let path = dir.join(ASKED);
        let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn is_in(dir: &Path) -> bool {
        dir.join(ASKED).exists()
    }

    pub fn keep(&self, dir: &Path) -> Result<(), String> {
        let path = dir.join(ASKED);
        std::fs::write(&path, serde_json::to_string_pretty(self).map_err(|e| e.to_string())? + "\n").map_err(|e| format!("{}: {e}", path.display()))
    }
}

/// What `who` asked for in the world called `world`, by the names of the folders under `root`.
pub fn asked_by(root: &Path, world: &str, who: &str) -> Vec<(String, Asked)> {
    let mut out: Vec<(String, Asked)> = std::fs::read_dir(root.join(FOLDER)).into_iter().flatten().flatten()
        .filter_map(|e| Some((e.file_name().into_string().ok()?, Asked::read(&e.path()).ok()?)))
        .filter(|(_, a)| a.player == who && a.world == world).collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

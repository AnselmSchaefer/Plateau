//! Live multi-scale SDF sculpting & digging in `plateau-play` (POC_PLAN.md, step 8a).
//!
//! Toggle build/sculpt mode with `B`:
//! - **Left-click**: add material (raise a hill, place a block/wall, build a room)
//! - **Right-click** or **`X`**: carve material (dig a cave/tunnel, hollow a room)
//! - **Mouse wheel** or **`[` / `]`**: resize brush relative to current player size
//! - **`Tab`**: cycle brush preset (smooth hill/cave sphere, flat-floor mound/cave cylinder, sharp block box, smooth box)
//! - **`R`**: cycle material
//! - **`Z` / `Y`**: undo / redo with live chunk re-invalidation
//! - **`F5`** (or **`Ctrl+S`**) / **`F9`**: save / reload edits from disk (`.plateau` file)

use std::path::PathBuf;

use bevy::prelude::*;
use plateau_engine::edit::{Edit, Op, Shape};
use plateau_engine::live::SculptTarget;
use plateau_engine::physics::{Tool, WorldMode};
use plateau_engine::picture::colour;
use plateau_engine::Material;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushPreset {
    HillSphere,
    MoundCylinder,
    BlockBox,
    SmoothBox,
}

impl BrushPreset {
    pub const ALL: [BrushPreset; 4] = [
        BrushPreset::HillSphere,
        BrushPreset::MoundCylinder,
        BrushPreset::BlockBox,
        BrushPreset::SmoothBox,
    ];

    pub fn name(self) -> &'static str {
        match self {
            BrushPreset::HillSphere => "sphere (smooth)",
            BrushPreset::MoundCylinder => "cylinder (smooth)",
            BrushPreset::BlockBox => "block (sharp)",
            BrushPreset::SmoothBox => "box (smooth)",
        }
    }

    pub fn next(self) -> BrushPreset {
        let i = BrushPreset::ALL.iter().position(|&p| p == self).unwrap_or(0);
        BrushPreset::ALL[(i + 1) % BrushPreset::ALL.len()]
    }

    pub fn shape_and_blend(self, r: f32) -> (Shape, f32) {
        match self {
            BrushPreset::HillSphere => (Shape::Sphere { radius: r }, r * 0.35),
            BrushPreset::MoundCylinder => (Shape::Cylinder { radius: r, half_height: r * 0.65, round: r * 0.18 }, r * 0.25),
            BrushPreset::BlockBox => (Shape::Box { half: [r * 0.85, r * 0.85, r * 0.85], round: r * 0.06 }, 0.0),
            BrushPreset::SmoothBox => (Shape::Box { half: [r, r * 0.7, r], round: r * 0.15 }, r * 0.22),
        }
    }

    /// World-space center given a surface hit and outward normal.
    /// Sharp blocks sit on top of the aimed surface (overlapping slightly to stay solid);
    /// organic spheres/cylinders and carves center right on the hit point.
    pub fn placement_center(self, op: Op, hit: [f64; 3], normal: [f32; 3], r: f32) -> [f32; 3] {
        let lift = match (op, self) {
            (Op::Add, BrushPreset::BlockBox) => r * 0.65,
            (Op::Add, BrushPreset::SmoothBox) => r * 0.45,
            (Op::Add, BrushPreset::MoundCylinder) => r * 0.2,
            _ => 0.0,
        };
        [0, 1, 2].map(|a| (hit[a] + (normal[a] * lift) as f64) as f32)
    }
}

#[derive(Resource)]
pub struct Sculpt {
    pub active: bool,
    pub preset: BrushPreset,
    /// Active material-aware tool governing cutting (`K`) and carving (`B`).
    pub tool: Tool,
    /// The mode one built in when last asked (`enter`).
    mode: WorldMode,
    pub material_idx: usize,
    /// Brush radius as a multiple of `player.body.size`.
    pub radius_mult: f32,
    /// Who the player is to the world's rule book (default `"local"`).
    pub player_id: String,
    /// Where `Ctrl+S` saves and `Ctrl+L` loads.
    pub save_path: PathBuf,
    /// Latest aimed surface `(point, normal)` while sculpt mode is active.
    pub aim: Option<([f64; 3], [f32; 3])>,
    /// The stroke a carve there would be, as the world makes it (`World::stroke_shown`), if it would be one.
    pub carved: Option<Edit>,
    /// Cooldown timer for continuous hold-to-sculpt/dig strokes.
    pub hold_timer: f32,
    /// Center of the last stamped edit, to space out continuous strokes cleanly.
    pub last_stamp: Option<[f32; 3]>,
}

impl Sculpt {
    pub fn new(player_id: String, save_path: PathBuf, mode: WorldMode) -> Sculpt {
        Sculpt {
            active: false,
            preset: BrushPreset::HillSphere,
            tool: mode.default_tool(),
            mode,
            material_idx: 0, // Soil
            radius_mult: 0.75,
            player_id,
            save_path,
            aim: None,
            carved: None,
            hold_timer: 0.0,
            last_stamp: None,
        }
    }

    /// One builds in `mode` where one stands now (`U`, or a step onto another tile): entered from
    /// the other, it brings its own tool, and a tool it does not have is put away. Whether the tool
    /// is another now.
    pub fn enter(&mut self, mode: WorldMode) -> bool {
        let was = self.tool;
        if mode != self.mode || !mode.tools().contains(&was) {
            self.tool = mode.default_tool();
        }
        self.mode = mode;
        self.tool != was
    }

    pub fn material(&self) -> Material {
        Material::ALL[self.material_idx % Material::ALL.len()]
    }

    pub fn next_material(&mut self) {
        self.material_idx = (self.material_idx + 1) % Material::ALL.len();
    }

    pub fn adjust_radius(&mut self, factor: f32) {
        self.radius_mult = (self.radius_mult * factor).clamp(0.2, 2.5);
    }

    pub fn radius(&self, player_size: f32) -> f32 {
        (self.radius_mult * player_size).max(0.003)
    }

    /// The brush as it is aimed, to do `op`: its shape, and where its middle is. A carve is shown as
    /// large as it will be.
    pub fn aimed(&self, op: Op, player_size: f32) -> Option<(Shape, [f32; 3])> {
        let (hit, normal) = self.aim?;
        if let Some(e) = self.carved.filter(|_| op == Op::Carve) {
            return Some((e.shape, e.center));
        }
        let r = self.radius(player_size);
        Some((self.preset.shape_and_blend(r).0, self.preset.placement_center(op, hit, normal, r)))
    }

    /// What a carve there would be, if smaller than the brush: its radius.
    pub fn carves_less(&self, player_size: f32) -> Option<f32> {
        let asked = self.preset.shape_and_blend(self.radius(player_size)).0.radius();
        self.carved.map(|e| e.shape.radius()).filter(|r| *r < 0.99 * asked)
    }

    /// `make_edit` as it is made on `target`: on a placed element carves are crisp, so that they match
    /// the brush shown instead of melting a large fillet across a small trunk or stump.
    pub fn edit_on(&self, target: SculptTarget, op: Op, player_size: f32, hit: [f64; 3], normal: [f32; 3]) -> Edit {
        let mut edit = self.make_edit(op, player_size, hit, normal);
        if matches!(target, SculptTarget::Element(_)) && op == Op::Carve {
            edit.blend = edit.blend.min(self.radius(player_size) * 0.06);
        }
        edit
    }

    pub fn make_edit(&self, op: Op, player_size: f32, hit: [f64; 3], normal: [f32; 3]) -> Edit {
        let r = self.radius(player_size);
        let (shape, blend) = self.preset.shape_and_blend(r);
        let center = self.preset.placement_center(op, hit, normal, r);
        match op {
            Op::Add => Edit::add(shape, center, blend, self.material(), player_size),
            Op::Carve => Edit::carve(shape, center, blend, None, player_size),
        }
    }
}

/// Marker component for the translucent 3D sculpt brush preview ghost.
#[derive(Component)]
pub struct BrushGhost;

#[derive(Resource)]
pub struct GhostAssets {
    pub sphere: Handle<Mesh>,
    pub cube: Handle<Mesh>,
    pub cylinder: Handle<Mesh>,
    material: Handle<StandardMaterial>,
}

pub fn spawn_ghost(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) {
    let sphere = meshes.add(Sphere::new(1.0).mesh().ico(3).unwrap());
    let cube = meshes.add(Cuboid::new(2.0, 2.0, 2.0));
    let cylinder = meshes.add(Cylinder::new(1.0, 2.0));
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.55, 0.85, 0.95, 0.28),
        emissive: LinearRgba::rgb(0.15, 0.35, 0.45),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    commands.spawn((
        Mesh3d(sphere.clone()),
        MeshMaterial3d(material.clone()),
        Transform::default(),
        Visibility::Hidden,
        BrushGhost,
    ));
    commands.insert_resource(GhostAssets { sphere, cube, cylinder, material });
}

/// Positions and sizes the translucent brush preview ghost at the player's current aim point.
pub fn place_ghost(
    sculpt: Res<Sculpt>,
    player: Res<crate::Player>,
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    assets: Res<GhostAssets>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut ghost_q: Query<(&mut Transform, &mut Visibility, &mut Mesh3d), With<BrushGhost>>,
) {
    let Ok((mut tf, mut vis, mut mesh3d)) = ghost_q.single_mut() else { return };
    if !sculpt.active {
        vis.set_if_neq(Visibility::Hidden);
        return;
    }
    let op = if buttons.pressed(MouseButton::Right) || keys.pressed(KeyCode::KeyX) { Op::Carve } else { Op::Add };
    let Some((shape, center)) = sculpt.aimed(op, player.body.size) else {
        vis.set_if_neq(Visibility::Hidden);
        return;
    };
    let player_size = player.body.size;
    // What the world is drawn about (`Player::recentre`).
    let eye = player.origin;
    let scale = (crate::DRAWN_AS / player_size) as f64;
    let (target_mesh, ext) = assets.drawn(&shape);
    if mesh3d.0 != target_mesh {
        mesh3d.0 = target_mesh;
    }
    if let Some(mut mat) = materials.get_mut(&assets.material) {
        let [cr, cg, cb] = colour(sculpt.material());
        mat.base_color = Color::srgba(cr, cg, cb, 0.32);
        mat.emissive = LinearRgba::rgb(cr * 0.35, cg * 0.35, cb * 0.35);
    }
    tf.translation = Vec3::new(
        ((center[0] as f64 - eye[0]) * scale) as f32,
        ((center[1] as f64 - eye[1]) * scale) as f32,
        ((center[2] as f64 - eye[2]) * scale) as f32,
    );
    tf.rotation = Quat::IDENTITY;
    tf.scale = ext * scale as f32;
    vis.set_if_neq(Visibility::Visible);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_preset_placement_center_lifts_add_but_centers_carve() {
        let hit = [10.0, 2.0, 5.0];
        let normal = [0.0, 1.0, 0.0];
        let add_c = BrushPreset::BlockBox.placement_center(Op::Add, hit, normal, 1.0);
        assert!((add_c[1] - 2.65).abs() < 1e-5, "BlockBox add should lift along normal: {add_c:?}");
        let carve_c = BrushPreset::BlockBox.placement_center(Op::Carve, hit, normal, 1.0);
        assert!((carve_c[1] - 2.0).abs() < 1e-5, "BlockBox carve should stay centered on hit: {carve_c:?}");
        assert_eq!(BrushPreset::HillSphere.next(), BrushPreset::MoundCylinder);
        assert_eq!(BrushPreset::SmoothBox.next(), BrushPreset::HillSphere);
    }

    /// Seen in the window (2026-12-23): `U` said "tool: Any" and left the saw in the hand, which then
    /// refused the soil.
    #[test]
    fn another_mode_brings_its_own_tool_and_the_same_one_leaves_it() {
        let mut s = Sculpt::new("local".into(), PathBuf::from("world.plateau"), WorldMode::World);
        assert_eq!(s.tool, Tool::Hands);
        s.tool = Tool::Saw;
        assert!(!s.enter(WorldMode::World));
        assert_eq!(s.tool, Tool::Saw);
        assert!(s.enter(WorldMode::Workshop));
        assert_eq!(s.tool, Tool::All);
        s.tool = Tool::Saw;
        assert!(!s.enter(WorldMode::Workshop), "chosen there, it is kept");
        assert!(s.enter(WorldMode::World));
        assert_eq!(s.tool, Tool::Hands);
    }

    #[test]
    fn sculpt_radius_clamps_and_builds_expected_edit() {
        let mut s = Sculpt::new("local".into(), PathBuf::from("world.plateau"), WorldMode::World);
        s.adjust_radius(100.0);
        assert!((s.radius_mult - 2.5).abs() < 1e-6);
        s.adjust_radius(0.001);
        assert!((s.radius_mult - 0.2).abs() < 1e-6);
        assert!(s.radius(0.001) >= 0.003);

        let e = s.make_edit(Op::Carve, 1.7, [1.0, 2.0, 3.0], [0.0, 1.0, 0.0]);
        assert_eq!(e.op, Op::Carve);
        assert_eq!(e.material, None);
    }
}

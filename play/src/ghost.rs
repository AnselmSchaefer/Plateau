//! A design seen see-through where it is to stand, before anything of it is there (`F2`;
//! docs/BUILD_BY_DESIGN.md: the rough design whoever asked for it agrees to, and any other). What it
//! puts down is bluish; the open space it digs is orange, and is seen through the hill it goes into and
//! whatever stands before it; what it sets down is greenish, and what it fits to an opening once it was
//! tried there and is measured. What it is of is the engine's (`plateau_engine::ghost`), worked out
//! beside the window once for each design and way it is turned, and moved to wherever one points.
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use plateau_engine::blueprint::{Designs, Site};
use plateau_engine::compose::PlacementTransform;
use plateau_engine::ghost::Ghost;
use plateau_engine::{chunk, ghost};

use crate::beside::drawn_at;
use crate::build::Build;
use crate::place::{PlaceMode, PreviewAssets, preview_mesh_for};
use crate::{DRAWN_AS, Player};

/// How much nearer than it is the open space is taken to be, in the depth's smallest steps: so that it
/// is seen through a hill, from close by too.
const THROUGH: f32 = 4.0e8;

/// A design as it would look, made or being made.
pub struct Seen {
    pub sha256: String,
    pub turn: u8,
    coming: Mutex<Receiver<Result<Ghost, String>>>,
    pub ghost: Option<Ghost>,
}

impl Seen {
    /// Begins to make it, beside the window.
    pub fn of(designs: &Designs, sha256: &str, turn: u8) -> Seen {
        let (send, coming) = channel();
        let (designs, sha) = (designs.clone(), sha256.to_string());
        std::thread::spawn(move || {
            // No one listens once another is shown.
            let _ = send.send(ghost::of(&designs, &sha, turn));
        });
        Seen { sha256: sha256.into(), turn, coming: Mutex::new(coming), ghost: None }
    }

    /// Takes it, once it is made. One that cannot be made is none, and its boxes are still shown.
    pub fn poll(&mut self) {
        if self.ghost.is_none() {
            match self.coming.get_mut().map_or(Err(TryRecvError::Disconnected), |c| c.try_recv()) {
                Ok(made) => self.ghost = made.ok(),
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => {}
            }
        }
    }
}

/// What a design sets down or fits, from its origin.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub module: String,
    pub params: Vec<f32>,
    pub at: PlacementTransform,
}

/// What of a design is drawn: which, turned how, where, and what is set down in it.
#[derive(Clone, Debug, PartialEq)]
pub struct Showing<'a> {
    pub sha256: &'a str,
    pub turn: u8,
    pub site: Site,
    pub ghost: &'a Ghost,
    pub set: Vec<Set>,
}

/// A ghost drawn, and what it is of.
#[derive(Component)]
pub struct DrawnGhost;

#[derive(Default)]
pub struct Drawn {
    is: Option<(String, u8, Vec<Set>)>,
    root: Option<Entity>,
    paints: Option<[Handle<StandardMaterial>; 3]>,
}

fn mesh_of(of: &chunk::Mesh) -> Option<Mesh> {
    if of.indices.is_empty() {
        return None;
    }
    let mut out = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    out.insert_attribute(Mesh::ATTRIBUTE_POSITION, of.positions.clone());
    out.insert_attribute(Mesh::ATTRIBUTE_NORMAL, of.normals.clone());
    out.insert_indices(Indices::U32(of.indices.clone()));
    Some(out)
}

/// What one looks through at: put down, dug, set down.
fn paints(materials: &mut Assets<StandardMaterial>) -> [Handle<StandardMaterial>; 3] {
    let paint = |[r, g, b]: [f32; 3], alpha: f32, depth_bias: f32| StandardMaterial {
        base_color: Color::srgba(r, g, b, alpha),
        emissive: LinearRgba::rgb(0.22 * r, 0.22 * g, 0.22 * b),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 0.95,
        double_sided: true,
        cull_mode: None,
        depth_bias,
        ..default()
    };
    [paint([0.62, 0.84, 0.98], 0.42, 0.0), paint([0.98, 0.50, 0.30], 0.20, THROUGH), paint([0.60, 0.92, 0.72], 0.50, 0.0)].map(|p| materials.add(p))
}

/// Draws the design there is to be seen, where it is to stand, and nothing else.
#[allow(clippy::too_many_arguments)]
pub fn show(
    mut commands: Commands,
    player: Res<Player>,
    place: Res<PlaceMode>,
    build: Res<Build>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut previews: ResMut<PreviewAssets>,
    mut drawn: Local<Drawn>,
    mut roots: Query<&mut Transform, With<DrawnGhost>>,
) {
    let Some(shows) = build.seen() else {
        if let Some(root) = drawn.root.take() {
            commands.entity(root).despawn();
        }
        drawn.is = None;
        return;
    };
    let middle = shows.site.origin.map(|c| f64::from(c) / 1000.0);
    let placed = Transform { translation: drawn_at(&player, middle), scale: Vec3::splat(DRAWN_AS / player.body.size), ..default() };
    let same = |(sha, turn, set): &(String, u8, Vec<Set>)| sha == shows.sha256 && *turn == shows.turn && *set == shows.set;
    if let Some(root) = drawn.root.filter(|_| drawn.is.as_ref().is_some_and(same)) {
        if let Ok(mut t) = roots.get_mut(root) {
            *t = placed;
        }
        return;
    }
    if let Some(root) = drawn.root.take() {
        commands.entity(root).despawn();
    }
    let [put, dug, set] = drawn.paints.get_or_insert_with(|| paints(&mut materials)).clone();
    let mut parts: Vec<(Mesh3d, MeshMaterial3d<StandardMaterial>, Transform)> = Vec::new();
    for (mesh, paint) in [(&shows.ghost.put, put), (&shows.ghost.dug, dug)] {
        parts.extend(mesh_of(mesh).map(|m| (Mesh3d(meshes.add(m)), MeshMaterial3d(paint), Transform::IDENTITY)));
    }
    for s in &shows.set {
        // What the palette does not have is shown by its box (`bounds`), as a step chosen is.
        let Some(elem) = place.palette.iter().find(|e| e.module == s.module) else { continue };
        let mesh = preview_mesh_for(elem, &s.params, &mut meshes, &mut previews);
        let at = Transform { translation: Vec3::from_array(s.at.pos), rotation: Quat::from_array(s.at.rot).normalize(), scale: Vec3::splat(s.at.scale) };
        parts.push((Mesh3d(mesh), MeshMaterial3d(set.clone()), at));
    }
    let root = commands
        .spawn((DrawnGhost, placed, Visibility::Visible))
        .with_children(|r| {
            for part in parts {
                r.spawn((part, bevy::light::NotShadowCaster));
            }
        })
        .id();
    (drawn.root, drawn.is) = (Some(root), Some((shows.sha256.into(), shows.turn, shows.set)));
}

//! `PartsBuilder`: parts hang from the joint asked for, and the tint carries from part to part as
//! it does within one.

use plateau_sdk::character::{CharacterJoint, PartsBuilder};
use plateau_sdk::{Material, point};

fn shape(pb: &mut PartsBuilder) {
    pb.cuboid(point(0.0, 0.5, 0.0), point(0.1, 0.1, 0.1), Material::Wood);
}

#[test]
fn the_tint_carries_into_the_next_part() {
    let mut pb = PartsBuilder::new();
    pb.tint(10, 20, 30);
    shape(&mut pb);
    pb.part(CharacterJoint::Hip(0), [0.0, 0.5, 0.0]);
    shape(&mut pb);
    pb.part(CharacterJoint::Knee(0), [0.0, 0.25, 0.0]);
    shape(&mut pb);
    let parts = pb.finish();
    assert_eq!(parts.len(), 3);
    for (joint, _, mesh) in parts {
        assert!(mesh.vertices.iter().all(|v| (v.tint_r, v.tint_g, v.tint_b) == (10, 20, 30)), "{joint:?} lost the tint");
    }
}

#[test]
fn geometry_hangs_from_the_last_joint_asked_for() {
    // Nothing before the first `part`, and a joint asked for but never built on.
    let mut pb = PartsBuilder::new();
    pb.part(CharacterJoint::Hip(0), [0.0, 0.5, 0.0]);
    shape(&mut pb);
    pb.part(CharacterJoint::Neck, [0.0, 0.9, 0.0]);
    pb.part(CharacterJoint::Tail, [0.0, 0.4, 0.2]);
    shape(&mut pb);
    let parts = pb.finish();
    assert_eq!(parts.len(), 2);
    assert!(matches!(parts[0].0, CharacterJoint::Hip(0)) && parts[0].1 == [0.0, 0.5, 0.0], "{:?}", parts[0].0);
    assert!(matches!(parts[1].0, CharacterJoint::Tail) && parts[1].1 == [0.0, 0.4, 0.2], "{:?}", parts[1].0);
}

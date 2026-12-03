//! How a figure holds itself from moment to moment: the turn of each of its joints as it stands,
//! walks, runs, jumps, falls and sits (`WORLD_PLAN.md`, phase L). Renderer-agnostic, so `play`
//! draws made characters and the built-in person from it, and `look` makes pictures of them that
//! show what a player will see.
//!
//! - **The legs** move as `gait` says: planted feet stay on the ground and keep pace with it, the
//!   hips sink as far as the farthest-reaching leg needs, and each foot is kept flat on the ground
//!   while planted (`ankle`), landing on its heel and pushing off from its toes.
//! - **The upper body** answers the legs: the chest turns against the hips and leans over the
//!   planted foot, the head stays level, the arms swing against the legs on their side, bent more
//!   as the body runs, and the chest leans into a run.
//! - **A quadruped** walks one foot after another and trots in pairs (`gait::limb_offset`), its
//!   head nodding with its steps and its tail swinging side to side.
//! - **A body without legs** hops, leans and waddles as a whole.
//!
//! A joint's turn (`turn`) is about its pivot, in the frame of the joint it hangs from (`BodySpec::
//! rig`): about x a limb hanging down swings forward for a positive turn (the figure faces -z), a
//! foot's toes come up; about z an arm lifts out to its side; about y the chest turns its right
//! side forward.

use std::f32::consts::{PI, TAU};

use crate::character::{BodySpec, Joint};
use crate::gait::{self, Leg, MOST_LEGS};
use crate::math;

/// The most arms or legs a pose turns (a quadruped has 4 legs).
pub const LIMBS: usize = MOST_LEGS;

/// What a pose needs to know of the body it moves.
#[derive(Clone, Debug, PartialEq)]
pub struct Build {
    /// Its legs (`BodySpec::legs`): none for a body that hops.
    pub legs: Vec<Leg>,
    /// How many arms it swings.
    pub arms: usize,
    /// How far it is lowered to sit, in its heights.
    pub seat_drop: f32,
}

impl Build {
    /// The built-in person's.
    pub fn person() -> Build {
        Build { legs: vec![Leg::PERSON; 2], arms: 2, seat_drop: 0.5 }
    }

    /// A made character's.
    pub fn of(body: &BodySpec) -> Build {
        let arms = body.parts.iter().filter_map(|p| match p.joint {
            Joint::Shoulder(i) | Joint::Elbow(i) => Some(i as usize + 1),
            _ => None,
        });
        Build { legs: body.legs(), arms: arms.fold(0, usize::max).min(LIMBS), seat_drop: body.seat_drop() }
    }

    fn shortest_leg(&self) -> f32 {
        self.legs.iter().map(|l| l.hip).reduce(f32::min).unwrap_or(gait::PERSON_LEG)
    }

    fn quadruped(&self) -> bool {
        self.legs.len() == MOST_LEGS
    }
}

/// How a body is moving, eased from frame to frame so nothing snaps (`Motion::advance`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Through the stride: a whole turn is two steps.
    pub phase: f32,
    /// How much it walks (0 to 1), how much of that is running, how much it is in the air, how
    /// much it sits.
    pub moving: f32,
    pub running: f32,
    pub air: f32,
    pub sitting: f32,
    /// Going up (a jump), not down (a fall), while in the air.
    pub up: bool,
    /// How much it holds something before it with both hands (a handcart's handle: 0 to 1).
    pub holding: f32,
    /// Seconds since it began: for breathing.
    pub time: f32,
}

/// What the body did this frame, as `Motion::advance` reads it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Moving {
    /// Its height (metres) and its own walking and running paces (metres a second).
    pub height: f32,
    pub walk: f32,
    pub run: f32,
    /// How fast it goes across the ground, and up (metres a second).
    pub across: f32,
    pub up: f32,
    pub on_ground: bool,
    pub sitting: bool,
    /// Holding something before it with both hands (phase M: a handle it works).
    pub holding: bool,
}

impl Motion {
    /// The motion `dt` seconds on, as `body` moved: walking and running against its own paces, the
    /// stride turned as far as the body went over the ground.
    pub fn advance(&mut self, build: &Build, body: Moving, dt: f32) {
        let ease = |rate: f32| 1.0 - math::exp2(-rate * dt * std::f32::consts::LOG2_E);
        let walk = body.walk.max(1e-6);
        let target = if body.sitting { 0.0 } else { (body.across / walk).min(1.0) };
        self.moving += (target - self.moving) * ease(10.0);
        let running = ((body.across - walk) / (body.run - walk).max(1e-4)).clamp(0.0, 1.0);
        self.running += (running - self.running) * ease(6.0);
        self.air += ((!body.on_ground && !body.sitting) as i32 as f32 - self.air) * ease(12.0);
        self.sitting += (body.sitting as i32 as f32 - self.sitting) * ease(8.0);
        self.holding += (body.holding as i32 as f32 - self.holding) * ease(8.0);
        self.up = body.up > 0.0;
        self.time += dt;
        if body.on_ground {
            let st = gait::stride(build.shortest_leg(), self.running);
            let heights = body.across / body.height.max(1e-6);
            self.phase = (self.phase + TAU * dt * heights / gait::travel(st, self.moving)).rem_euclid(TAU);
        }
    }

    /// Walking (`running` 0) or running (1) at full pace at `phase`, on the ground.
    pub fn going(phase: f32, running: f32) -> Motion {
        Motion { phase, moving: 1.0, running, ..Motion::default() }
    }
}

/// Each joint's turn, in radians (see the module's note for which way each goes). Limb slots are
/// 0 left, 1 right (a quadruped's 0..=3: front left, front right, back left, back right); a figure
/// with fewer limbs leaves the rest at rest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    /// The whole figure: up or down (heights), and turned about x, z and y (only a body without
    /// legs; a legged one stands on its feet).
    pub lift: f32,
    pub body: [f32; 3],
    /// The chest: leaning forward (negative x), to its side (z), turned (y).
    pub chest: [f32; 3],
    /// The head: nodding (x), turned (y).
    pub neck: [f32; 2],
    /// Each arm: swung forward (x) and out (z) at the shoulder, bent at the elbow (x).
    pub shoulder: [[f32; 2]; LIMBS],
    pub elbow: [f32; LIMBS],
    /// Each leg at the hip, knee and ankle (x).
    pub hip: [f32; LIMBS],
    pub knee: [f32; LIMBS],
    pub ankle: [f32; LIMBS],
    /// The tail: raised (x), swung to the side (y).
    pub tail: [f32; 2],
}

impl Pose {
    fn mix(self, o: Pose, t: f32) -> Pose {
        let m = |a: f32, b: f32| a + (b - a) * t;
        let m2 = |a: [f32; 2], b: [f32; 2]| [m(a[0], b[0]), m(a[1], b[1])];
        let m3 = |a: [f32; 3], b: [f32; 3]| [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2])];
        let m4 = |a: [f32; LIMBS], b: [f32; LIMBS]| [0, 1, 2, 3].map(|i| m(a[i], b[i]));
        Pose {
            lift: m(self.lift, o.lift),
            body: m3(self.body, o.body),
            chest: m3(self.chest, o.chest),
            neck: m2(self.neck, o.neck),
            shoulder: [0, 1, 2, 3].map(|i| m2(self.shoulder[i], o.shoulder[i])),
            elbow: m4(self.elbow, o.elbow),
            hip: m4(self.hip, o.hip),
            knee: m4(self.knee, o.knee),
            ankle: m4(self.ankle, o.ankle),
            tail: m2(self.tail, o.tail),
        }
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How a planted foot rolls as it goes through its stride (radians, toes up positive), `moving`
/// as it walks: it lands on its heel, toes up, lies flat through the middle of its stance, pushes
/// off from its toes as it leaves, and swings through with them coming up again to land.
fn foot_roll(planted: bool, u: f32, moving: f32, running: f32) -> f32 {
    let heel = (0.22 - 0.1 * running) * moving;
    let toes = (0.5 + 0.2 * running) * moving;
    if planted {
        heel * (1.0 - u / 0.2).max(0.0) - toes * smooth((u - 0.6) / 0.4)
    } else {
        -toes + (toes + heel) * smooth(u / 0.8)
    }
}

/// The pose of a body built as `build`, moving as `motion` says.
pub fn pose(build: &Build, motion: &Motion) -> Pose {
    let (m, r) = (motion.moving.clamp(0.0, 1.0), motion.running.clamp(0.0, 1.0));
    let st = gait::stride(build.shortest_leg(), r);
    let phase = motion.phase;
    let legs = &build.legs[..build.legs.len().min(LIMBS)];
    let n_legs = legs.len();
    let breath = math::sin(motion.time * 1.7) * 0.012;
    let quad = build.quadruped();

    // Walking: the legs as the gait plants them, the upper body answering them.
    let walk = gait::walk(legs, phase, st, m);
    let mut walking = Pose { lift: walk.dip, hip: walk.hip, knee: walk.knee, ..Pose::default() };
    for i in 0..n_legs {
        let (planted, u) = gait::stance(phase + gait::limb_offset(i, n_legs, r), st.duty);
        // Flat on the ground while planted: against the turns above it, then rolled heel to toe.
        walking.ankle[i] = -(walk.hip[i] + walk.knee[i]) + foot_roll(planted, u, m, r);
    }
    // How far forward the left leg is (1 as it lands, -1 as it leaves), and how planted it is.
    let left = gait::swing(phase + gait::limb_offset(0, n_legs.max(2), r), st.duty);
    let left_planted = math::cos(phase - PI * st.duty);
    if quad {
        // The head nods with each step; the back is carried level by the legs.
        walking.chest = [breath * 0.5, 0.0, 0.0];
        walking.neck = [-0.05 * m + 0.07 * m * math::sin(2.0 * phase), 0.04 * m * left];
        walking.tail = [0.25 + 0.15 * r * m + 0.04 * m * math::sin(2.0 * phase), (0.35 - 0.15 * r) * m * math::sin(phase)];
    } else {
        // Leaning into the walk, more into a run; turning against the hips; over the planted foot.
        let lean = -(0.05 * m + 0.22 * r * m);
        walking.chest = [lean + breath, (0.035 * (1.0 - r) * m) * left_planted, (0.10 + 0.06 * r) * m * left];
        // The head looks where it goes: level, and turned back against the chest.
        walking.neck = [-0.7 * lean + 0.02 * m * math::sin(2.0 * phase), -0.8 * walking.chest[2]];
        walking.tail = [0.2, 0.25 * m * math::sin(phase)];
    }
    let arm = (0.38 + 0.4 * r) * m;
    for i in 0..build.arms.min(LIMBS) {
        // Each arm against the leg on its side, in step with that foot; bent more as it swings
        // forward, and well bent running.
        let leg = gait::swing(phase + gait::limb_offset(i, n_legs.max(2), r), st.duty);
        let out = if i % 2 == 0 { -1.0 } else { 1.0 };
        walking.shoulder[i] = [-leg * arm, out * (0.07 + 0.05 * r * m)];
        walking.elbow[i] = 0.2 + (0.25 + 0.2 * (-leg).max(0.0)) * m * (1.0 - r) + 1.35 * r * m;
    }
    if n_legs == 0 {
        // No legs: it hops and waddles as a whole.
        let lean = -0.06 * m - 0.10 * r * m;
        walking.body = [lean, math::sin(phase) * (0.04 + 0.04 * r) * m, 0.0];
        walking.lift = (0.015 + 0.03 * r) * m * math::sin(2.0 * phase).abs();
    }

    // Jumping or falling: knees drawn up, arms out, toes pointed.
    let up = motion.up;
    let mut air = Pose { chest: [-0.12, 0.0, 0.0], neck: [0.1, 0.0], tail: [0.5, 0.0], ..Pose::default() };
    for i in 0..n_legs {
        let lead = i % 2 == 0;
        air.hip[i] = if up { if lead { 0.9 } else { 0.25 } } else if lead { 0.45 } else { 0.55 };
        air.knee[i] = if up { if lead { -1.3 } else { -0.5 } } else if lead { -0.7 } else { -0.8 };
        air.ankle[i] = -0.35;
    }
    if quad {
        // A quadruped stretches out in the air: front legs reach forward, back legs back.
        for i in 0..n_legs {
            let front = i < 2;
            air.hip[i] = if front { 0.6 } else { -0.5 };
            air.knee[i] = if front { -0.4 } else { -0.3 };
            air.ankle[i] = 0.0;
        }
        air.chest = [0.0; 3];
        air.neck = [0.15, 0.0];
    }
    for i in 0..build.arms.min(LIMBS) {
        let out = if i % 2 == 0 { -1.0 } else { 1.0 };
        air.shoulder[i] = [if i % 2 == 0 { 0.35 } else if up { 0.6 } else { 0.2 }, out * 0.55];
        air.elbow[i] = 0.5;
    }
    if n_legs == 0 {
        air.body = [if up { 0.12 } else { -0.10 }, 0.0, 0.0];
    }

    // Sitting: thighs along the seat, shins down, feet flat, hands on the knees, the hips on it.
    let mut seated = Pose { lift: -build.seat_drop, chest: [0.05 + breath, 0.0, 0.0], neck: [-0.05, 0.0], tail: [0.0, 0.0], ..Pose::default() };
    if quad {
        // A quadruped lies down on what it sits on, as a dog does on a step: its belly on it, the
        // front legs reaching forward along it, the back legs tucked under, its head up, its tail
        // laid down behind.
        seated.chest = [0.0; 3];
        seated.neck = [0.12, 0.0];
        seated.tail = [-0.3, 0.0];
        for i in 0..n_legs {
            let front = i < 2;
            seated.hip[i] = if front { 1.35 } else { 1.25 };
            seated.knee[i] = if front { -0.25 } else { -2.5 };
            seated.ankle[i] = -(seated.hip[i] + seated.knee[i]);
        }
    } else {
        for i in 0..n_legs {
            seated.hip[i] = 1.5;
            seated.knee[i] = -1.45;
            seated.ankle[i] = -0.05;
        }
    }
    for i in 0..build.arms.min(LIMBS) {
        let out = if i % 2 == 0 { -1.0 } else { 1.0 };
        seated.shoulder[i] = [0.45, out * 0.05];
        seated.elbow[i] = 0.7;
    }
    let mut pose = walking.mix(air, motion.air.clamp(0.0, 1.0)).mix(seated, motion.sitting.clamp(0.0, 1.0));
    // Holding a handle before it: both arms reach forward to it, a little bent, as the legs go on
    // walking; leaning into it as it pushes.
    let hold = motion.holding.clamp(0.0, 1.0);
    if hold > 0.0 {
        for i in 0..build.arms.min(LIMBS) {
            let out = if i % 2 == 0 { -1.0 } else { 1.0 };
            pose.shoulder[i] = [pose.shoulder[i][0] + (0.95 - pose.shoulder[i][0]) * hold, pose.shoulder[i][1] + (out * 0.08 - pose.shoulder[i][1]) * hold];
            pose.elbow[i] += (0.45 - pose.elbow[i]) * hold;
        }
        pose.chest[0] -= 0.12 * hold * m;
        pose.chest[2] *= 1.0 - hold;
    }
    pose
}

/// A quaternion `[x, y, z, w]` turning `a` radians about the unit axis `axis`.
fn about(axis: [f32; 3], a: f32) -> [f32; 4] {
    let (s, c) = (math::sin(0.5 * a), math::cos(0.5 * a));
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// `a` then `b` applied after it in `a`'s frame (`a * b`).
pub fn quat_mul(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];

/// The turn of `joint` in `pose`, as a quaternion `[x, y, z, w]` about its pivot.
pub fn turn(joint: Joint, pose: &Pose) -> [f32; 4] {
    let limb = |i: u32| (i as usize).min(LIMBS - 1);
    match joint {
        Joint::Root => quat_mul(quat_mul(about(Y, pose.body[2]), about(Z, pose.body[1])), about(X, pose.body[0])),
        Joint::Chest => quat_mul(quat_mul(about(Y, pose.chest[2]), about(Z, pose.chest[1])), about(X, pose.chest[0])),
        Joint::Neck => quat_mul(about(Y, pose.neck[1]), about(X, pose.neck[0])),
        Joint::Shoulder(i) => {
            let [x, z] = pose.shoulder[limb(i)];
            quat_mul(about(Z, z), about(X, x))
        }
        Joint::Elbow(i) => about(X, pose.elbow[limb(i)]),
        Joint::Hip(i) => about(X, pose.hip[limb(i)]),
        Joint::Knee(i) => about(X, pose.knee[limb(i)]),
        Joint::Ankle(i) => about(X, pose.ankle[limb(i)]),
        Joint::Tail => quat_mul(about(Y, pose.tail[1]), about(X, pose.tail[0])),
    }
}

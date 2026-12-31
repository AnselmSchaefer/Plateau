//! How a figure holds itself from moment to moment: the turn of each of its joints as it stands,
//! walks, runs, jumps, falls and sits (`WORLD_PLAN.md`, phase L). Renderer-agnostic, so `play`
//! draws made characters and the built-in person from it, and `look` makes pictures of them that
//! show what a player will see.
//!
//! - **The legs** move as `gait` says: planted feet stay on the ground and keep pace with it, the
//!   hips sink as far as the farthest-reaching leg needs, and each foot is kept flat on the ground
//!   while planted (`ankle`), landing on its heel and rolling over its ball to push off.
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
use crate::math::Exact;

use crate::Region;
use crate::body::Body;
use crate::character::{BodySpec, Joint, RigJoint};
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
    /// What it lays its hands on its lap by: none for a body whose arms bend at no elbow.
    pub arm: Option<Arm>,
}

/// An arm as it hangs at rest, in the body's own heights.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Arm {
    /// How high the shoulder stands above the ground.
    pub shoulder: f32,
    /// Shoulder to elbow, and elbow to the wrist.
    pub upper: f32,
    pub lower: f32,
    /// How far over the middle of the thigh the wrist is with the hand lying on it.
    pub over: f32,
    /// How far the forearm turns in, to bring the hand over the thigh.
    pub inward: f32,
    /// How far forward the forearm hangs at rest (radians).
    pub tilt: f32,
}

impl Arm {
    pub const PERSON: Arm = Arm { shoulder: 1.299 / 1.7, upper: 0.252 / 1.7, lower: 0.243 / 1.7, over: 0.148 / 1.7, inward: 0.42, tilt: 0.116 };

    /// A made character's, from its arm parts and the thickness of its thighs.
    fn of(body: &BodySpec) -> Option<Arm> {
        let of = |j: Joint| body.parts.iter().filter(move |p| p.joint == j);
        let (shoulder, elbow, hip) = (of(Joint::Shoulder(0)).next()?.pivot, of(Joint::Elbow(0)).next()?.pivot, of(Joint::Hip(0)).next()?.pivot);
        let hand = of(Joint::Elbow(0)).flat_map(|p| p.mesh.vertices.iter().map(|v| v.pos[1])).reduce(f32::least)?;
        let front = of(Joint::Hip(0)).flat_map(|p| p.mesh.vertices.iter().map(|v| hip[2] - v.pos[2])).reduce(f32::most)?;
        let h = body.height;
        let (upper, all) = ((shoulder[1] - elbow[1]) / h, (elbow[1] - hand) / h);
        // The hand is the forearm's last quarter; it lies flat, so its wrist is a little over the lap.
        let lower = 0.75 * all;
        let inward = math::atan2((shoulder[0] - hip[0]).abs(), lower * h).least(0.5);
        (upper > 1e-3 && lower > 1e-3).then_some(Arm { shoulder: shoulder[1] / h, upper, lower, over: front / h + 0.015, inward, tilt: 0.0 })
    }

    /// The shoulder's and the elbow's turn with the hand laid on the thigh of `leg`, turned `hip`,
    /// the chest leaning back by `lean`.
    fn on_lap(self, leg: &Leg, hip: f32, lean: f32) -> (f32, f32) {
        // Along the thigh, as far as is reached with the elbow well bent, and over it.
        let along = 0.5 * leg.thigh;
        let (s, c) = (math::sin(hip), math::cos(hip));
        let high = self.shoulder - leg.hip;
        let ahead = along * s + self.over * c + lean * high;
        let below = high + along * c - self.over * s;
        // An arm bends the other way than a leg does.
        let (shoulder, elbow) = gait::leg_ik(-ahead, below, self.upper, self.lower);
        (-shoulder - lean, -elbow - self.tilt)
    }
}

impl Build {
    /// The built-in person's.
    pub fn person() -> Build {
        Build { legs: vec![Leg::PERSON; 2], arms: 2, seat_drop: 0.5, arm: Some(Arm::PERSON) }
    }

    /// A made character's.
    pub fn of(body: &BodySpec) -> Build {
        let arms = body.parts.iter().filter_map(|p| match p.joint {
            Joint::Shoulder(i) | Joint::Elbow(i) => Some(i as usize + 1),
            _ => None,
        });
        Build { legs: body.legs(), arms: arms.fold(0, usize::max).min(LIMBS), seat_drop: body.seat_drop(), arm: Arm::of(body) }
    }

    fn shortest_leg(&self) -> f32 {
        self.legs.iter().map(|l| l.hip).reduce(f32::least).unwrap_or(gait::PERSON_LEG)
    }

    fn quadruped(&self) -> bool {
        self.legs.len() == MOST_LEGS
    }

    /// Where a seated foot is with the floor `rise` nearer its seat than it hangs: how far ahead of
    /// the hip, and how far below it.
    fn seated_foot(leg: &Leg, rise: f32) -> (f32, f32) {
        let (ahead, below) = gait::leg_foot(SEATED[0], SEATED[1], leg.thigh, leg.shin);
        // On a low seat the feet go forward, the knees up.
        (ahead + 0.5 * rise.most(0.0), below - rise)
    }
}

/// A seated leg's turn at the hip and the knee, its foot hanging or on a floor just there.
const SEATED: [f32; 2] = [1.5, -1.45];

/// Ground at the built-in person's two shoes. Filtering each local plane lets the
/// downhill ankle follow its changing height without lag, even at a run.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ground {
    soles: [Sole; 2],
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sole {
    level: f32,
    grade: f32,
    cross: f32,
}

impl Ground {
    fn grade(self) -> f32 {
        0.5 * (self.soles[0].grade + self.soles[1].grade)
    }

    fn cross(self) -> f32 {
        0.5 * (self.soles[0].cross + self.soles[1].cross)
    }
}

/// How a body is moving, eased from frame to frame so nothing snaps (`Motion::advance`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Motion {
    /// Through the stride: a whole turn is two steps.
    pub phase: f32,
    pub ground: Ground,
    /// How much nearer its seat the floor under each foot is than the foot hangs, sitting, in its
    /// heights (`follow_floor`).
    pub floor: [f32; 2],
    /// Eased yaw rate (radians per second, positive turning left).
    pub turning: f32,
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
    fn stride(&self, leg: f32) -> gait::Stride {
        let mut st = gait::stride(leg, self.running);
        // Shorten the step on slopes, changing cadence by the same amount.
        let scale = 1.0 - 0.35 * self.ground.grade().abs();
        st.reach *= scale;
        st.cycle *= scale;
        st.shift = 0.42 * leg * self.ground.grade();
        st
    }

    /// How far each ankle comes in from its standing position, in heights. Keep the
    /// planted track narrow and let the passing shoe clear the other ankle.
    fn person_inset(&self) -> [f32; 2] {
        let duty = gait::stride(Leg::PERSON.hip, self.running).duty;
        let weight = self.moving * (1.0 - self.air) * (1.0 - self.sitting);
        // Widen a little for balance on steep ground, where knees bend further.
        let grade = self.ground.grade();
        let track = 0.041 + 0.011 * self.running - 0.043 * grade * grade;
        [0.0, PI].map(|offset| {
            let (planted, u) = gait::stance(self.phase + offset, duty);
            let pass = if planted { 0.0 } else { math::sin(PI * u) };
            weight * (track - (0.012 + 0.005 * self.running) * pass * pass)
        })
    }

    /// Tilt the built-in person's legs inward about the hips. Account for knee
    /// flexion so the stance ankle holds its lateral position as the hips rise.
    pub fn person_leg_roll(&self, pose: &Pose) -> [f32; 2] {
        let leg = Leg::PERSON;
        let inset = self.person_inset();
        [0, 1].map(|i| {
            let (_, down) = gait::leg_foot(pose.hip[i], pose.knee[i], leg.thigh, leg.shin);
            let roll = math::atan2(inset[i], down.most(0.55 * leg.hip));
            if i == 0 { roll } else { -roll }
        })
    }

    /// Fit a plane to each shoe at its current stride position, in the facing frame.
    /// This is visual only, so a failed cast simply eases back to level ground.
    pub fn follow_ground(&mut self, area: &mut dyn Region, body: &Body, facing: f32, dt: f32) {
        let st = self.stride(Leg::PERSON.hip);
        let (s, c) = (math::sin(facing), math::cos(facing));
        let fwd = [0, 1].map(|i| gait::step(&Leg::PERSON, self.phase + i as f32 * PI, st, self.moving).0);
        let inset = self.person_inset();
        // Heel, ball and outer edge. All distances in heights, including at tiny scale.
        let offsets = std::array::from_fn(|k| {
            let i = k / 3;
            let side = if i == 0 { -1.0 } else { 1.0 };
            let (right, ahead) = match k % 3 {
                0 => (0.075, -0.035),
                1 => (0.075, 0.075),
                _ => (0.13, 0.02),
            };
            let (x, z) = (side * (right - inset[i]), fwd[i] + ahead);
            [c * x - s * z, -s * x - c * z]
        });
        let hits = body.footholds(area, offsets).unwrap_or([None; 6]);
        let ease = 1.0 - math::exp2(-24.0 * dt * std::f32::consts::LOG2_E);
        for (i, sole) in self.ground.soles.iter_mut().enumerate() {
            let [heel, ball, edge] = [0, 1, 2].map(|j| hits[3 * i + j]);
            let mut target = Sole::default();
            if let (Some(a), Some(b)) = (heel, ball) {
                let mid = 0.5 * (a + b);
                // Across a step, support the sole on the high side instead of
                // treating the riser as a slope or turning the ankle into a wall.
                if (b - a).abs() < 0.095 {
                    target.grade = ((b - a) / 0.11).clamp(-0.65, 0.65);
                    target.level = mid - target.grade * (fwd[i] + 0.02);
                    if let Some(e) = edge.filter(|e| (e - mid).abs() < 0.045) {
                        target.cross = ((e - mid) / if i == 0 { -0.055 } else { 0.055 }).clamp(-0.4, 0.4);
                    }
                } else {
                    target.level = a.most(b);
                }
            } else if let Some(y) = heel.or(ball) {
                target.level = y;
            }
            sole.level += (target.level - sole.level) * ease;
            sole.grade += (target.grade - sole.grade) * ease;
            sole.cross += (target.cross - sole.cross) * ease;
        }
    }

    /// Finds the floor under each foot of a body that sits: turned as `turned` says (its seat's lean,
    /// and which way it faces), straight down from its seat. Its feet then stand on that floor, the
    /// knees higher on a low seat; they hang over a floor too far below. Looks only.
    pub fn follow_floor(&mut self, area: &mut dyn Region, build: &Build, body: &Body, turned: [f32; 4], dt: f32) {
        let ease = 1.0 - math::exp2(-16.0 * dt * std::f32::consts::LOG2_E);
        let Some(seat) = body.seat.filter(|_| build.legs.len() == 2) else {
            self.floor = [0.0; 2];
            return;
        };
        for i in 0..2 {
            let leg = &build.legs[i];
            let hangs = Build::seated_foot(leg, 0.0);
            // How far below the seat its sole hangs.
            let drop = hangs.1 - (leg.hip - build.seat_drop);
            let ahead = Build::seated_foot(leg, self.floor[i]).0;
            let side = if i == 0 { -0.07 } else { 0.07 };
            let under = [hangs.0 - 0.035, hangs.0 + 0.075, ahead - 0.035, ahead + 0.075].map(|z| [side, 0.0, -z]);
            let floors = body.floors(area, seat.at, turned, under, drop + 0.02).unwrap_or([None; 4]);
            let nearest = floors.into_iter().flatten().reduce(f32::least);
            let rise = nearest.map_or(0.0, |d| (drop - d).clamp(-0.02, drop.most(0.0)));
            self.floor[i] += (rise - self.floor[i]) * ease;
        }
    }

    /// The motion `dt` seconds on, as `body` moved: walking and running against its own paces, the
    /// stride turned as far as the body went over the ground.
    pub fn advance(&mut self, build: &Build, body: Moving, dt: f32) {
        let ease = |rate: f32| 1.0 - math::exp2(-rate * dt * std::f32::consts::LOG2_E);
        let walk = body.walk.most(1e-6);
        let target = if body.sitting { 0.0 } else { (body.across / walk).least(1.0) };
        self.moving += (target - self.moving) * ease(10.0);
        let running = ((body.across - walk) / (body.run - walk).most(1e-4)).clamp(0.0, 1.0);
        self.running += (running - self.running) * ease(6.0);
        self.air += ((!body.on_ground && !body.sitting) as i32 as f32 - self.air) * ease(12.0);
        self.sitting += (body.sitting as i32 as f32 - self.sitting) * ease(8.0);
        self.holding += (body.holding as i32 as f32 - self.holding) * ease(8.0);
        self.up = body.up > 0.0;
        self.time += dt;
        if body.on_ground {
            let st = self.stride(build.shortest_leg());
            let heights = body.across / body.height.most(1e-6);
            self.phase = (self.phase + TAU * dt * heights / gait::travel(st, self.moving.most(target))).rem_euclid(TAU);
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
    /// Inward sweep of the forearm (y) and wrist follow-through (x) on a skinned hand.
    pub inward: [f32; LIMBS],
    pub wrist: [f32; LIMBS],
    /// The palm turned down (y, along the forearm), from facing the body.
    pub roll: [f32; LIMBS],
    /// Extra finger curl as the hands close loosely for a run.
    pub curl: f32,
    /// Each leg at the hip, knee and ankle (x).
    pub hip: [f32; LIMBS],
    pub knee: [f32; LIMBS],
    pub ankle: [f32; LIMBS],
    /// Across a slope (z), and bend at the ball (x) for a boot with articulated toes.
    pub bank: [f32; LIMBS],
    pub toe: [f32; LIMBS],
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
            inward: m4(self.inward, o.inward),
            wrist: m4(self.wrist, o.wrist),
            roll: m4(self.roll, o.roll),
            curl: m(self.curl, o.curl),
            bank: m4(self.bank, o.bank),
            toe: m4(self.toe, o.toe),
            hip: m4(self.hip, o.hip),
            knee: m4(self.knee, o.knee),
            ankle: m4(self.ankle, o.ankle),
            tail: m2(self.tail, o.tail),
        }
    }
}

/// The pose of a body built as `build`, moving as `motion` says.
pub fn pose(build: &Build, motion: &Motion) -> Pose {
    let (m, r) = (motion.moving.clamp(0.0, 1.0), motion.running.clamp(0.0, 1.0));
    let st = motion.stride(build.shortest_leg());
    let phase = motion.phase;
    let legs = &build.legs[..build.legs.len().min(LIMBS)];
    let n_legs = legs.len();
    let breath = math::sin(motion.time * 1.7) * 0.012;
    let quad = build.quadruped();

    // Walking: the legs as the gait plants them, the upper body answering them.
    let ground = motion.ground;
    let mut heights = [0.0; LIMBS];
    for (i, sole) in ground.soles.iter().enumerate().take(n_legs) {
        let fwd = gait::step(&legs[i], phase + i as f32 * PI, st, m).0;
        heights[i] = (sole.level + sole.grade * fwd).clamp(-0.14, 0.16);
    }
    let floor = 0.5 * (ground.soles[0].level + ground.soles[1].level);
    let walk = gait::walk_on(legs, phase, st, m, heights, floor.clamp(-0.10, 0.0));
    let mut walking = Pose { lift: walk.dip, hip: walk.hip, knee: walk.knee, ..Pose::default() };
    for i in 0..n_legs {
        let (planted, u) = gait::stance(phase + gait::limb_offset(i, n_legs, r), st.duty);
        let (roll, toe) = gait::foot_roll(planted, u, m, st);
        let sole = ground.soles.get(i).copied().unwrap_or_default();
        // The stride can stop at any phase. Both shoes settle onto their planes.
        let swing = if planted { 0.0 } else { math::sin(PI * u) };
        let contact = 1.0 - m * swing * swing;
        walking.ankle[i] = -(walk.hip[i] + walk.knee[i]) + roll + contact * math::atan2(sole.grade, 1.0);
        walking.bank[i] = contact * math::atan2(sole.cross, 1.0);
        // Bend at the ball as the heel rises, then uncurl in flight.
        walking.toe[i] = (toe - roll).most(0.0) * contact;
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
        let lean = -(0.027 + 0.073 * r) * m - ground.grade() * (0.12 + 0.27 * m);
        let balance = (0.027 - 0.012 * r) * m * left_planted - 0.22 * ground.cross()
            + motion.turning * m * (0.017 + 0.033 * r);
        let twist = (0.075 + 0.04 * r) * m * math::cos(phase - 0.18);
        walking.chest = [lean + breath, balance, twist];
        // The head looks where it goes: level, and turned back against the chest.
        walking.neck = [-0.7 * lean + 0.02 * m * math::sin(2.0 * phase), -0.8 * walking.chest[2]];
        walking.tail = [0.2, 0.25 * m * math::sin(phase)];
    }
    walking.curl = (0.07 + 0.27 * r) * m;
    for i in 0..build.arms.min(LIMBS) {
        // The arms form a pendulum pair even when stance is much shorter than swing.
        // Shoulder, elbow and wrist reverse in sequence. The elbow trails the torso
        // on the backswing and the hand comes closer to the midline on the way up.
        let a = phase + gait::limb_offset(i, n_legs.max(2), r) - 0.12;
        let forward = -math::cos(a);
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let swing = (0.30 + 0.27 * r) * forward - 0.105 - 0.155 * r;
        // Make room for the rising knee as the chest leans into a climb.
        let climb = ground.grade().most(0.0);
        let out = 0.025 + m * (0.002 + 0.070 * r - 0.034 * forward + 0.12 * ground.cross().abs() + 0.16 * climb);
        walking.shoulder[i] = [swing * m, side * out];
        walking.elbow[i] = 0.16 + m * (0.16 + 0.93 * r - (0.12 + 0.09 * r) * math::cos(a - 0.65));
        walking.inward[i] = side * (0.14 + m * (0.05 + 0.045 * r + 0.12 * forward - 0.10 * climb));
        walking.wrist[i] = -0.07 - m * (0.09 * math::sin(a - 0.32) + 0.05 * r);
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
        for (i, leg) in legs.iter().enumerate() {
            let rise = motion.floor.get(i).copied().unwrap_or(0.0);
            [seated.hip[i], seated.knee[i]] = SEATED;
            if rise != 0.0 && leg.knee {
                let (ahead, below) = Build::seated_foot(leg, rise);
                (seated.hip[i], seated.knee[i]) = gait::leg_ik(ahead, below, leg.thigh, leg.shin);
            }
            seated.ankle[i] = -(seated.hip[i] + seated.knee[i]);
        }
    }
    for i in 0..build.arms.min(LIMBS) {
        let out = if i % 2 == 0 { -1.0 } else { 1.0 };
        seated.shoulder[i] = [0.45, out * 0.05];
        seated.elbow[i] = 0.7;
        if let (Some(arm), Some(leg)) = (build.arm, legs.get(i).filter(|_| n_legs == 2)) {
            let (shoulder, elbow) = arm.on_lap(leg, seated.hip[i], 0.05);
            seated.shoulder[i][0] = shoulder;
            seated.elbow[i] = elbow;
            seated.inward[i] = out * arm.inward;
            // The hand lies as the thigh under it does.
            seated.wrist[i] = (seated.hip[i] - shoulder - elbow - arm.tilt).clamp(-0.6, 1.2);
            seated.roll[i] = out * 1.3;
        }
    }
    let mut pose = walking.mix(air, motion.air.clamp(0.0, 1.0)).mix(seated, motion.sitting.clamp(0.0, 1.0));
    // Holding a handle before it: both arms reach forward to it, a little bent, as the legs go on
    // walking; leaning into it as it pushes.
    let hold = motion.holding.clamp(0.0, 1.0);
    if hold > 0.0 {
        for i in 0..build.arms.min(LIMBS) {
            let out = if i % 2 == 0 { -1.0 } else { 1.0 };
            pose.shoulder[i] = [pose.shoulder[i][0] + (0.95 - pose.shoulder[i][0]) * hold, pose.shoulder[i][1] + (out * 0.08 - pose.shoulder[i][1]) * hold];
            pose.inward[i] *= 1.0 - hold;
            pose.wrist[i] *= 1.0 - hold;
            pose.roll[i] *= 1.0 - hold;
            pose.elbow[i] += (0.45 - pose.elbow[i]) * hold;
        }
        pose.curl *= 1.0 - hold;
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
    crate::compose::quat_mul(a, b)
}

/// The joints the built-in person's hands hang from, in metres of a body 1.7 m tall.
pub fn person_rig() -> Vec<RigJoint> {
    let mut rig = vec![RigJoint { joint: Joint::Chest, parent: None, pivot: [0.0, 0.98, 0.0] }];
    for (i, side) in [(0, -1.0f32), (1, 1.0)] {
        rig.push(RigJoint { joint: Joint::Shoulder(i), parent: Some(Joint::Chest), pivot: [0.178 * side, 1.299, 0.0] });
        rig.push(RigJoint { joint: Joint::Elbow(i), parent: Some(Joint::Shoulder(i)), pivot: [0.212 * side, 1.047, 0.006] });
    }
    rig
}

/// `pose` with something to work with in the hand of arm `limb`, held a little before the body; `through`
/// a stroke of it, from 0 to 1.
pub fn holding(pose: &mut Pose, limb: usize, through: Option<f32>) {
    let (Some(shoulder), Some(elbow)) = (pose.shoulder.get_mut(limb), pose.elbow.get_mut(limb)) else { return };
    // Drawn back a little, then down, then up again.
    let t = through.unwrap_or(1.0).clamp(0.0, 1.0);
    let at = |knots: [f32; 4]| {
        let (k, part) = if t < 0.25 { (0, t / 0.25) } else if t < 0.45 { (1, (t - 0.25) / 0.2) } else { (2, (t - 0.45) / 0.55) };
        knots[k] + (knots[k + 1] - knots[k]) * part * part * (3.0 - 2.0 * part)
    };
    *shoulder = [0.35 * shoulder[0] + at([0.12, 0.45, 0.20, 0.12]), 0.5 * shoulder[1]];
    *elbow = at([0.42, 0.95, -0.30, 0.42]);
    pose.inward[limb] = 0.0;
    pose.wrist[limb] = 0.0;
    pose.roll[limb] = 0.0;
    pose.chest[0] -= at([0.0, 0.0, 0.18, 0.0]);
}

/// Where `hand` is in `pose`, hung from `rig` (`BodySpec::rig`): its middle, the way out of its thumb side
/// and the way its knuckles look, in the metres of the body the rig is of, its root not turned.
pub fn hand(rig: &[RigJoint], pose: &Pose, hand: &crate::character::Hand) -> ([f32; 3], [f32; 3], [f32; 3]) {
    let (mut at, mut along, mut front) = (hand.at, hand.along, hand.front);
    let mut from = [Joint::Elbow(hand.limb), Joint::Shoulder(hand.limb)].iter().find_map(|j| rig.iter().find(|r| r.joint == *j));
    while let Some(r) = from {
        let q = turn(r.joint, pose);
        let turned = |v: [f32; 3]| crate::compose::quat_rotate(q, v);
        let out = turned([0, 1, 2].map(|a| at[a] - r.pivot[a]));
        at = [0, 1, 2].map(|a| r.pivot[a] + out[a]);
        (along, front) = (turned(along), turned(front));
        from = r.parent.and_then(|p| rig.iter().find(|r| r.joint == p));
    }
    (at, along, front)
}

const X: [f32; 3] = [1.0, 0.0, 0.0];
const Y: [f32; 3] = [0.0, 1.0, 0.0];
const Z: [f32; 3] = [0.0, 0.0, 1.0];

/// The turn of `joint` in `pose`, as a quaternion `[x, y, z, w]` about its pivot.
pub fn turn(joint: Joint, pose: &Pose) -> [f32; 4] {
    const ID: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
    match joint {
        Joint::Root => quat_mul(quat_mul(about(Y, pose.body[2]), about(Z, pose.body[1])), about(X, pose.body[0])),
        Joint::Chest => quat_mul(quat_mul(about(Y, pose.chest[2]), about(Z, pose.chest[1])), about(X, pose.chest[0])),
        Joint::Neck => quat_mul(about(Y, pose.neck[1]), about(X, pose.neck[0])),
        Joint::Shoulder(i) => match pose.shoulder.get(i as usize) {
            Some(&[x, z]) => quat_mul(about(Z, z), about(X, x)),
            None => ID,
        },
        Joint::Elbow(i) => pose.elbow.get(i as usize).map_or(ID, |&a| quat_mul(about(Y, pose.inward[i as usize]), about(X, a))),
        Joint::Hip(i) => pose.hip.get(i as usize).map_or(ID, |&a| about(X, a)),
        Joint::Knee(i) => pose.knee.get(i as usize).map_or(ID, |&a| about(X, a)),
        Joint::Ankle(i) => pose.ankle.get(i as usize).map_or(ID, |&a| quat_mul(about(X, a), about(Z, pose.bank[i as usize]))),
        Joint::Tail => quat_mul(about(Y, pose.tail[1]), about(X, pose.tail[0])),
    }
}

//! The vehicles tour (`--vehicles-tour folder [--behind]`): each of phase N's and O's new things is
//! put on the garden's lawn and worked as a player at the keyboard would work it, in the window's
//! own frames and on its own clock: the axes are the keys' (W/S, A/D, the arrows; Shift the first
//! button), held for some seconds a leg. After each leg a screenshot, and a line in `tour.txt`:
//! how far it went, how high over the ground it is, how far it leans and turned, the frame rate.
//!
//! The handcart is pushed by its handle, the sled led by its lead (`F` on it, then walking), the
//! strider ridden, the quadcopter flown, the jet kart driven.

use super::*;


/// How the player takes the thing: by a standing control, from its first seat, or by pressing `F`
/// on it (its own `interact`) and walking.
#[derive(Clone, Copy, PartialEq)]
enum How {
    Stand,
    Sit,
    Lead,
}

/// One leg of a ride: keys held for `seconds` (`axes` as W/S, A/D and the arrows give them), or
/// walking ahead (the sled), `F` pressed on the thing as it begins.
struct Leg {
    name: &'static str,
    seconds: f32,
    axes: [f32; 3],
    buttons: u32,
    walk: bool,
    press: bool,
}

const fn leg(name: &'static str, seconds: f32, axes: [f32; 3]) -> Leg {
    Leg {
        name,
        seconds,
        axes,
        buttons: 0,
        walk: false,
        press: false,
    }
}

struct Ride {
    name: &'static str,
    module: &'static str,
    /// Where it is put (x, z) and which way it faces (its front, -z, turned by `yaw`).
    at: [f32; 2],
    yaw: f32,
    how: How,
    legs: Vec<Leg>,
}

enum Phase {
    Arrive,
    Settle(Instant),
    Go {
        gone: f32,
        frames: Vec<f32>,
        from: [f32; 3],
        ahead: [f32; 3],
    },
    Shot(usize),
}

#[derive(Resource)]
pub(super) struct DriveTour {
    folder: PathBuf,
    rides: Vec<Ride>,
    ride: usize,
    leg: usize,
    phase: Phase,
    written: String,
    id: Option<u32>,
}

impl DriveTour {
    pub(super) fn new(folder: PathBuf) -> DriveTour {
        use std::f32::consts::FRAC_PI_2;
        // Facing east (yaw -π/2: its front, -z, turned to +x), as the engine's tests drive them.
        let east = -FRAC_PI_2;
        let rides = vec![
            Ride {
                name: "handcart",
                module: "elements/modules/cart.wasm",
                at: [36.0, 46.4],
                yaw: 0.0,
                how: How::Stand,
                legs: vec![
                    leg("pushed", 3.0, [1.0, 0.0, 0.0]),
                    leg("turned-left", 2.0, [1.0, 1.0, 0.0]),
                    leg("pulled-back", 2.0, [-1.0, 0.0, 0.0]),
                ],
            },
            Ride {
                name: "sled",
                module: "elements/modules/sled.wasm",
                at: [30.0, 52.0],
                yaw: east,
                how: How::Lead,
                legs: vec![
                    Leg {
                        name: "lead-taken",
                        seconds: 0.5,
                        axes: [0.0; 3],
                        buttons: 0,
                        walk: false,
                        press: true,
                    },
                    Leg {
                        name: "led",
                        seconds: 4.0,
                        axes: [0.0; 3],
                        buttons: 0,
                        walk: true,
                        press: false,
                    },
                    Leg {
                        name: "let-go",
                        seconds: 2.0,
                        axes: [0.0; 3],
                        buttons: 0,
                        walk: true,
                        press: true,
                    },
                ],
            },
            Ride {
                name: "strider",
                module: "elements/modules/strider.wasm",
                at: [26.0, 42.0],
                yaw: east,
                how: How::Sit,
                legs: vec![
                    leg("standing", 1.0, [0.0; 3]),
                    leg("walked", 4.0, [1.0, 0.0, 0.0]),
                    leg("turned-left", 3.0, [1.0, 1.0, 0.0]),
                ],
            },
            Ride {
                name: "quadcopter",
                module: "elements/modules/copter.wasm",
                at: [30.0, 46.0],
                yaw: east,
                how: How::Sit,
                legs: vec![
                    leg("at-rest", 0.5, [0.0; 3]),
                    // W held: its lever up, to the top in two seconds.
                    leg("lever-up", 2.0, [1.0, 0.0, 0.0]),
                    // S a moment, then nothing held: the lever stays where it was left.
                    leg("lever-eased", 0.6, [-1.0, 0.0, 0.0]),
                    leg("left-alone", 3.0, [0.0; 3]),
                    leg("turned-left", 1.5, [0.0, 1.0, 0.0]),
                    leg("turn-let-go", 2.0, [0.0; 3]),
                    // The up arrow: a plane's stick pushed, its nose down.
                    leg("arrow-up", 2.0, [0.0, 0.0, -1.0]),
                    leg("lever-down", 3.0, [-1.0, 0.0, 0.0]),
                    leg("landed", 4.0, [0.0; 3]),
                ],
            },
            Ride {
                name: "jet-kart",
                module: "elements/modules/jetkart.wasm",
                at: [24.0, 50.0],
                yaw: east,
                how: How::Sit,
                legs: vec![
                    leg("thrust", 3.0, [1.0, 0.0, 0.0]),
                    leg("steered-left", 2.0, [1.0, 1.0, 0.0]),
                    Leg {
                        name: "braked",
                        seconds: 2.0,
                        axes: [0.0; 3],
                        buttons: 1,
                        walk: false,
                        press: false,
                    },
                ],
            },
        ];
        DriveTour {
            folder,
            rides,
            ride: 0,
            leg: 0,
            phase: Phase::Arrive,
            written: String::new(),
            id: None,
        }
    }
}

/// Which way the thing faces (its front, -z) and how far it leans from upright (radians).
fn heading_and_lean(world: &World, id: u32) -> Option<([f32; 3], f32)> {
    let tf = world.find(id)?.transform();
    let ahead = tf.local_to_world_dir([0.0, 0.0, -1.0]);
    let up = tf.local_to_world_dir([0.0, 1.0, 0.0]);
    let n = (up[0] * up[0] + up[1] * up[1] + up[2] * up[2])
        .sqrt()
        .max(1e-6);
    Some((ahead, (up[1] / n).clamp(-1.0, 1.0).acos()))
}

fn the_player_state(player: &Player, time: f32) -> PlayerState {
    let b = &player.body;
    let feet = b.feet.map(|c| c as f32);
    PlayerState {
        feet,
        eye: [feet[0], feet[1] + 0.9 * b.size, feet[2]],
        look: [-b.yaw.sin(), 0.0, -b.yaw.cos()],
        velocity: b.velocity,
        size: b.size,
        grounded: b.on.is_some(),
        holding_use: false,
        target: 0,
        aim: feet,
        time,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn drive_tour(
    mut commands: Commands,
    mut tour: ResMut<DriveTour>,
    mut player: ResMut<Player>,
    mut world: NonSendMut<Live>,
    mut chunks: ResMut<Chunks>,
    live: Res<LiveScene>,
    sculpt: Res<Sculpt>,
    time: Res<Time>,
    mut exit: MessageWriter<AppExit>,
) {
    let tour = &mut *tour;
    let me = sculpt.player_id.as_str();
    match &mut tour.phase {
        Phase::Arrive => {
            let Some(ride) = tour.rides.get(tour.ride) else {
                std::fs::write(tour.folder.join("tour.txt"), &tour.written)
                    .expect("tour.txt written");
                print!("{}", tour.written);
                exit.write(AppExit::Success);
                return;
            };
            let person = sizes()[1];
            // Beside where it will be, then it is put down and taken.
            let mut combined = world.0.combined();
            let mut body = Body::standing(
                &mut combined,
                [ride.at[0] as f64, 2.0, ride.at[1] as f64 + 3.0],
                person,
            )
            .expect("the area asked");
            body.yaw = ride.yaw;
            drop(combined);
            let place = live::Action::Place {
                module: ride.module.into(),
                pos: [ride.at[0], 0.0, ride.at[1]],
                yaw: ride.yaw,
                rot: None,
                scale: 1.0,
                fitted: false,
                opening: None,
                seed: Some(5),
                params: Vec::new(),
            };
            let id = match world.0.apply_settled(
                live::Actor {
                    id: me,
                    body: &mut body,
                },
                place,
            ) {
                live::Outcome::Done(s) => s.added.first().copied(),
                other => {
                    tour.written += &format!("{}: not put down: {other:?}\n", ride.name);
                    None
                }
            };
            let Some(id) = id else {
                tour.ride += 1;
                return;
            };
            let outcome = match ride.how {
                How::Sit => {
                    if let Some(p) = world.0.seat_place(id, 0) {
                        let mut combined = world.0.combined();
                        if let Ok(b) = Body::standing(
                            &mut combined,
                            [p.at[0] as f64, p.at[1] as f64 + 1.0, p.at[2] as f64 + 0.6],
                            person,
                        ) {
                            body.feet = b.feet;
                        }
                    }
                    Some(world.0.apply(
                        live::Actor {
                            id: me,
                            body: &mut body,
                        },
                        live::Action::Sit { id, seat: 0 },
                    ))
                }
                How::Stand => {
                    if let Some(c) = world.0.control_place(id, 0) {
                        let mut combined = world.0.combined();
                        if let Ok(b) = Body::standing(
                            &mut combined,
                            [c.at[0] as f64, c.at[1] as f64 + 1.0, c.at[2] as f64 + 0.35],
                            person,
                        ) {
                            body.feet = b.feet;
                        }
                    }
                    Some(world.0.apply(
                        live::Actor {
                            id: me,
                            body: &mut body,
                        },
                        live::Action::Work {
                            id,
                            control: 0,
                            inputs: plateau_engine::Inputs::default(),
                            dt: 1.0 / 60.0,
                        },
                    ))
                }
                How::Lead => {
                    // Just ahead of its lead's eye, facing the way it will be led.
                    let p = world
                        .0
                        .find(id)
                        .map(|e| e.pos)
                        .unwrap_or([ride.at[0], 0.0, ride.at[1]]);
                    let (dx, dz) = (-ride.yaw.sin(), -ride.yaw.cos());
                    let mut combined = world.0.combined();
                    if let Ok(b) = Body::standing(
                        &mut combined,
                        [
                            (p[0] + 1.2 * dx) as f64,
                            p[1] as f64 + 1.0,
                            (p[2] + 1.2 * dz) as f64,
                        ],
                        person,
                    ) {
                        body.feet = b.feet;
                    }
                    None
                }
            };
            if let Some(o) = outcome
                && !o.is_done()
            {
                tour.written += &format!("{}: not taken: {o:?}\n", ride.name);
            }
            (
                player.body,
                player.pitch,
                player.eye,
                player.focus,
                player.intent,
            ) = (body, -0.25, None, None, Intent::default());
            chunks.clear_made();
            tour.id = Some(id);
            tour.leg = 0;
            tour.phase = Phase::Settle(Instant::now());
        }
        Phase::Settle(arrived) => {
            if chunks.counts.waiting == 0 && arrived.elapsed() > Duration::from_millis(1500)
                || arrived.elapsed() > Duration::from_secs(60)
            {
                tour.phase = begin_leg(tour, &mut world, &mut player, &live, me);
            }
        }
        Phase::Go {
            gone,
            frames,
            from,
            ahead,
        } => {
            let ride = &tour.rides[tour.ride];
            let leg = &ride.legs[tour.leg];
            let id = tour.id.expect("a ride has its thing");
            let dt = time.delta_secs().clamp(1e-3, 0.1);
            *gone += dt;
            frames.push(time.delta_secs());
            if leg.walk {
                player.intent = Intent {
                    forward: 1.0,
                    ..Intent::default()
                };
            } else if ride.how != How::Lead && (leg.axes.iter().any(|&a| a != 0.0) || leg.buttons != 0 || frames.len() == 1) {
                // As the window does: worked while a key is held, and once more as it is let go; between,
                // the world's clock works its control with what was last held.
                let inputs = plateau_engine::Inputs {
                    control: 0,
                    axes: leg.axes.to_vec(),
                    buttons: leg.buttons,
                };
                let o = world.0.apply(
                    live::Actor {
                        id: me,
                        body: &mut player.body,
                    },
                    live::Action::Work {
                        id,
                        control: 0,
                        inputs,
                        dt,
                    },
                );
                if let live::Outcome::Denied(why) = o
                    && frames.len() == 1
                {
                    tour.written += &format!("{}/{}: {why}\n", ride.name, leg.name);
                }
            }
            if *gone < leg.seconds {
                return;
            }
            player.intent = Intent::default();
            let now = world.0.find(id).map(|e| e.pos).unwrap_or(*from);
            let (ahead_now, lean) = heading_and_lean(&world.0, id).unwrap_or((*ahead, 0.0));
            let turned = (ahead[0] * ahead_now[2] - ahead[2] * ahead_now[0])
                .clamp(-1.0, 1.0)
                .asin();
            let over = world
                .0
                .ground_height(now[0], now[2])
                .map_or(f32::NAN, |g| now[1] - g);
            let (dx, dz) = (now[0] - from[0], now[2] - from[2]);
            let feet = player.body.feet;
            let hand = [
                feet[0] as f32,
                feet[1] as f32 + 0.5 * player.body.size,
                feet[2] as f32,
            ];
            let lead = ((hand[0] - now[0]).powi(2)
                + (hand[1] - now[1]).powi(2)
                + (hand[2] - now[2]).powi(2))
            .sqrt();
            frames.sort_by(f32::total_cmp);
            let mean = frames.iter().sum::<f32>() / frames.len() as f32;
            let vertical = world.0.vehicle(id).map_or(0.0, |v| v.v[1]);
            let said = player
                .said
                .as_ref()
                .map_or(String::new(), |(s, _)| format!("; said \"{s}\""));
            tour.written += &format!(
                "{}/{}: went {:.2} m across the ground (east {dx:+.2}, south {dz:+.2}), rose {:+.2} m (going {vertical:+.1} m/s up), {over:.2} m over the ground, leaning {:.2} rad, \
                 turned {turned:+.2} rad (+ right), {:.1} m/s; player {:.1} m from it; {:.0} frames a second, worst {:.0} ms{said}\n",
                ride.name,
                leg.name,
                (dx * dx + dz * dz).sqrt(),
                now[1] - from[1],
                lean,
                (dx * dx + dz * dz).sqrt() / gone.max(1e-3),
                lead,
                1.0 / mean,
                frames[frames.len() - 1] * 1000.0,
            );
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(
                    tour.folder.join(format!("{}-{}.png", ride.name, leg.name)),
                ));
            tour.phase = Phase::Shot(15);
        }
        Phase::Shot(left) => {
            if *left > 0 {
                *left -= 1;
                return;
            }
            tour.leg += 1;
            if tour.leg < tour.rides[tour.ride].legs.len() {
                tour.phase = begin_leg(tour, &mut world, &mut player, &live, me);
                return;
            }
            if tour.rides[tour.ride].how != How::Lead {
                world.0.apply(
                    live::Actor {
                        id: me,
                        body: &mut player.body,
                    },
                    live::Action::Leave,
                );
            }
            tour.ride += 1;
            tour.phase = Phase::Arrive;
        }
    }
}

fn begin_leg(
    tour: &mut DriveTour,
    world: &mut Live,
    player: &mut Player,
    live: &LiveScene,
    me: &str,
) -> Phase {
    let ride = &tour.rides[tour.ride];
    let leg = &ride.legs[tour.leg];
    let id = tour.id.expect("a ride has its thing");
    player.said = None;
    if leg.press {
        let ps = the_player_state(player, live.elapsed);
        for a in world.0.interact(
            live::Actor {
                id: me,
                body: &mut player.body,
            },
            &ps,
            id,
            0,
        ) {
            if let Some(s) = a.said {
                player.say(s);
            }
        }
    }
    let from = world.0.find(id).map(|e| e.pos).unwrap_or([0.0; 3]);
    let ahead = heading_and_lean(&world.0, id).map_or([0.0, 0.0, -1.0], |h| h.0);
    Phase::Go {
        gone: 0.0,
        frames: Vec::new(),
        from,
        ahead,
    }
}

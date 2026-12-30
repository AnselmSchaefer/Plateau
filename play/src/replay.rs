//! `--replay <log>.jsonl`: plays an action log again in the window, one action every
//! `EVERY` seconds (clock lines use their own duration), from where and as whom each was done, so what a player
//! saw (chunks remade, carved elements drawn, settling) is seen again at its pace. Slow frames are
//! printed with the action they followed; the worst is printed at the end, and the window closes,
//! unless `--replay-until N` is given: then it stops after action `N` and the window is played on
//! by hand from there.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use plateau_engine::body::Body;
use plateau_engine::live::{Action, Actor, Logged, TICK_HZ, World};

use crate::chunks::Chunks;
use crate::{Live, Player};

/// Seconds between actions: a held stroke's pace (`sculpt_input`'s 0.14 s).
const EVERY: f32 = 0.14;
/// A frame slower than this is printed.
const SLOW: Duration = Duration::from_millis(50);

#[derive(Resource)]
pub struct Replay {
    pub log: Vec<Logged>,
    pub next: usize,
    pub wait: f32,
    pub last: Option<Instant>,
    pub worst: (Duration, u64),
    pub slow: usize,
    pub done_at: Option<Instant>,
    /// The last action played, if not all; the window is then left to play.
    pub until: Option<u64>,
}

impl Replay {
    /// Includes the initial pause and the wait for the last chunks to be drawn.
    /// Only handing back control with `--replay-until` resumes the frame clock.
    pub fn drives_clock(&self) -> bool {
        self.next != usize::MAX
    }

    pub fn new(log: Vec<Logged>, until: Option<u64>) -> Replay {
        let log = match until {
            Some(n) => log.into_iter().take_while(|l| l.seq <= n).collect(),
            None => log,
        };
        Replay { log, next: 0, wait: 2.0, last: None, worst: (Duration::ZERO, 0), slow: 0, done_at: None, until }
    }
}

fn delay(action: &Action) -> f32 {
    match action {
        Action::BeginTick => 0.0,
        Action::Advance { ticks } | Action::Tick { ticks } => *ticks as f32 / TICK_HZ,
        _ => EVERY,
    }
}

// The window has one body for all the players of a recording: it is each one's own while they act,
// with the character they play as, as `World::apply_as` makes it (hand test, G20: ann walked on at
// the pace of the tiny bea had become).
// Clock and settling lines have no new viewpoint. In a session log the
// clock's placeholder feet can be kilometres from the last player.
fn follow(world: &World, body: &mut Body, line: &Logged) {
    if matches!(line.action, Action::BeginTick | Action::Tick { .. } | Action::Settle) {
        return;
    }
    if let Some(theirs) = world.body_of(&line.player.id) {
        *body = theirs.clone();
    }
    body.feet = line.player.feet;
    body.size = line.player.size;
    body.yaw = line.player.yaw;
    body.velocity = [0.0; 3];
    world.sync_body_profile(&line.player.id, body);
}

pub fn replay_log(mut replay: ResMut<Replay>, mut player: ResMut<Player>, mut world: NonSendMut<Live>, chunks: Res<Chunks>, time: Res<Time>, mut exit: MessageWriter<AppExit>) {
    // Played to its end, the window left to play by hand.
    if !replay.drives_clock() {
        return;
    }
    let now = Instant::now();
    let seq = replay.next.checked_sub(1).and_then(|i| replay.log.get(i)).map_or(0, |l| l.seq);
    if let Some(last) = replay.last.replace(now) {
        let took = now - last;
        if took > SLOW && replay.next > 0 {
            replay.slow += 1;
            eprintln!("slow frame {:.0} ms after action {seq} ({} chunks waiting)", took.as_secs_f32() * 1000.0, chunks.counts.waiting);
        }
        if took > replay.worst.0 && replay.next > 0 {
            replay.worst = (took, seq);
        }
    }
    if let Some(at) = replay.done_at {
        if replay.until.is_some() {
            if replay.next != usize::MAX {
                eprintln!("replayed {} actions (to {}); the window is yours", replay.log.len(), replay.until.unwrap_or(0));
                replay.next = usize::MAX;
            }
            return;
        }
        if at.elapsed() > Duration::from_secs(3) && chunks.counts.waiting == 0 {
            eprintln!("replayed {} actions; worst frame {:.0} ms after action {}; {} slow frames", replay.log.len(), replay.worst.0.as_secs_f32() * 1000.0, replay.worst.1, replay.slow);
            exit.write(AppExit::Success);
        }
        return;
    }
    replay.wait -= time.delta_secs();
    if replay.wait > 0.0 {
        return;
    }
    let Some(line) = replay.log.get(replay.next).cloned() else {
        replay.done_at = Some(now);
        return;
    };
    replay.wait = delay(&line.action);
    replay.next += 1;
    let player = &mut *player;
    follow(&world.0, &mut player.body, &line);
    let started = Instant::now();
    let outcome = world.0.apply(Actor { id: &line.player.id, body: &mut player.body }, line.action);
    let took = started.elapsed();
    if took > SLOW {
        eprintln!("action {} took {:.0} ms: {:?}", line.seq, took.as_secs_f32() * 1000.0, outcome.said());
    }
}

#[test]
fn clock_lines_take_their_recorded_time_and_hand_back_the_clock_after_replay() {
    let mut replay = Replay::new(vec![], Some(0));
    assert!(replay.drives_clock());
    assert_eq!(delay(&Action::BeginTick), 0.0);
    assert_eq!(delay(&Action::Advance { ticks: 2 }), 2.0 / TICK_HZ);
    assert_eq!(delay(&Action::Tick { ticks: 1 }), 1.0 / TICK_HZ);
    assert_eq!(delay(&Action::Undo), EVERY);
    replay.next = usize::MAX;
    assert!(!replay.drives_clock());
}

#[test]
fn the_window_is_each_player_of_a_recording_with_their_own_character() {
    let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let kept = here.join("engine/tests/corpus/machines");
    let save = plateau_engine::edit::WorldSave::load(&kept.join("island.plateau")).unwrap();
    let mut world = World::open(save, None, here, plateau_engine::Limits::default(), plateau_engine::modules::ModuleCheck::Strict, 1.7).unwrap().0;
    let log = plateau_engine::live::ActionLog::read(&kept.join("island.jsonl")).unwrap();
    let pace = |world: &World, who: &str| {
        let own = plateau_engine::body::BodyProfile::from_spec(&world.active_character(who).unwrap().spec);
        (own.walk, own.run, own.radius)
    };
    let of = |body: &Body| (body.walk_speed(), body.run_speed(), body.radius());
    let mut body = Body::of_size(1.7);
    for line in &log {
        follow(&world, &mut body, line);
        world.apply(Actor { id: &line.player.id, body: &mut body }, line.action.clone());
        if line.seq == 17 {
            assert_eq!((body.size, of(&body)), (0.017, pace(&world, "bea")));
        }
    }
    // Its last lines are the clock's: the view stays at the bench ann cut.
    let bench = &log[21].player;
    assert_eq!((body.feet, body.size, body.yaw), (bench.feet, bench.size, bench.yaw));
    // The window's from here on: the Strong Person's pace and breadth, not the Nimble Tiny's.
    assert_eq!(of(&body), pace(&world, "ann"));
    assert!(body.walk_speed() > 1.0);
}

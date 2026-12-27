//! The world the window shows: its own (`Held::Own`), or a copy of a server's, shared with who else is
//! in it (`Held::Shared`, R5: `--connect`). Both are read as the one `World` they deref to, and changed
//! through `Held::apply`.
//!
//! In a shared world nothing but the server's lines, and what the player asks (guessed until it
//! answers), may change what the world knows, or this copy comes apart from the server's. So the
//! scripts' clock is the server's, and the window tells it fifteen times a second where its player is
//! and what they look at. What the lines moved is drawn evenly between them (`scene::Paced`).

use std::collections::BTreeMap;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::prelude::*;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::PrimaryWindow;
use plateau_engine::body::Body;
use plateau_engine::live::projects::ID_IN_USE;
use plateau_engine::live::{Action, Actor, Gaze, Outcome, Summary, World};
use plateau_engine::{Inputs, START};
use plateau_net::client::{Online, Options, Standing, stand};
use plateau_net::files::Cache;
use plateau_net::left::Left;

use crate::{Live, Player};

/// How often, in seconds, the server is told where the player is, and that they go on working what
/// they work.
const TELLS: f32 = 1.0 / 15.0;
/// How long what is worked is worked by one action, at most (`Action::Work`).
const MOST_WORK: f32 = 0.25;

/// Names, to the window that comes in after this one, the file of what this one had done that the server's
/// world may lack (`plateau_net::left`).
const LEFT: &str = "PLATEAU_LEFT";
/// How long a window that comes in again goes on trying to.
const COMES_BACK_WITHIN: Duration = Duration::from_secs(120);

/// How long a window must have been in a world to come in again by itself.
const ANEW_AFTER: Duration = Duration::from_secs(15);

pub enum Held {
    Own(Box<World>),
    Shared(Box<Shared>),
}

impl Deref for Held {
    type Target = World;
    fn deref(&self) -> &World {
        match self {
            Held::Own(w) => w,
            Held::Shared(s) => &s.online.replica.world,
        }
    }
}

impl DerefMut for Held {
    fn deref_mut(&mut self) -> &mut World {
        match self {
            Held::Own(w) => w,
            Held::Shared(s) => &mut s.online.replica.world,
        }
    }
}

impl Held {
    pub fn shared(&self) -> Option<&Shared> {
        match self {
            Held::Own(_) => None,
            Held::Shared(s) => Some(s),
        }
    }

    pub fn shared_mut(&mut self) -> Option<&mut Shared> {
        match self {
            Held::Own(_) => None,
            Held::Shared(s) => Some(s),
        }
    }

    /// The actor does `action`. In a shared world what comes of it is what is guessed; of what is not
    /// guessed the server's answer comes later (`Shared::news`), and until then it is done.
    pub fn apply(&mut self, actor: Actor<'_>, action: Action) -> Outcome {
        match self {
            Held::Own(w) => w.apply(actor, action),
            Held::Shared(s) => s.apply(actor.body, action),
        }
    }

    /// Whether something asked is not answered yet, so that the world may not show it.
    pub fn awaits(&self) -> bool {
        self.shared().is_some_and(|s| s.online.awaits())
    }
}

/// What is worked, as the server was last told.
struct Worked {
    id: u32,
    inputs: Inputs,
    /// How long it was worked since.
    owed: f32,
}

pub struct Shared {
    pub online: Online,
    worked: Option<Worked>,
    /// How long ago the server was told where the player is.
    quiet: f32,
    came: Instant,
    /// What came of what the window before this one left, to be told once.
    pub taken_up: Option<String>,
    /// What the server refused of what was asked for a building, and why.
    refused: Vec<(Action, String)>,
}

/// What the window before this one left, if it left anything: read once.
fn left_before() -> Option<Left> {
    let path = std::env::var_os(LEFT)?;
    Left::take_from(Path::new(&path)).inspect_err(|e| eprintln!("what was done before cannot be read: {e}")).ok()
}

impl Shared {
    /// Comes in to a server's world; the player's body, where they stand in it. What the window before
    /// this one left is done once more.
    pub fn join(options: Options) -> Result<(Shared, Body), String> {
        let left = left_before();
        let since = Instant::now();
        let mut online = loop {
            match Online::join(options.clone(), &mut |how| eprintln!("{how}")) {
                Ok(online) => break online,
                // It was there a moment ago: what was left is not given up for one that starts slowly.
                Err(why) if left.is_some() && since.elapsed() < COMES_BACK_WITHIN => {
                    eprintln!("not in yet: {why}");
                    std::thread::sleep(Duration::from_secs(3));
                }
                Err(why) => return Err(why),
            }
        };
        let mut body = stand(&mut online.replica, START[0], START[1]);
        let taken_up = left.and_then(|left| online.take_up(left, &mut body));
        if let Some(said) = &taken_up {
            eprintln!("{said}");
        }
        online.act(&mut body, Action::Join);
        Ok((Shared { online, worked: None, quiet: 0.0, came: Instant::now(), taken_up, refused: Vec::new() }, body))
    }

    fn apply(&mut self, body: &mut Body, action: Action) -> Outcome {
        let done = || Outcome::Done(Summary::default());
        match action {
            // `F` is pressed as a whole, with what is looked at (`press`); the session settles.
            Action::Interact { .. } | Action::Settle => done(),
            Action::Work { id, control, inputs, dt } => {
                if let Some(w) = self.worked.as_mut().filter(|w| w.id == id && w.inputs == inputs) {
                    w.owed += dt;
                    if w.owed < TELLS {
                        return done();
                    }
                }
                let owed = self.worked.take().filter(|w| w.id == id && w.inputs == inputs).map_or(dt, |w| w.owed);
                self.worked = Some(Worked { id, inputs: inputs.clone(), owed: 0.0 });
                self.online.act(body, Action::Work { id, control, inputs, dt: owed.min(MOST_WORK) }).unwrap_or_else(done)
            }
            action => {
                if matches!(action, Action::Leave) {
                    self.worked = None;
                }
                self.online.act(body, action).unwrap_or_else(done)
            }
        }
    }

    /// Takes the server's lines since the last frame, and does to `body` what they did to the player.
    pub fn poll(&mut self, body: &mut Body) {
        self.online.poll();
        self.online.replica.take_moved(body);
    }

    /// Tells the server, when it is time to (`dt` on), where the player is and what they look at.
    pub fn tell(&mut self, body: &mut Body, dt: f32, gaze: impl FnOnce() -> Gaze) {
        self.quiet += dt;
        if self.quiet >= TELLS {
            self.quiet = (self.quiet - TELLS).min(TELLS);
            self.online.walk(body, gaze());
        }
    }

    /// `F` pressed at what `gaze` is on.
    pub fn press(&mut self, body: &mut Body, gaze: Gaze) {
        self.online.act(body, Action::Press { gaze });
    }

    /// What the server has made of what was asked, to be said; whether it refused to have something
    /// worked.
    pub fn news(&mut self) -> (Vec<String>, bool) {
        let mut let_go = false;
        let mut said = Vec::new();
        for answer in self.online.take_answers() {
            let worked = matches!(answer.action, Action::Work { .. });
            if worked && matches!(answer.outcome, Outcome::Denied(_)) {
                let_go = true;
                self.worked = None;
            }
            if answer.action.is_building()
                && let Outcome::Denied(why) = &answer.outcome
            {
                self.refused.push((answer.action.clone(), why.clone()));
                if why == ID_IN_USE {
                    continue;
                }
            }
            // Working it says nothing each time; that it cannot be is said.
            if (!worked || let_go)
                && let Some(s) = answer.outcome.said().filter(|s| !s.is_empty())
            {
                said.push(s.to_string());
            }
        }
        (said, let_go)
    }

    /// What was refused of a building since it was last asked, and why.
    pub fn take_refused(&mut self) -> Vec<(Action, String)> {
        std::mem::take(&mut self.refused)
    }

    /// Who else is in the world, by name.
    pub fn others(&self) -> impl Iterator<Item = (&String, &Body)> {
        let me = self.online.replica.me();
        self.online.replica.world.players.iter().filter(move |(p, _)| *p != me)
    }

    /// Who else is in, and how it stands with the server, for the HUD.
    pub fn standing(&self) -> String {
        let others: Vec<&str> = self.others().map(|(p, _)| p.as_str()).collect();
        let with = if others.is_empty() { "alone here".to_string() } else { format!("with {}", others.join(", ")) };
        let how = match self.online.standing() {
            Standing::Here => String::new(),
            Standing::Lost { since } => format!("  /  THE SERVER IS LOST, looked for again and again since {}: what you do is sent once it is back", lasted(since.elapsed())),
            Standing::Over { why, .. } => format!("  /  OVER: {why}"),
        };
        format!("{}: {with}{how}", self.online.world)
    }

    /// Why the window is to come in again from the start, if it is. (Not if it has only just come in:
    /// it would do nothing else.)
    pub fn starts_anew(&self) -> Option<&str> {
        match self.online.standing() {
            Standing::Over { again: true, why } if self.came.elapsed() > ANEW_AFTER => Some(why),
            _ => None,
        }
    }
}

/// Whether the window is to come in again: the app ends, and `come_in_again` starts it anew.
pub static AGAIN: AtomicBool = AtomicBool::new(false);

/// Where the window that comes in after this one finds what this one left.
static LEFT_AT: OnceLock<PathBuf> = OnceLock::new();

fn lasted(time: Duration) -> String {
    match time.as_secs() {
        s @ 0..=99 => format!("{s} s"),
        s => format!("{} min", s / 60),
    }
}

/// Ends the app to come in again, when there is no going on as it is.
pub fn seek_again(world: NonSend<Live>, player: Res<Player>, mut exit: MessageWriter<AppExit>) {
    if let Some(why) = world.0.shared().and_then(Shared::starts_anew)
        && !AGAIN.swap(true, Relaxed)
    {
        eprintln!("coming in again: {why}");
        if let Some(shared) = world.0.shared() {
            let path = Cache::of_user().0.join(format!("left-{}.json", std::process::id()));
            match Left::of(&shared.online, &player.body).keep_at(&path) {
                Ok(()) => drop(LEFT_AT.set(path)),
                Err(e) => eprintln!("what the server has not is lost: {}: {e}", path.display()),
            }
        }
        exit.write(AppExit::Success);
    }
}

/// Leaves the world as the app ends, so that what is carried is put down at once.
pub fn leave(mut exits: MessageReader<AppExit>, mut world: NonSendMut<Live>, mut player: ResMut<Player>) {
    if exits.read().count() > 0
        && !AGAIN.load(Relaxed)
        && let Some(shared) = world.0.shared_mut()
    {
        shared.online.leave(&mut player.body);
        // It is on its way before the program ends.
        std::thread::sleep(Duration::from_millis(200));
    }
}

/// `--connect --tour folder`: a picture every two seconds, eight of them, of whoever is nearest. On the
/// way the player holds a plot, says hello, lets them build in it and fences it for good, by the keys anyone
/// would press.
#[derive(Resource)]
pub struct Watch {
    folder: PathBuf,
    next: f32,
    taken: u32,
}

impl Watch {
    pub fn new(folder: PathBuf) -> Watch {
        Watch { folder, next: 6.0, taken: 0 }
    }
}

#[allow(clippy::too_many_arguments)]
pub fn watch(
    mut commands: Commands,
    time: Res<Time>,
    window: Single<Entity, With<PrimaryWindow>>,
    world: NonSend<Live>,
    mut player: ResMut<Player>,
    mut watch: ResMut<Watch>,
    mut keys: MessageWriter<KeyboardInput>,
    mut exit: MessageWriter<AppExit>,
) {
    let here = player.body.feet;
    let way = |b: &Body| [b.feet[0] - here[0], b.feet[2] - here[2]];
    let nearest = world.0.shared().and_then(|s| s.others().map(|(_, b)| way(b)).min_by(|a, b| a[0].hypot(a[1]).total_cmp(&b[0].hypot(b[1]))));
    if let Some([x, z]) = nearest {
        player.body.yaw = (-x).atan2(-z) as f32;
    }
    if time.elapsed_secs() < watch.next {
        return;
    }
    watch.next += 2.0;
    if watch.taken == 8 {
        exit.write(AppExit::Success);
        return;
    }
    watch.taken += 1;
    let path = watch.folder.join(format!("{:02}.png", watch.taken));
    commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
    let mut turn = |key_code: KeyCode, logical_key: Key, text: Option<&str>, state: ButtonState| {
        keys.write(KeyboardInput { key_code, logical_key, state, text: text.map(Into::into), repeat: false, window: *window });
    };
    let mut press = |key_code: KeyCode, logical_key: Key, text: Option<&str>| {
        for state in [ButtonState::Pressed, ButtonState::Released] {
            turn(key_code, logical_key.clone(), text, state);
        }
    };
    match watch.taken {
        1 => press(KeyCode::Digit4, Key::Character("4".into()), Some("4")),
        3 => {
            press(KeyCode::Enter, Key::Enter, None);
            // None of it does what its key does when one is not talking (`4`, `b`, `p`).
            press(KeyCode::KeyB, Key::Character("b".into()), Some("Grüße! 4bp"));
        }
        4 => press(KeyCode::Enter, Key::Enter, None),
        5 => press(KeyCode::Digit5, Key::Character("5".into()), Some("5")),
        // Held from one picture to the next, for `Shift+4`.
        6 => turn(KeyCode::ShiftLeft, Key::Shift, None, ButtonState::Pressed),
        7 => press(KeyCode::Digit4, Key::Character("$".into()), Some("$")),
        _ => {}
    }
}

/// The window started anew as it was, its place taken by the new one.
pub fn come_in_again() -> ! {
    // A server that is starting is not hammered.
    std::thread::sleep(Duration::from_secs(1));
    let mut again = std::process::Command::new(std::env::current_exe().expect("the window's own program"));
    again.args(std::env::args_os().skip(1)).env_remove(LEFT);
    if let Some(path) = LEFT_AT.get() {
        again.env(LEFT, path);
    }
    #[cfg(unix)]
    {
        let why = std::os::unix::process::CommandExt::exec(&mut again);
        eprintln!("plateau-play: {why}");
        std::process::exit(1);
    }
    #[cfg(not(unix))]
    {
        let code = again.status().ok().and_then(|s| s.code()).unwrap_or(1);
        std::process::exit(code);
    }
}

/// Where another player is drawn: going there from where they were drawn as the server last told of
/// them, as evenly as its lines come.
#[derive(Default)]
pub struct Trails(BTreeMap<String, Trail>);

struct Trail {
    from: [f64; 3],
    to: [f64; 3],
    since: f64,
}

impl Trails {
    /// How long a step of theirs takes to be drawn: a little more than it is until the next is told.
    const PACE: f64 = 0.1;

    /// Where `player`, standing at `feet`, is drawn at `now`.
    pub fn drawn(&mut self, player: &str, feet: [f64; 3], size: f32, now: f64) -> [f64; 3] {
        let trail = match self.0.get_mut(player) {
            Some(t) => t,
            None => self.0.entry(player.to_string()).or_insert(Trail { from: feet, to: feet, since: now }),
        };
        let t = ((now - trail.since) / Self::PACE).clamp(0.0, 1.0);
        let drawn = [0, 1, 2].map(|a| trail.from[a] + (trail.to[a] - trail.from[a]) * t);
        if trail.to != feet {
            let leap = (0..3).map(|a| (feet[a] - trail.to[a]).powi(2)).sum::<f64>().sqrt();
            let from = if leap > 3.0 * f64::from(size) { feet } else { drawn };
            *trail = Trail { from, to: feet, since: now };
            return from;
        }
        drawn
    }

    /// `player` is drawn at `at`, not on the way there.
    pub fn put(&mut self, player: &str, at: [f64; 3]) {
        self.0.insert(player.to_string(), Trail { from: at, to: at, since: 0.0 });
    }

    pub fn keep(&mut self, here: &dyn Fn(&str) -> bool) {
        self.0.retain(|p, _| here(p));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_player_walks_evenly_though_told_of_in_steps() {
        let (mut trails, mut last, mut steps) = (Trails::default(), 0.0, Vec::new());
        // Told every fourth frame of a step of 0.2 m.
        for frame in 0..120 {
            let feet = [f64::from(frame / 4) * 0.2, 0.0, 0.0];
            let at = trails.drawn("ann", feet, 1.7, f64::from(frame) / 60.0)[0];
            steps.push(at - last);
            last = at;
        }
        let (least, most) = steps[60..].iter().fold((f64::MAX, f64::MIN), |(l, m), s| (l.min(*s), m.max(*s)));
        assert!(least > 0.03 && most < 0.07, "{least} to {most} m a frame");
    }

    #[test]
    fn who_is_put_elsewhere_is_there() {
        let mut trails = Trails::default();
        trails.drawn("ann", [0.0; 3], 1.7, 0.0);
        assert_eq!(trails.drawn("ann", [50.0, 0.0, 0.0], 1.7, 0.1), [50.0, 0.0, 0.0]);
    }
}

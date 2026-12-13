//! `plateau-bot`: a player no one plays, for machines without a screen. It walks about a server's world,
//! builds and drives, and holds its copy of the world against the server's, to the bit: whether a
//! Raspberry Pi and a PC agree is seen by letting them play together.
//!
//! ```text
//! plateau-bot <server[:port]> --name <name> [--password <word>] [--seconds <n>] [--only-walk] [--plot] [--seed <n>]
//! ```
//!
//! `--plot`: it holds a plot about where it comes in, as one who builds does.
//!
//! With `PLATEAU_SPANS` set it tells each frame slower than `spans::SLOW` as it happens, by what took
//! its time, and as it leaves where all its time went, by the engine's spans (`plateau_net::spans`).

use std::process::ExitCode;
use std::time::{Duration, Instant};

use plateau_engine::live::{Action, Outcome, stake_at};
use plateau_net::client::{Online, Options, Standing, stand};
use plateau_net::wander::Wanderer;

/// How often it steps, as a window draws.
const FRAME: f32 = 1.0 / 30.0;
/// Where it walks about, unless it is told: where a window's player starts, a little aside.
const HOME: [f64; 2] = [36.0, 54.0];
/// What it answers whoever speaks to it.
const HELLO: &str = "hello";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("plateau-bot: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let (mut server, mut name, mut password, mut seconds, mut builds, mut seed) = (None, None, String::new(), None::<f32>, true, 1);
    let mut plot = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut needs = |what: &str| args.next().ok_or(format!("{arg} takes {what}"));
        match arg.as_str() {
            "--name" | "--player" => name = Some(needs("a name")?),
            "--password" => password = needs("a word")?,
            "--seconds" => seconds = Some(needs("a number")?.parse().map_err(|_| "--seconds takes a number")?),
            "--seed" => seed = needs("a number")?.parse().map_err(|_| "--seed takes a number")?,
            "--only-walk" => builds = false,
            "--plot" => plot = true,
            other if other.starts_with('-') => return Err(format!("there is no option {other}")),
            _ => server = Some(arg),
        }
    }
    let server = server.ok_or("which server? plateau-bot <server[:port]> --name <name>")?;
    let name = name.ok_or("--name: by which name?")?;
    plateau_net::spans::start();
    let options = Options { password, ..Options::new(&server, &name)? };
    let mut online = Online::join(options, &mut |how| eprintln!("{how}"))?;
    online.replica.world.runtime.leave_undrawn(true);
    let mut body = stand(&mut online.replica, HOME[0], HOME[1]);
    online.act(&mut body, Action::Join);
    eprintln!("{name} is in {}", online.world);
    if plot {
        let stake = stake_at(&body, None);
        if let Some(Outcome::Denied(why)) = online.act(&mut body, stake) {
            eprintln!("no plot: {why}");
        }
    }
    let mut wanderer = Wanderer::new(seed, builds);
    let began = Instant::now();
    let (mut next, mut told) = (Instant::now(), Instant::now());
    let mut slowest = Duration::ZERO;
    while seconds.is_none_or(|s| began.elapsed().as_secs_f32() < s) {
        next += Duration::from_secs_f32(FRAME);
        let at = Instant::now();
        if let Standing::Over { why, .. } = online.poll() {
            return Err(why.clone());
        }
        wanderer.step(&mut online, &mut body, HOME, FRAME);
        for (who, text) in online.take_heard() {
            eprintln!("{who}: {text}");
            if !text.starts_with(HELLO) {
                let _ = online.say(&format!("{HELLO}, {who}"));
            }
        }
        let _ = online.replica.take_changes();
        slowest = slowest.max(at.elapsed());
        if let Some(slow) = plateau_net::spans::frame(at.elapsed()) {
            eprintln!("{name}: {slow}");
        }
        if told.elapsed() >= Duration::from_secs(10) {
            told = Instant::now();
            let c = online.replica.counts();
            let standing = if matches!(online.standing(), Standing::Lost { .. }) { " (the server is lost)" } else { "" };
            eprintln!(
                "line {}: {} things built, {} refused; {} of {} lines put it back, held back {} times; the slowest frame {} ms{standing}",
                online.replica.seq(),
                wanderer.done,
                wanderer.refused,
                c.put_back,
                c.lines,
                c.held,
                slowest.as_millis()
            );
            slowest = Duration::ZERO;
        }
        match next.checked_duration_since(Instant::now()) {
            Some(wait) => std::thread::sleep(wait),
            None => next = Instant::now(),
        }
    }
    online.leave(&mut body);
    // What was said last is on its way.
    std::thread::sleep(Duration::from_millis(300));
    eprintln!("{name} has left, having agreed with the server to the end");
    if let Some(spans) = plateau_net::spans::report() {
        eprintln!("{name}'s time, by span:\n{spans}");
    }
    Ok(())
}

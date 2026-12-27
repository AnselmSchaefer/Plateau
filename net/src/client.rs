//! A player's side: coming in to a server, and a copy of its world kept as it is there (`Online`). A
//! window shows that copy and asks changes of it; a player without a window (`plateau-bot`) does the
//! same with nothing to show.
//!
//! The connection is read and written by threads of their own, so no frame waits for it. Lost, it is
//! sought again in the background; meanwhile the player goes on in their copy, and what they ask
//! is sent once the server is back (`Session::resume`), however long that takes. If it has let them
//! go by then, or was started again, or the copy came apart from the server's world (it compares
//! them), there is only to come in afresh: `poll` says so, and what was asked goes with them (`left`).

use std::collections::{BTreeMap, VecDeque};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel, sync_channel};
use std::time::{Duration, Instant};

use plateau_engine::body::Body;
use plateau_engine::gallery::Row;
use plateau_engine::live::{Action, Gaze, Outcome};
use plateau_engine::modules::sha256_hex;
use plateau_engine::session::{Line, Replica, Submission};
use plateau_engine::{Limits, SIZES};
use tungstenite::protocol::Role;

use crate::files::{self, Cache};
use crate::left::Things;
use crate::shows::{self, Showing};
use crate::talk::{self, Asked, Ear, Heard, Mouth, Told, written};

/// How long is waited for a server to answer at all.
const ANSWERS_WITHIN: Duration = Duration::from_secs(5);
/// How long a file, or the world, is waited for as one comes in.
const GIVES_WITHIN: Duration = Duration::from_secs(60);
/// How often, at most, the others are shown what this player has in hand.
const SHOWS_EVERY: Duration = Duration::from_millis(66);
/// How often a lost server is looked for: at first, and once it has been gone for a minute.
const SOUGHT_EVERY: [Duration; 2] = [Duration::from_millis(500), Duration::from_secs(4)];
/// The most lines taken at once: more wait for the next frame.
const MOST_AT_ONCE: usize = 64;
/// The most messages heard and not yet taken.
const MOST_HEARD: usize = 8192;

/// Where to go, and as whom.
#[derive(Clone, Debug)]
pub struct Options {
    /// `host` or `host:port`.
    pub server: String,
    pub name: String,
    pub password: String,
    /// What this player's keys are made of (`secret_of_user`): told to no one.
    pub secret: String,
    pub cache: Cache,
}

impl Options {
    pub fn new(server: &str, name: &str) -> Result<Options, String> {
        Ok(Options { server: server.into(), name: name.into(), password: String::new(), secret: secret_of_user()?, cache: Cache::of_user() })
    }

    /// The address with its port.
    fn address(&self) -> String {
        let has_port = self.server.rsplit_once(':').is_some_and(|(host, port)| port.parse::<u16>().is_ok() && (!host.contains(':') || host.ends_with(']')));
        if has_port { self.server.clone() } else { format!("{}:{}", self.server, crate::PORT) }
    }
}

/// What this user's keys are made of: made once, and kept where only they can read it.
pub fn secret_of_user() -> Result<String, String> {
    let at = |v: &str| std::env::var_os(v).filter(|v| !v.is_empty()).map(PathBuf::from);
    let folder = at("XDG_CONFIG_HOME").or_else(|| at("HOME").map(|h| h.join(".config"))).or_else(|| at("APPDATA")).ok_or("there is nowhere to keep your key")?;
    secret_in(&folder.join("plateau"))
}

fn secret_in(folder: &Path) -> Result<String, String> {
    let path = folder.join("key");
    let why = |e: std::io::Error| format!("{}: {e}", path.display());
    match std::fs::read_to_string(&path) {
        Ok(key) if key.trim().len() >= 32 => return Ok(key.trim().to_string()),
        Ok(_) => return Err(format!("{}: that is no key", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(why(e)),
    }
    let key = talk::secret();
    std::fs::create_dir_all(folder).map_err(why)?;
    let mut open = std::fs::OpenOptions::new();
    open.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut open, 0o600);
    open.open(&path).and_then(|mut f| std::io::Write::write_all(&mut f, key.as_bytes())).map_err(why)?;
    Ok(key)
}

/// A connection that has said who it is.
struct Dialled {
    ear: Ear,
    mouth: Mouth,
    world: String,
    life: String,
    began: u64,
}

/// Why a server was not reached: for now, or for good (it said no).
enum No {
    Yet(String),
    Never(String),
    /// Not as it was, but afresh.
    Afresh(String),
}

impl No {
    fn why(self) -> String {
        match self {
            No::Yet(why) | No::Never(why) | No::Afresh(why) => why,
        }
    }
}

fn dial(options: &Options, back: Option<(u64, u64)>) -> Result<Dialled, No> {
    let address = options.address();
    let yet = |e: &dyn std::fmt::Display| No::Yet(format!("{address}: {e}"));
    let mut stream = Err(No::Yet(format!("{address}: no such address")));
    for at in address.to_socket_addrs().map_err(|e| yet(&e))? {
        stream = TcpStream::connect_timeout(&at, ANSWERS_WITHIN).map_err(|e| yet(&e));
        if stream.is_ok() {
            break;
        }
    }
    let stream = stream?;
    let set = || stream.set_nodelay(true).and_then(|()| stream.set_read_timeout(Some(ANSWERS_WITHIN))).and_then(|()| stream.set_write_timeout(Some(GIVES_WITHIN)));
    set().map_err(|e| yet(&e))?;
    let (socket, _) =
        tungstenite::client::client_with_config(format!("ws://{address}/"), stream, Some(talk::config(talk::MOST_TOLD))).map_err(|e| yet(&e))?;
    let mouth = Mouth::new(socket.get_ref(), Role::Client, written(&Asked::Here)).map_err(|e| yet(&e))?;
    let mut ear = Ear(socket);
    let (id, life, began, world, salt) = match ear.word::<Told>().map_err(|e| yet(&e))? {
        Told::Server { version, engine, id, life, began, world, salt, .. } if version == talk::VERSION && engine == talk::ENGINE => (id, life, began, world, salt),
        Told::Server { .. } => return Err(No::Never(format!("{address} runs another version of Plateau: build both from the same commit"))),
        Told::Over { why, .. } => return Err(No::Never(why)),
        _ => return Err(yet(&"it is no server of Plateau's")),
    };
    mouth.say(written(&Asked::Hello {
        version: talk::VERSION,
        engine: talk::ENGINE.into(),
        name: options.name.clone(),
        // To each server its own, so that none can come to another as this player.
        key: sha256_hex(format!("{} {id}", options.secret).as_bytes()),
        password: talk::mixed(&options.password, &salt),
        back,
    }));
    ear.0.get_ref().set_read_timeout(Some(GIVES_WITHIN)).map_err(|e| yet(&e))?;
    Ok(Dialled { ear, mouth, world, life, began })
}

/// What is heard of a server once one is in.
enum News {
    Lines(Vec<Line>),
    Shown(Vec<(String, Showing)>),
    Said(String, String),
    Lost(No),
}

/// A connection one is in by.
struct Link {
    mouth: Mouth,
    news: Receiver<News>,
}

impl Link {
    /// Listens on, from a thread of its own.
    fn new(dialled: Dialled) -> Result<Link, String> {
        let Dialled { mut ear, mouth, .. } = dialled;
        ear.0.get_ref().set_read_timeout(Some(talk::GONE_AFTER)).map_err(|e| e.to_string())?;
        let (tell, news) = sync_channel(MOST_HEARD);
        std::thread::Builder::new()
            .name("listens".into())
            .spawn(move || {
                loop {
                    let heard = match ear.word::<Told>() {
                        Ok(Told::Lines(lines)) => News::Lines(lines),
                        Ok(Told::Shown(shown)) => News::Shown(shown),
                        Ok(Told::Said { who, text }) => News::Said(who, text),
                        Ok(Told::Here) => continue,
                        Ok(Told::Over { why, again }) => News::Lost(if again { No::Afresh(why) } else { No::Never(why) }),
                        Ok(_) => News::Lost(No::Yet("it said what was not to be said now".into())),
                        Err(why) => News::Lost(No::Yet(why)),
                    };
                    let over = matches!(heard, News::Lost(_));
                    if tell.send(heard).is_err() || over {
                        return;
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Link { mouth, news })
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // Its listener ends as the server closes its side, or falls silent.
        let _ = self.mouth.say(written(&Asked::Here));
    }
}

/// How it stands with the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Standing {
    /// In its world.
    Here,
    /// Not heard for so long; sought.
    Lost { since: Instant },
    /// There is no going on from here; whether one may come in afresh, and why.
    Over { again: bool, why: String },
}

/// What the server made of something one asked, where that was not known at once: it is not guessed,
/// or it came out otherwise than guessed.
#[derive(Clone, Debug)]
pub struct Answer {
    pub action: Action,
    pub outcome: Outcome,
}

type Sought = Receiver<Result<(Dialled, Vec<Line>), No>>;

/// A copy of a server's world, kept as the world is there.
pub struct Online {
    pub replica: Replica,
    /// What the world is called.
    pub world: String,
    /// The folder of the world's files.
    pub root: PathBuf,
    /// The modules that may be placed, or become.
    pub placed: Vec<String>,
    /// What the server's Gallery says of them: what is searched here as it is there.
    pub rows: Vec<Row>,
    /// Which start of the server this is a copy of, and where the world's clock stood then.
    pub(crate) life: String,
    pub(crate) began: u64,
    /// What the last thing asked and answered came to.
    pub(crate) came_to: Option<(u64, Outcome)>,
    /// What the things were that the player's changes named, as they made them (`left`).
    pub(crate) things: Things,
    options: Options,
    link: Option<Link>,
    sought: Option<Sought>,
    lines: VecDeque<Line>,
    /// What each thing asked and not answered was guessed to come to.
    guessed: VecDeque<(u64, Option<Outcome>)>,
    answers: Vec<Answer>,
    standing: Standing,
    /// What the others have in hand, as last shown.
    shown: BTreeMap<String, Showing>,
    /// What the server was last told this player has in hand, and when.
    shows: Option<(Showing, Instant)>,
    heard: Vec<(String, String)>,
    /// When this player last spoke, each time.
    spoke: VecDeque<Instant>,
}

impl Online {
    /// Comes in to the server, its files fetched if they are not here yet, its world opened. `say` is
    /// told how it goes.
    pub fn join(options: Options, say: &mut dyn FnMut(&str)) -> Result<Online, String> {
        let mut dialled = dial(&options, None).map_err(No::why)?;
        let said = |told: Told, what: &str| match told {
            Told::Over { why, .. } => why,
            _ => format!("the server did not give {what}"),
        };
        let word = |ear: &mut Ear| loop {
            match ear.hear::<Told>() {
                Ok(Heard::Word(Told::Here)) => {}
                other => return other,
            }
        };
        let (files, rows) = match word(&mut dialled.ear)? {
            Heard::Word(Told::Files { files, rows }) => (files, rows),
            Heard::Word(other) => return Err(said(other, "its files")),
            Heard::Bytes(_) => return Err("the server sent a file no one asked for".into()),
        };
        files::check(&files)?;
        let mut lacking: Vec<_> = files.iter().filter(|f| !options.cache.has(&f.sha256)).collect();
        lacking.sort_by(|a, b| a.sha256.cmp(&b.sha256));
        lacking.dedup_by(|a, b| a.sha256 == b.sha256);
        if !lacking.is_empty() {
            say(&format!("fetching {} of {} files ({} kB)", lacking.len(), files.len(), lacking.iter().map(|f| f.bytes).sum::<u64>() / 1000));
        }
        for f in &lacking {
            dialled.mouth.say(written(&Asked::Give { sha256: f.sha256.clone() }));
            match word(&mut dialled.ear)? {
                Heard::Bytes(bytes) if sha256_hex(&bytes) == f.sha256 => {
                    options.cache.keep(&bytes).map_err(|e| format!("{}: {e}", options.cache.0.display()))?;
                }
                Heard::Bytes(_) => return Err(format!("{} came otherwise than the server said it is", f.path)),
                Heard::Word(other) => return Err(said(other, &f.path)),
            }
        }
        let root = options.cache.lay_out(&files).map_err(|e| format!("{}: {e}", options.cache.0.display()))?;
        say("opening the world");
        dialled.mouth.say(written(&Asked::Ready));
        let joining = match word(&mut dialled.ear)? {
            Heard::Word(Told::Joined(joining)) => joining,
            Heard::Word(other) => return Err(said(other, "its world")),
            Heard::Bytes(_) => return Err("the server sent a file no one asked for".into()),
        };
        // Heard while the world is opened, the lines wait.
        let (world, life, began) = (dialled.world.clone(), dialled.life.clone(), dialled.began);
        let link = Link::new(dialled)?;
        let replica = Replica::join(&options.name, &joining, &root, Limits::default()).map_err(|e| format!("{e:#}"))?;
        let placed = files.into_iter().filter(|f| f.placed).map(|f| f.path).collect();
        Ok(Online { replica, world, root, placed, rows, life, began, came_to: None, things: Things::default(), options, link: Some(link), sought: None, lines: VecDeque::new(), guessed: VecDeque::new(), answers: Vec::new(), standing: Standing::Here, shown: BTreeMap::new(), shows: None, heard: Vec::new(), spoke: VecDeque::new() })
    }

    pub fn standing(&self) -> &Standing {
        &self.standing
    }

    /// `body`'s player does `action` (`Replica::act`): asked of the server, or once it is back.
    pub fn act(&mut self, body: &mut Body, action: Action) -> Option<Outcome> {
        // No number that is none can be written down, so the server could not read it.
        if !action.is_finite() || !body.feet.iter().all(|c| c.is_finite()) {
            return Some(Outcome::Denied("no one can do that".into()));
        }
        self.things.note(&self.replica.world, &action);
        let (asked, outcome) = self.replica.act(body, action);
        self.guessed.push_back((asked.tag, outcome.clone()));
        self.ask(asked);
        outcome
    }

    /// `body`'s player is where it is, looking at what `gaze` says (`Replica::walk`). Not while the
    /// server is lost: where they walked meanwhile matters only when it is back.
    pub fn walk(&mut self, body: &mut Body, gaze: Gaze) {
        if self.standing == Standing::Here {
            let asked = self.replica.walk(body, gaze);
            self.ask(asked);
        }
    }

    /// What this player has in hand, for the others to see: told when it is another than was told last,
    /// and not more often than is seen.
    pub fn show(&mut self, showing: &Showing) {
        let Some(link) = self.link.as_ref().filter(|_| self.standing == Standing::Here) else { return };
        if self.shows.as_ref().is_some_and(|(last, at)| last == showing || at.elapsed() < SHOWS_EVERY) {
            return;
        }
        link.mouth.say(written(&Asked::Show(showing.clone())));
        self.shows = Some((showing.clone(), Instant::now()));
    }

    /// What `who` has in hand, if they showed anything.
    pub fn shown(&self, who: &str) -> Option<&Showing> {
        self.shown.get(who).filter(|_| self.replica.world.players.contains_key(who))
    }

    /// Says `text` to those near: who they are, as far as this copy knows; or why it was not said.
    pub fn say(&mut self, text: &str) -> Result<Vec<String>, &'static str> {
        let text = shows::said(text).ok_or("nothing was said")?;
        let link = self.link.as_ref().filter(|_| self.standing == Standing::Here).ok_or("the server is lost: no one hears you")?;
        let me = self.replica.me();
        let players = &self.replica.world.players;
        let here = players.get(me).ok_or("you are not in the world yet")?.feet;
        // The server passes on no more than that.
        let lately = Duration::from_secs_f32(shows::SAID_AT_ONCE / shows::SAID_A_SECOND);
        self.spoke.retain(|at| at.elapsed() < lately);
        if self.spoke.len() >= shows::SAID_AT_ONCE as usize {
            return Err("not so fast");
        }
        self.spoke.push_back(Instant::now());
        link.mouth.say(written(&Asked::Say(text)));
        Ok(players.iter().filter(|(p, b)| *p != me && shows::hears(here, b.feet)).map(|(p, _)| p.clone()).collect())
    }

    /// What others near have said since: who, and what.
    pub fn take_heard(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.heard)
    }

    /// Whether something asked, other than walking, is not answered yet.
    pub fn awaits(&self) -> bool {
        !self.guessed.is_empty()
    }

    /// What the server has made since of what was asked, where that is news (`Answer`).
    pub fn take_answers(&mut self) -> Vec<Answer> {
        std::mem::take(&mut self.answers)
    }

    fn note_answers(&mut self, lines: &[Line]) {
        for line in lines.iter().filter(|l| l.player.id == self.replica.me() && l.epoch == self.replica.epoch()) {
            let Some(tag) = line.tag else { continue };
            self.came_to = Some((tag, line.outcome.clone()));
            while self.guessed.front().is_some_and(|(t, _)| *t < tag) {
                self.guessed.pop_front();
            }
            if self.guessed.front().is_some_and(|(t, _)| *t == tag) {
                let (_, guessed) = self.guessed.pop_front().expect("the one looked at");
                // What both did is one answer, though others' changes made its numbers differ.
                if guessed.is_none_or(|g| g.is_done() != line.outcome.is_done()) {
                    self.answers.push(Answer { action: line.action.clone(), outcome: line.outcome.clone() });
                }
            }
        }
    }

    fn ask(&mut self, asked: Submission) {
        if let Some(link) = &self.link {
            link.mouth.say(written(&Asked::Do(Box::new(asked))));
        }
    }

    /// Takes what has come of the server since, and applies it to the copy. How it stands then. (What
    /// the world did to the player's body is `Replica::take_moved`'s to give.)
    pub fn poll(&mut self) -> &Standing {
        if matches!(self.standing, Standing::Over { .. }) {
            return &self.standing;
        }
        self.listen();
        self.seek();
        let n = self.lines.len().min(MOST_AT_ONCE);
        if n > 0 {
            let lines: Vec<Line> = self.lines.drain(..n).collect();
            self.note_answers(&lines);
            if let Err(e) = self.replica.receive(&lines) {
                self.over(true, format!("this copy of the world came apart from the server's {e}"));
            }
        }
        &self.standing
    }

    /// Whether lines wait to be taken: the copy is behind the server's world.
    pub fn is_behind(&self) -> bool {
        !self.lines.is_empty()
    }

    fn over(&mut self, again: bool, why: String) {
        (self.link, self.sought) = (None, None);
        self.standing = Standing::Over { again, why };
    }

    fn listen(&mut self) {
        loop {
            let Some(link) = &self.link else { return };
            match link.news.try_recv() {
                Ok(News::Lines(lines)) => self.lines.extend(lines),
                Ok(News::Shown(shown)) => self.shown.extend(shown),
                Ok(News::Said(who, text)) => self.heard.push((who, text)),
                Ok(News::Lost(No::Never(why))) => return self.over(false, why),
                Ok(News::Lost(No::Afresh(why))) => return self.over(true, why),
                Ok(News::Lost(No::Yet(_))) | Err(TryRecvError::Disconnected) => {
                    self.link = None;
                    self.standing = Standing::Lost { since: Instant::now() };
                }
                Err(TryRecvError::Empty) => return,
            }
        }
    }

    /// Looks for the server again while it is lost, on a thread of its own; back, says again what it
    /// has not answered.
    fn seek(&mut self) {
        let Standing::Lost { since } = self.standing else { return };
        let Some(sought) = &self.sought else {
            // Every line heard is taken first: from there on the server is to tell.
            if self.lines.is_empty() {
                let (tell, sought) = channel();
                let (options, back, life) = (self.options.clone(), (self.replica.epoch(), self.replica.seq()), self.life.clone());
                let after = SOUGHT_EVERY[usize::from(since.elapsed() > Duration::from_secs(60))];
                std::thread::spawn(move || {
                    let _ = tell.send(go_back(&options, back, &life, after));
                });
                self.sought = Some(sought);
            }
            return;
        };
        match sought.try_recv() {
            Ok(Ok((dialled, lines))) => {
                self.sought = None;
                match Link::new(dialled) {
                    Ok(link) => self.link = Some(link),
                    Err(_) => return,
                }
                self.lines.extend(lines);
                self.shows = None;
                self.standing = Standing::Here;
                let again: Vec<Submission> = self.replica.unanswered().cloned().collect();
                for asked in again {
                    self.ask(asked);
                }
            }
            Ok(Err(No::Never(why))) => self.over(false, why),
            Ok(Err(No::Afresh(why))) => self.over(true, why),
            Ok(Err(No::Yet(_))) | Err(TryRecvError::Disconnected) => self.sought = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// Leaves the world, saying so: what is carried is put down now, not when the server has waited
    /// long enough.
    pub fn leave(&mut self, body: &mut Body) {
        if self.standing == Standing::Here {
            self.act(body, Action::Depart);
        }
    }
}

/// One try at coming back as the connection `back` says one was (after a moment: a server that is
/// starting, or a network coming up, is not hammered).
fn go_back(options: &Options, back: (u64, u64), life: &str, after: Duration) -> Result<(Dialled, Vec<Line>), No> {
    std::thread::sleep(after);
    let mut dialled = dial(options, Some(back))?;
    if dialled.life != life {
        return Err(No::Afresh("the server was started again".into()));
    }
    loop {
        match dialled.ear.word::<Told>().map_err(No::Yet)? {
            Told::Here => {}
            Told::Back(lines) => return Ok((dialled, lines)),
            Told::Over { why, .. } => return Err(No::Never(why)),
            _ => return Err(No::Afresh("you were gone too long: come in again".into())),
        }
    }
}

/// Someone who has just come in: as the world has them if they are still in it, else where they last
/// stood in it, else on the ground about `(x, z)`, a person tall. Each name has its own place there (two may come at once, and
/// neither see the other yet), unless someone stands in it or it is up on something.
pub fn stand(replica: &mut Replica, x: f64, z: f64) -> Body {
    if let Some(body) = replica.world.body_of(replica.me()) {
        return body.clone();
    }
    let me = replica.me().to_string();
    if let Some(body) = replica.world.back_where_they_stood(&me) {
        return body;
    }
    let size = SIZES[1].1;
    let first = replica.me().bytes().fold(7u32, |n, b| n.wrapping_mul(31).wrapping_add(b.into())) % 16;
    let world = &mut replica.world;
    let land = world.atlas.land().map(|l| l.landscape.height(x as f32, z as f32).max(l.landscape.sea) as f64);
    let height = land.unwrap_or(40.0).max(30.0) + 10.0;
    let mut at = |x: f64, z: f64| Body::standing(&mut world.combined(), [x, height, z], size).unwrap_or_else(|_| Body { feet: [x, height, z], ..Body::of_size(size) });
    let middle = at(x, z);
    let places: Vec<Body> = (0..16)
        .map(|k| {
            let k = (first + k) % 16;
            let (way, off) = (f64::from(k % 8) * std::f64::consts::FRAC_PI_4, if k < 8 { 1.6 } else { 3.2 });
            at(x + off * way.cos(), z + off * way.sin())
        })
        .filter(|b| (b.feet[1] - middle.feet[1]).abs() < 0.5)
        .collect();
    let free = |b: &Body| world.players.values().all(|o| (0..3).map(|a| (o.feet[a] - b.feet[a]).powi(2)).sum::<f64>() > 1.0);
    places.into_iter().find(free).unwrap_or(middle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_found_by_its_name_alone() {
        let at = |server: &str| Options { server: server.into(), name: "ann".into(), password: String::new(), secret: String::new(), cache: Cache(PathBuf::new()) }.address();
        assert_eq!(at("potato"), format!("potato:{}", crate::PORT));
        assert_eq!(at("192.168.1.20:9000"), "192.168.1.20:9000");
        assert_eq!(at("[::1]"), format!("[::1]:{}", crate::PORT));
        assert_eq!(at("[::1]:9000"), "[::1]:9000");
    }
}

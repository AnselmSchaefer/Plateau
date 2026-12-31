//! The server: one world's session, on one thread (the hall), and whoever has come to play in it, each
//! read and written by threads of their own.
//!
//! ```text
//!  a client ── listens ──► Event ──► the hall: each player's queue ── in turn ──► Session
//!     ▲                                                                              │
//!     └────────── speaks ◄──────────────── Lines, to everyone who has joined ◄───────┘
//! ```
//!
//! - **In turn**: a player's submissions wait in their own queue. Each player in turn has one taken, as
//!   long as they have asked no more than `ASKED_A_SECOND` and their asking has cost the hall no
//!   more than `SHARE` of its time. Nothing is dropped (a change left out would leave what follows
//!   without sense), so who asks too much waits for themselves; with `MOST_QUEUED` waiting, their
//!   connection is ended.
//! - **The clock** runs as time passes while anyone is in the world, `TICKS` a line. If the hall cannot
//!   keep up, the world goes slower, for all alike.
//! - **Gone**: a player whose connection is lost stands where they were for `Options::kept_for`; back by then,
//!   they go on (`Session::resume`). After it they leave the world (`Session::depart`).
//! - **Names** are whose first used them: the key that came with one is remembered (hashed) beside the
//!   save, and no other key may use it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use plateau_engine::character::CharacterCatalog;
use plateau_engine::edit::WorldSave;
use plateau_engine::gallery::Row;
use plateau_engine::live::{Action, ActionLog, MOST_TICKS, TICK_HZ, World};
use plateau_engine::modules::{ModuleCheck, relative_to_root, sha256_hex};
use plateau_engine::session::{Session, Submission};
use plateau_engine::{ElementCatalog, Limits, Region, SIZES};
use tungstenite::Message;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::protocol::Role;

use crate::files::{self, Cache, File};
use crate::shows::{self, SAID_A_SECOND, SAID_AT_ONCE, Showing};
use crate::talk::{self, Asked, Ear, Mouth, Told, written};

/// Ticks of the world's clock a line: twenty lines a second.
const TICKS: u32 = 3;
const _: () = assert!(TICKS <= MOST_TICKS);
/// How far behind its time the clock may be before the world simply goes slower, in seconds.
const MOST_BEHIND: f32 = 0.25;
/// How many submissions a second are taken of a player (a window sends some fifteen steps of walking,
/// and its player's changes), and how many at once.
const ASKED_A_SECOND: f32 = 40.0;
const ASKED_AT_ONCE: f32 = 80.0;
/// The part of the hall's time one player's submissions may take, and how much of it they may have
/// saved up, in seconds. One heavy change is always made; the next waits its worth.
const SHARE: f32 = 0.35;
const MOST_SAVED: f32 = 1.0;
/// The most submissions waiting in one player's queue.
const MOST_QUEUED: usize = 2048;
/// How long the hall takes submissions before it looks at its clock again.
const SITTING: Duration = Duration::from_millis(25);
/// How long who does not finish coming in is waited for.
const COMING_IN: Duration = Duration::from_secs(10);

/// What a server is told as it starts.
#[derive(Clone, Debug)]
pub struct Options {
    pub listen: String,
    /// What is played, its modules named as they lie under `root`.
    pub save: WorldSave,
    pub root: PathBuf,
    /// Where it is kept.
    pub save_to: PathBuf,
    /// Every change written down, if a file is named.
    pub log: Option<PathBuf>,
    pub password: Option<String>,
    pub most_players: usize,
    pub save_every: Duration,
    /// How long a player whose connection is lost is kept in the world (`KEPT_FOR`).
    pub kept_for: Duration,
    /// Where walking is checked (`Session::watch`).
    pub watch: bool,
    pub cache: Cache,
}

impl Options {
    pub const KEPT_FOR: Duration = Duration::from_secs(30);

    /// `save`, played from the modules under `root` and kept at `save_to`, on this machine alone.
    pub fn new(save: WorldSave, root: PathBuf, save_to: PathBuf) -> Options {
        Options {
            listen: format!("127.0.0.1:{}", crate::PORT),
            save,
            root,
            save_to,
            log: None,
            password: None,
            most_players: 16,
            save_every: Duration::from_secs(60),
            kept_for: Options::KEPT_FOR,
            watch: true,
            cache: Cache::of_user(),
        }
    }
}

/// How a server is doing.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    /// The last line, and the world's hash after it.
    pub seq: u64,
    pub hash: u64,
    /// Who is in the world, and whether their connection stands.
    pub players: Vec<(String, bool)>,
}

enum Event {
    Came { conn: u64, hello: Hello, mouth: Mouth },
    Said { conn: u64, asked: Asked },
    Gone { conn: u64, why: String },
    Standing(Sender<Standing>),
    Stop,
}

struct Hello {
    name: String,
    key: String,
    back: Option<(u64, u64)>,
}

/// A server at work, on threads of its own.
pub struct Server {
    pub at: SocketAddr,
    events: Sender<Event>,
    hall: Option<JoinHandle<Result<(), String>>>,
    stopped: Arc<AtomicBool>,
}

impl Server {
    /// Opens the world and lets players in. Returns once they can come, or with why they cannot.
    pub fn start(options: Options) -> Result<Server, String> {
        let at = options.listen.to_socket_addrs().map_err(|e| format!("{}: {e}", options.listen))?.next().ok_or("no such address")?;
        let listener = TcpListener::bind(at).map_err(|e| format!("{at}: {e}"))?;
        let at = listener.local_addr().map_err(|e| e.to_string())?;
        let (events, heard) = channel();
        let (ready, opened) = channel();
        let door = Door {
            events: events.clone(),
            id: String::new(),
            life: talk::secret(),
            began: options.save.clock,
            world: String::new(),
            password: options.password.clone(),
            open: Arc::new(AtomicUsize::new(0)),
            most: 2 * options.most_players + 8,
        };
        // The world is opened on the thread it is played on: much of it belongs to one thread.
        let hall = std::thread::Builder::new()
            .name("hall".into())
            .spawn(move || match Hall::open(options) {
                Ok(mut hall) => {
                    let _ = ready.send(Ok((hall.id.clone(), hall.session.world().area_name.clone())));
                    hall.sit(&heard)
                }
                Err(e) => {
                    let _ = ready.send(Err(e));
                    Ok(())
                }
            })
            .map_err(|e| e.to_string())?;
        let (id, world) = opened.recv().map_err(|_| "the world was not opened".to_string())??;
        let stopped = Arc::new(AtomicBool::new(false));
        let door = Arc::new(Door { id, world, ..door });
        let over = stopped.clone();
        std::thread::Builder::new()
            .name("door".into())
            .spawn(move || {
                let mut conn = 0;
                for stream in listener.incoming() {
                    if over.load(Ordering::Relaxed) {
                        return;
                    }
                    let Ok(stream) = stream else { continue };
                    conn += 1;
                    let door = door.clone();
                    if door.open.fetch_add(1, Ordering::Relaxed) >= door.most {
                        door.open.fetch_sub(1, Ordering::Relaxed);
                        continue;
                    }
                    let at_the_door = door.clone();
                    let spawned = std::thread::Builder::new().name("listens".into()).spawn(move || {
                        at_the_door.listen(conn, stream);
                        at_the_door.open.fetch_sub(1, Ordering::Relaxed);
                    });
                    if spawned.is_err() {
                        door.open.fetch_sub(1, Ordering::Relaxed);
                    }
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Server { at, events, hall: Some(hall), stopped })
    }

    /// How it stands, as soon as the hall has a moment; none if it has stopped.
    pub fn standing(&self) -> Option<Standing> {
        let (tell, told) = channel();
        self.events.send(Event::Standing(tell)).ok()?;
        told.recv().ok()
    }

    /// Something that stops it, whoever has it.
    pub fn stopper(&self) -> impl Fn() + Send + 'static {
        let events = self.events.clone();
        move || {
            let _ = events.send(Event::Stop);
        }
    }

    /// Waits until it is stopped, or its world cannot go on: the world is saved by then.
    pub fn wait(mut self) -> Result<(), String> {
        let hall = self.hall.take().expect("waited for once");
        let ended = hall.join().unwrap_or_else(|_| Err("the server broke".into()));
        // The door is knocked on once more, to see that no one is in.
        self.stopped.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect_timeout(&self.at, Duration::from_millis(200));
        ended
    }

    pub fn stop(self) -> Result<(), String> {
        let _ = self.events.send(Event::Stop);
        self.wait()
    }
}

/// Where connections come in: what is said to each before the hall hears of it.
struct Door {
    events: Sender<Event>,
    id: String,
    life: String,
    /// Where the world's clock stood as it was opened.
    began: u64,
    world: String,
    password: Option<String>,
    /// Connections there are, and may be.
    open: Arc<AtomicUsize>,
    most: usize,
}

impl Door {
    fn listen(&self, conn: u64, stream: TcpStream) {
        if let Some((mut ear, hello, mouth)) = self.let_in(stream) {
            if self.events.send(Event::Came { conn, hello, mouth }).is_err() {
                return;
            }
            let why = loop {
                match ear.word::<Asked>() {
                    Ok(Asked::Here) => {}
                    Ok(asked) => {
                        if self.events.send(Event::Said { conn, asked }).is_err() {
                            return;
                        }
                    }
                    Err(why) => break why,
                }
            };
            let _ = self.events.send(Event::Gone { conn, why });
        }
    }

    /// The first words: who this server is, and who they are. Whoever may not come in is told why.
    fn let_in(&self, stream: TcpStream) -> Option<(Ear, Hello, Mouth)> {
        stream.set_nodelay(true).ok()?;
        stream.set_read_timeout(Some(COMING_IN)).ok()?;
        stream.set_write_timeout(Some(COMING_IN)).ok()?;
        // A page in someone's browser may open WebSockets to their own network; no window of ours is a
        // page.
        #[allow(clippy::result_large_err)]
        let no_pages = |asked: &Request, answer: Response| -> Result<Response, ErrorResponse> {
            if asked.headers().contains_key("origin") {
                let mut no = ErrorResponse::new(Some("not for browsers".into()));
                *no.status_mut() = tungstenite::http::StatusCode::FORBIDDEN;
                return Err(no);
            }
            Ok(answer)
        };
        let socket = tungstenite::accept_hdr_with_config(stream, no_pages, Some(talk::config(talk::MOST_ASKED))).ok()?;
        let stream = socket.get_ref().try_clone().ok()?;
        let mouth = Mouth::new(&stream, Role::Server, written(&Told::Here)).ok()?;
        let mut ear = Ear(socket);
        let salt = talk::secret();
        mouth.say(written(&Told::Server {
            version: talk::VERSION,
            engine: talk::ENGINE.into(),
            id: self.id.clone(),
            life: self.life.clone(),
            began: self.began,
            world: self.world.clone(),
            salt: salt.clone(),
            password: self.password.is_some(),
        }));
        let over = |why: String| {
            mouth.say(written(&Told::Over { why, again: false }));
        };
        let Ok(Asked::Hello { version, engine, name, key, password, back }) = ear.word::<Asked>() else {
            over("say who you are first".into());
            return None;
        };
        if version != talk::VERSION || engine != talk::ENGINE {
            over("this server runs another version of Plateau: build both from the same commit".into());
            return None;
        }
        if self.password.as_ref().is_some_and(|p| talk::mixed(p, &salt) != password) {
            std::thread::sleep(Duration::from_secs(1));
            over("that is not the password".into());
            return None;
        }
        if name.is_empty() || name.len() > 32 || !name.chars().all(|c| c.is_alphanumeric() || "-_.".contains(c)) {
            over("a name is up to 32 letters, digits, `-`, `_` and `.`".into());
            return None;
        }
        stream.set_read_timeout(Some(talk::GONE_AFTER)).ok()?;
        Some((ear, Hello { name, key, back }, mouth))
    }
}

/// A connection that was let in.
struct Guest {
    name: String,
    mouth: Mouth,
    /// The files it was given: each once.
    given: BTreeSet<String>,
    /// Whether it has joined, and is told every line.
    joined: bool,
}

/// Someone who has joined.
struct Player {
    /// Their connection, or since when it is gone.
    conn: Result<u64, Instant>,
    queue: VecDeque<Submission>,
    /// How many submissions more may be taken now, and for how long, in seconds.
    asks: f32,
    time: f32,
    /// What they have in hand, and whether the others have been told of it.
    showing: Showing,
    shown: bool,
    /// How much more they may say now.
    words: f32,
}

/// What everyone but `name` has in hand, told to them as they come.
fn shown_to(players: &BTreeMap<String, Player>, name: &str) -> Message {
    written(&Told::Shown(players.iter().filter(|(n, _)| *n != name).map(|(n, p)| (n.clone(), p.showing.clone())).collect()))
}

// Keep a switch press and anything behind it in the player's existing bounded
// queue. Guessed placement IDs are resolved only when the session submits them.
fn waits_for_tick(session: &Session, asked: &Submission) -> bool {
    matches!(asked.action, Action::Press { gaze } if !asked.named.is_empty() || session.world().has_switch(gaze.hit.0))
}

struct Hall {
    options: Options,
    session: Session,
    files: Vec<File>,
    /// What the Gallery says of those that may be placed or become.
    rows: Vec<Row>,
    id: String,
    keys: BTreeMap<String, String>,
    guests: BTreeMap<u64, Guest>,
    players: BTreeMap<String, Player>,
    /// The last line everyone who has joined was told.
    told: u64,
    /// Who is first in the next sitting.
    next: usize,
}

/// Compiles the module at `path` for whoever places it or becomes it: what is wrong with it, if it
/// cannot be. What the world was opened with is compiled, whatever folder it lies in.
fn compiled(elements: &mut ElementCatalog, characters: &mut CharacterCatalog, path: &str) -> Result<(), String> {
    if elements.get(path).is_some() || characters.sha256_of(path).is_some() {
        return Ok(());
    }
    if files::is_character(path) {
        characters.get_or_load(path).map(|_| ()).map_err(|e| format!("{path}: no one can become it: {e:#}"))
    } else {
        elements.get_or_load(path).map(|_| ()).map_err(|e| format!("{path} cannot be placed: {e:#}"))
    }
}

impl Hall {
    fn open(options: Options) -> Result<Hall, String> {
        let mut save = options.save.clone();
        for t in &mut save.tiles {
            t.module = relative_to_root(&t.module, &options.root);
        }
        if let Some(l) = &mut save.landscape {
            l.path = relative_to_root(&l.path, &options.root);
            l.wild = relative_to_root(&l.wild, &options.root);
        }
        let files = files::of_world(&save, &options.root, &options.cache)?;
        let rows = files::rows_of(&files, &options.root);
        let root = options.cache.lay_out(&files).map_err(|e| format!("{}: {e}", options.cache.0.display()))?;
        let (mut world, _) = World::open(save, None, &root, Limits::default(), ModuleCheck::Strict, SIZES[1].1).map_err(|e| format!("{e:#}"))?;
        if world.area_name.is_empty() {
            // As a window names it. (Asked of a copy: the world's own scripts have run nothing yet.)
            world.area_name = world.atlas.instantiate().and_then(|mut a| a.describe()).map_err(|e| format!("{e:#}"))?.name;
        }
        // Compiled now, not as the first is placed, when all would wait.
        let began = Instant::now();
        for f in files.iter().filter(|f| f.placed) {
            if let Err(why) = compiled(&mut world.catalog, &mut world.char_catalog, &f.path) {
                eprintln!("{why}");
            }
        }
        eprintln!("{} files, compiled in {:.1} s", files.len(), began.elapsed().as_secs_f32());
        if let Some(log) = &options.log {
            world.set_log(Some(ActionLog::create(log).map_err(|e| format!("{}: {e:#}", log.display()))?));
        }
        world.put_down_for_the_absent();
        let mut session = Session::new(world);
        session.modules = Some(files.iter().filter(|f| f.placed).map(|f| f.path.clone()).collect());
        if options.watch {
            session.watch();
        }
        let (id, keys) = Hall::names(&options.save_to)?;
        Ok(Hall { options, session, files, rows, id, keys, guests: BTreeMap::new(), players: BTreeMap::new(), told: 0, next: 0 })
    }

    /// The file beside the save that says who the server is, and whose each name is.
    fn names_file(save: &Path) -> PathBuf {
        save.with_extension("players")
    }

    fn names(save: &Path) -> Result<(String, BTreeMap<String, String>), String> {
        let path = Hall::names_file(save);
        if path.exists() {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            return serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()));
        }
        Ok((talk::secret(), BTreeMap::new()))
    }

    /// Whether `name` is whose key this is; no one's yet, it is theirs from now on.
    fn is_theirs(&mut self, name: &str, key: &str) -> Result<bool, String> {
        let hashed = sha256_hex(key.as_bytes());
        // One name however it is written large or small: people tell them apart by ear.
        let known = self.keys.iter().find(|(n, _)| n.to_lowercase() == name.to_lowercase());
        if let Some((n, k)) = known {
            return Ok(n == name && *k == hashed);
        }
        self.keys.insert(name.to_string(), hashed);
        let path = Hall::names_file(&self.options.save_to);
        let text = serde_json::to_string_pretty(&(&self.id, &self.keys)).expect("names are written as JSON");
        files::write_whole(&path, text.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(true)
    }

    /// Plays until told to stop. The world is saved every so often, and at the end.
    fn sit(&mut self, heard: &Receiver<Event>) -> Result<(), String> {
        let tick = TICKS as f32 / TICK_HZ;
        let (mut last, mut owed) = (Instant::now(), 0.0f32);
        let mut saved = Instant::now();
        let ended = loop {
            // Until the clock's next, or sooner when a queued player has budget to go.
            let until = self.wait_for(tick, owed);
            let mut event = heard.recv_timeout(Duration::from_secs_f32(until));
            let mut stop = false;
            while let Ok(e) = event {
                stop |= self.take(e);
                event = heard.try_recv().map_err(|_| RecvTimeoutError::Timeout);
            }
            if stop || matches!(event, Err(RecvTimeoutError::Disconnected)) {
                break Ok(());
            }
            let dt = last.elapsed().as_secs_f32();
            last = Instant::now();
            self.session.pass(dt);
            for p in self.players.values_mut() {
                p.asks = (p.asks + dt * ASKED_A_SECOND).min(ASKED_AT_ONCE);
                p.time = (p.time + dt * SHARE).min(MOST_SAVED);
                p.words = (p.words + dt * SAID_A_SECOND).min(SAID_AT_ONCE);
            }
            owed = (owed + dt).min(MOST_BEHIND);
            if owed >= tick {
                owed -= tick;
                self.session.tick_with_inputs(TICKS, |submit| {
                    Self::serve(&mut self.players, &mut self.next, |queue| {
                        submit(queue.pop_front()?);
                        Some(())
                    });
                });
            } else {
                Self::serve(&mut self.players, &mut self.next, |queue| {
                    if waits_for_tick(&self.session, queue.front()?) {
                        return None;
                    }
                    self.session.submit(queue.pop_front()?);
                    Some(())
                });
            }
            self.let_go();
            self.tell();
            self.show();
            if saved.elapsed() >= self.options.save_every {
                saved = Instant::now();
                if let Err(e) = self.save() {
                    eprintln!("not saved: {e}");
                }
            }
        };
        // No word of it: they look for it again for a while, and find it if it is started again.
        self.guests.clear();
        // Who is still in the world leaves it: what they carry is put down, and saved so.
        for name in std::mem::take(&mut self.players).into_keys() {
            self.session.depart(&name);
        }
        self.save()?;
        ended
    }

    fn save(&mut self) -> Result<(), String> {
        let to = self.options.save_to.clone();
        let world = self.session.world_mut();
        if !world.dirty && to.exists() {
            return Ok(());
        }
        world.save(&to).map_err(|e| format!("{}: {e:#}", to.display()))
    }

    /// What a connection did. Whether the server is to stop.
    fn take(&mut self, event: Event) -> bool {
        match event {
            Event::Came { conn, hello, mouth } => self.came(conn, hello, mouth),
            Event::Said { conn, asked } => self.asked(conn, asked),
            Event::Gone { conn, why } => self.gone(conn, &why),
            Event::Standing(tell) => {
                let players = self.session.world().players.keys().map(|p| (p.clone(), self.players.get(p).is_some_and(|p| p.conn.is_ok()))).collect();
                let _ = tell.send(Standing { seq: self.session.seq(), hash: self.session.world().hash(), players });
            }
            Event::Stop => return true,
        }
        false
    }

    fn came(&mut self, conn: u64, hello: Hello, mouth: Mouth) {
        let Hello { name, key, back } = hello;
        let no = |why: &str| {
            mouth.say(written(&Told::Over { why: why.into(), again: false }));
        };
        match self.is_theirs(&name, &key) {
            Ok(true) => {}
            Ok(false) => return no(&format!("the name {name} is someone else's here")),
            Err(e) => {
                eprintln!("{e}");
                return no("the server could not write down your name");
            }
        }
        if !self.players.contains_key(&name) && self.players.len() >= self.options.most_players {
            return no("the world is full");
        }
        // Come again by another door: the one before is closed.
        let before: Vec<u64> = self.guests.iter().filter(|(_, g)| g.name == name).map(|(c, _)| *c).collect();
        for c in before {
            self.end(c, "you have come in again from elsewhere");
        }
        // Everyone has the lines so far, so that those from here on are this one's too.
        self.tell();
        let lines = back.and_then(|(epoch, seq)| self.session.resume(&name, epoch, seq)).filter(|_| self.players.contains_key(&name));
        let joined = lines.is_some();
        match lines {
            Some(lines) => {
                mouth.say(written(&Told::Back(lines)));
                mouth.say(shown_to(&self.players, &name));
                if let Some(p) = self.players.get_mut(&name) {
                    p.conn = Ok(conn);
                }
                eprintln!("{name} is back");
            }
            None => {
                mouth.say(written(&Told::Files { files: self.files.clone(), rows: self.rows.clone() }));
            }
        }
        self.guests.insert(conn, Guest { name, mouth, given: BTreeSet::new(), joined });
    }

    fn asked(&mut self, conn: u64, asked: Asked) {
        let Some(guest) = self.guests.get_mut(&conn) else { return };
        let name = guest.name.clone();
        match asked {
            Asked::Give { sha256 } => {
                let known = self.files.iter().any(|f| f.sha256 == sha256);
                let bytes = (known && guest.given.insert(sha256.clone())).then(|| self.options.cache.read(&sha256)).flatten();
                match bytes {
                    Some(bytes) => {
                        guest.mouth.say(Message::binary(bytes));
                    }
                    None => self.end(conn, "there is no such file to give"),
                }
            }
            Asked::Ready if !guest.joined => {
                self.tell();
                match self.session.join(&name) {
                    Ok(joining) => {
                        let Some(guest) = self.guests.get_mut(&conn) else { return };
                        guest.joined = true;
                        guest.mouth.say(written(&Told::Joined(Box::new(joining))));
                        guest.mouth.say(shown_to(&self.players, &name));
                        eprintln!("{name} has joined");
                        self.players.insert(name, Player { conn: Ok(conn), queue: VecDeque::new(), asks: ASKED_AT_ONCE, time: MOST_SAVED, showing: Showing::default(), shown: true, words: SAID_AT_ONCE });
                    }
                    Err(e) => {
                        eprintln!("{name} could not join: {e:#}");
                        self.end(conn, "the server could not give you the world");
                    }
                }
            }
            Asked::Do(asked) if guest.joined && asked.player.id == name => {
                let Some(p) = self.players.get_mut(&name) else { return };
                p.queue.push_back(*asked);
                if p.queue.len() > MOST_QUEUED {
                    self.end(conn, "you ask more than the server can do");
                }
            }
            Asked::Show(showing) if guest.joined => {
                let sound = self.session.world().body_of(&name).is_some_and(|b| showing.is_sound(b.feet));
                if let Some(p) = self.players.get_mut(&name).filter(|p| sound && p.showing != showing) {
                    (p.showing, p.shown) = (showing, false);
                }
            }
            Asked::Say(text) if guest.joined => self.say(&name, &text),
            Asked::Here => {}
            Asked::Show(_) | Asked::Say(_) | Asked::Hello { .. } | Asked::Ready | Asked::Do(_) => self.end(conn, "that was not to be said now"),
        }
    }

    /// Ends a connection for good, saying why.
    fn end(&mut self, conn: u64, why: &str) {
        self.over(conn, why, false);
    }

    fn over(&mut self, conn: u64, why: &str, again: bool) {
        if let Some(guest) = self.guests.get(&conn) {
            guest.mouth.say(written(&Told::Over { why: why.into(), again }));
            self.gone(conn, why);
        }
    }

    /// The connection is over, whoever ended it.
    fn gone(&mut self, conn: u64, why: &str) {
        let Some(guest) = self.guests.remove(&conn) else { return };
        if let Some(p) = self.players.get_mut(&guest.name)
            && p.conn == Ok(conn)
        {
            p.conn = Err(Instant::now());
            (p.showing, p.shown) = (Showing::default(), false);
            eprintln!("{} is gone: {why}", guest.name);
        }
    }

    /// How long to wait for the next event: until the next tick, or sooner when a queued player
    /// has budget to go.
    fn wait_for(&self, tick: f32, owed: f32) -> f32 {
        if self.players.is_empty() {
            return 1.0;
        }
        let mut until = (tick - owed).max(0.0);
        for p in self.players.values().filter(|p| p.queue.front().is_some_and(|s| !waits_for_tick(&self.session, s))) {
            let asks = if p.asks >= 1.0 { 0.0 } else { (1.0 - p.asks) / ASKED_A_SECOND + 1e-4 };
            let time = if p.time > 0.0 { 0.0 } else { (1e-4 - p.time) / SHARE + 1e-4 };
            until = until.min(asks.max(time));
        }
        until
    }

    /// Takes what players ask, each in turn, for as long as a sitting.
    fn serve(players: &mut BTreeMap<String, Player>, next: &mut usize, mut take: impl FnMut(&mut VecDeque<Submission>) -> Option<()>) {
        let began = Instant::now();
        let names: Vec<String> = players.keys().cloned().collect();
        *next = if names.is_empty() { 0 } else { (*next + 1) % names.len() };
        loop {
            let mut any = false;
            for k in 0..names.len() {
                let Some(p) = players.get_mut(&names[(*next + k) % names.len()]) else { continue };
                if p.asks < 1.0 || p.time <= 0.0 {
                    continue;
                }
                let at = Instant::now();
                if take(&mut p.queue).is_none() {
                    continue;
                }
                any = true;
                p.asks -= 1.0;
                p.time -= at.elapsed().as_secs_f32();
                if began.elapsed() > SITTING {
                    *next = (*next + k) % names.len();
                    return;
                }
            }
            if !any {
                return;
            }
        }
    }

    /// Who has been gone too long, or has asked to leave, is no longer played for.
    fn let_go(&mut self) {
        let kept_for = self.options.kept_for;
        let over: Vec<String> = self.players.iter().filter(|(_, p)| p.conn.is_err_and(|since| since.elapsed() >= kept_for)).map(|(n, _)| n.clone()).collect();
        for name in over {
            self.players.remove(&name);
            self.session.depart(&name);
            eprintln!("{name} has left the world");
        }
    }

    /// What `name` says, to those who hear it.
    fn say(&mut self, name: &str, text: &str) {
        let Some(text) = shows::said(text) else { return };
        let Some(p) = self.players.get_mut(name).filter(|p| p.words >= 1.0) else { return };
        p.words -= 1.0;
        let world = self.session.world();
        let Some(here) = world.body_of(name).map(|b| b.feet) else { return };
        let said = written(&Told::Said { who: name.into(), text });
        for guest in self.guests.values().filter(|g| g.joined && g.name != name) {
            if world.body_of(&guest.name).is_some_and(|b| shows::hears(here, b.feet)) {
                guest.mouth.say(said.clone());
            }
        }
    }

    /// Everyone is told what the others have in hand, where that has changed.
    fn show(&mut self) {
        let mut news: Vec<(String, Showing)> = Vec::new();
        for (name, p) in self.players.iter_mut().filter(|(_, p)| !p.shown) {
            p.shown = true;
            news.push((name.clone(), p.showing.clone()));
        }
        if news.is_empty() {
            return;
        }
        for guest in self.guests.values().filter(|g| g.joined) {
            let others: Vec<_> = news.iter().filter(|(n, _)| *n != guest.name).cloned().collect();
            if !others.is_empty() {
                guest.mouth.say(written(&Told::Shown(others)));
            }
        }
    }

    /// Everyone who has joined is told the lines since they last were.
    fn tell(&mut self) {
        let seq = self.session.seq();
        if seq == self.told {
            return;
        }
        let lines = self.session.since(self.told);
        self.told = seq;
        if !self.guests.values().any(|g| g.joined) {
            return;
        }
        let Some(lines) = lines else {
            // More at once than is kept: they come in again, and are given the world as it is.
            let joined: Vec<u64> = self.guests.iter().filter(|(_, g)| g.joined).map(|(c, _)| *c).collect();
            for c in joined {
                self.over(c, "too much happened at once", true);
            }
            return;
        };
        let said = written(&Told::Lines(lines));
        for guest in self.guests.values().filter(|g| g.joined) {
            guest.mouth.say(said.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is wrong with a module is said of what it was made to be, not of what it is not.
    #[test]
    fn a_module_that_cannot_be_used_is_told_why() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let dir = std::env::temp_dir().join(format!("plateau-compiled-{}", std::process::id()));
        // A lantern where a character should be, and a character where an element should be.
        let swapped = [
            ("elements/modules/lantern.wasm", "made/characters/odd/character.wasm"),
            ("characters/modules/strong-person.wasm", "made/elements/odd/element.wasm"),
        ];
        for (from, to) in swapped {
            let (from, to) = (root.join(from), dir.join(to));
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(from, to).unwrap();
        }
        let of = |root: &Path| (ElementCatalog::new(root, Limits::default()), CharacterCatalog::new(root.to_path_buf(), Limits::default()));

        let (mut elements, mut characters) = of(root);
        for (good, _) in swapped {
            compiled(&mut elements, &mut characters, good).unwrap();
        }
        assert!(elements.get(swapped[0].0).is_some() && characters.sha256_of(swapped[1].0).is_some());

        let (mut elements, mut characters) = of(&dir);
        let [character, element] = swapped.map(|(_, to)| {
            let why = compiled(&mut elements, &mut characters, to).unwrap_err();
            let own = if files::is_character(to) { characters.get_or_load(to).err() } else { elements.get_or_load(to).err() };
            assert!(why.ends_with(&format!("{:#}", own.unwrap())), "{why}");
            why
        });
        assert!(character.contains("no one can become it") && element.contains("cannot be placed"), "{character}\n{element}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

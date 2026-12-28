//! What a server and a client say to each other, and how it is written. One JSON value a message;
//! a file's bytes are a message of their own, in binary.

use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, TrySendError, sync_channel};
use std::time::Duration;

use plateau_engine::session::{Joining, Line, Submission};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tungstenite::protocol::{Role, WebSocketConfig};
use tungstenite::{Message, WebSocket};

use crate::files::File;
use plateau_engine::gallery::Row;
use crate::shows::Showing;

/// How this is spoken: both sides must speak the same, and their engines be the same too, or their
/// worlds would come apart.
pub const VERSION: u32 = 5;
/// How often each side says it is there, if it has nothing else to say.
const HERE_EVERY: Duration = Duration::from_secs(2);
/// How long a side hears nothing before the other is taken to be gone.
pub const GONE_AFTER: Duration = Duration::from_secs(12);
/// The largest message a client may send.
pub const MOST_ASKED: usize = 256 * 1024;
/// The largest message a server may send: a checkpoint of a large world, or a landscape.
pub const MOST_TOLD: usize = 256 * 1024 * 1024;
/// The most messages waiting to go out to someone who does not take them.
const MOST_WAITING: usize = 4096;

/// What a server says.
#[derive(Debug, Serialize, Deserialize)]
pub enum Told {
    /// First of all: who it is (`id` stays its own from start to start), and something to mix a
    /// password with. `life` is this start's alone, and `began` is where the world's clock stood in the
    /// save it began with: what was done after that in another life is not in it.
    Server { version: u32, engine: String, id: String, life: String, began: u64, world: String, salt: String, password: bool },
    /// Come in: these are the world's files, and what the Gallery there says of those that may be
    /// placed or become.
    Files { files: Vec<File>, rows: Vec<Row> },
    /// Everything there is, as of now.
    Joined(Box<Joining>),
    /// Taken up again where the connection was lost: the lines since.
    Back(Vec<Line>),
    Lines(Vec<Line>),
    /// What these others have in hand now.
    Shown(Vec<(String, Showing)>),
    /// What someone near says.
    Said { who: String, text: String },
    /// No, or no longer, and why; whether they may come in afresh. The connection ends.
    Over { why: String, again: bool },
    Here,
}

/// What a client says.
#[derive(Debug, Serialize, Deserialize)]
pub enum Asked {
    /// Who they are. `key` is theirs alone, and the same each time they come to this server. With
    /// `back` they had joined as that connection, and applied the lines up to that one.
    Hello { version: u32, engine: String, name: String, key: String, password: String, back: Option<(u64, u64)> },
    /// The bytes of the file with this hash.
    Give { sha256: String },
    /// They have the files: the world, please.
    Ready,
    Do(Box<Submission>),
    /// What they have in hand, for the others to see.
    Show(Showing),
    /// What they say, to those near.
    Say(String),
    Here,
}

/// Which engine this is, by its source (`build.rs`): both sides must have the same.
pub const ENGINE: &str = env!("PLATEAU_ENGINE");

/// The password as it is sent: not itself, and of no use again.
pub fn mixed(password: &str, salt: &str) -> String {
    plateau_engine::modules::sha256_hex(format!("{salt} {password}").as_bytes())
}

/// Something no one can guess, as hex.
pub fn secret() -> String {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the system has random numbers");
    plateau_engine::modules::sha256_hex(&bytes)
}

pub fn config(most: usize) -> WebSocketConfig {
    WebSocketConfig::default().max_message_size(Some(most)).max_frame_size(Some(most))
}

pub fn written(what: &impl Serialize) -> Message {
    Message::text(serde_json::to_string(what).expect("what is said is written as JSON"))
}

/// What was heard: words, or a file.
pub enum Heard<T> {
    Word(T),
    Bytes(Vec<u8>),
}

/// The side of a connection that listens. (The other writes at its own pace, on a thread of its own.)
pub struct Ear(pub WebSocket<TcpStream>);

impl Ear {
    /// The next thing said. `Err`, with why, when the connection is over: closed, silent for
    /// `GONE_AFTER`, or what came could not be read.
    pub fn hear<T: DeserializeOwned>(&mut self) -> Result<Heard<T>, String> {
        loop {
            match self.0.read() {
                Ok(Message::Text(text)) => return serde_json::from_str(&text).map(Heard::Word).map_err(|e| format!("it said what cannot be read: {e}")),
                Ok(Message::Binary(bytes)) => return Ok(Heard::Bytes(bytes.into())),
                Ok(Message::Close(_)) => return Err("it ended the connection".into()),
                Ok(_) => {}
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => return Err("nothing was heard of it".into()),
                Err(e) => return Err(e.to_string()),
            }
        }
    }

    /// The next word, where no file is looked for.
    pub fn word<T: DeserializeOwned>(&mut self) -> Result<T, String> {
        match self.hear()? {
            Heard::Word(word) => Ok(word),
            Heard::Bytes(_) => Err("it sent a file no one asked for".into()),
        }
    }
}

/// The side of a connection that speaks. Dropped, the connection ends once all is said.
pub struct Mouth {
    out: SyncSender<Message>,
    stream: TcpStream,
}

impl Mouth {
    /// Speaks on `stream` from a thread of its own, as `role`, saying `here` when there is nothing
    /// else to say.
    pub fn new(stream: &TcpStream, role: Role, here: Message) -> std::io::Result<Mouth> {
        let (out, said) = sync_channel(MOST_WAITING);
        let on = stream.try_clone()?;
        std::thread::Builder::new().name("speaks".into()).spawn(move || speak(on, role, &said, &here))?;
        Ok(Mouth { out, stream: stream.try_clone()? })
    }

    /// Says `what`, when the other side will take it. Whether the connection still stands: one whose
    /// other side takes nothing, and has much waiting, is ended.
    pub fn say(&self, what: Message) -> bool {
        match self.out.try_send(what) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                self.cut();
                false
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }

    /// Ends the connection at once, whatever was still to be said.
    pub fn cut(&self) {
        let _ = self.stream.shutdown(std::net::Shutdown::Both);
    }
}

fn speak(stream: TcpStream, role: Role, said: &Receiver<Message>, here: &Message) {
    let mut socket = WebSocket::from_raw_socket(&stream, role, None);
    loop {
        let sent = match said.recv_timeout(HERE_EVERY) {
            Ok(first) => {
                // All there is at once, then flushed.
                let mut sent = socket.write(first);
                while sent.is_ok() && let Ok(more) = said.try_recv() {
                    sent = socket.write(more);
                }
                sent.and_then(|()| socket.flush())
            }
            Err(RecvTimeoutError::Timeout) => socket.send(here.clone()),
            Err(RecvTimeoutError::Disconnected) => {
                let _ = socket.close(None).and_then(|()| socket.flush());
                // What was said is still on its way: only this side is done.
                let _ = stream.shutdown(std::net::Shutdown::Write);
                return;
            }
        };
        if sent.is_err() {
            let _ = stream.shutdown(std::net::Shutdown::Both);
            return;
        }
    }
}

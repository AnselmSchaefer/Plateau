//! Where a program's time goes, by the engine's tracing spans (`restore`, `support`, `hash`, …), for
//! a program with no window to trace it (`plateau-bot`): set `PLATEAU_SPANS` and
//! it says, as it ends, how often each span was entered and how long it took, its own time apart
//! from the spans within it; and each frame slower than `SLOW` is told as it happens, by what took
//! its time. It changes nothing the engine does (`engine/tests/tracing.rs`).

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

/// A frame slower than this is told as it happens.
pub const SLOW: Duration = Duration::from_millis(250);

/// A span's name's times: how often, in all (with what was within it), its own, the longest once.
#[derive(Clone, Copy, Default)]
struct Times {
    count: u64,
    all: Duration,
    own: Duration,
    longest: Duration,
}

/// Each span's name by its id; the times by name, over the whole run and over the frame now.
#[derive(Default)]
struct Spans {
    names: Mutex<Vec<&'static str>>,
    run: Mutex<BTreeMap<&'static str, Times>>,
    frame: Mutex<BTreeMap<&'static str, Times>>,
    /// By the span within which each was entered: `outer > inner`.
    paths: Mutex<BTreeMap<(&'static str, &'static str), Times>>,
}

thread_local! {
    /// The spans entered on this thread, innermost last: which, since when, and the time of those
    /// within it.
    static OPEN: RefCell<Vec<(u64, Instant, Duration)>> = const { RefCell::new(Vec::new()) };
}

static SPANS: std::sync::OnceLock<&'static Spans> = std::sync::OnceLock::new();

impl Subscriber for &'static Spans {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &Attributes<'_>) -> Id {
        let mut names = self.names.lock().unwrap();
        names.push(span.metadata().name());
        Id::from_u64(names.len() as u64)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, _: &Event<'_>) {}

    fn enter(&self, span: &Id) {
        OPEN.with(|o| o.borrow_mut().push((span.into_u64(), Instant::now(), Duration::ZERO)));
    }

    fn exit(&self, span: &Id) {
        let Some((id, since, within)) = OPEN.with(|o| o.borrow_mut().pop()) else { return };
        debug_assert_eq!(id, span.into_u64());
        let all = since.elapsed();
        let outer = OPEN.with(|o| {
            o.borrow_mut().last_mut().map(|outer| {
                outer.2 += all;
                outer.0
            })
        });
        let names = self.names.lock().unwrap();
        let name = names[id as usize - 1];
        let outer = outer.map_or("-", |o| names[o as usize - 1]);
        drop(names);
        let add = |t: &mut Times| {
            t.count += 1;
            t.all += all;
            t.own += all.saturating_sub(within);
            t.longest = t.longest.max(all);
        };
        add(self.run.lock().unwrap().entry(name).or_default());
        add(self.frame.lock().unwrap().entry(name).or_default());
        add(self.paths.lock().unwrap().entry((outer, name)).or_default());
    }
}

/// Starts timing spans, if `PLATEAU_SPANS` is set: whether it does.
pub fn start() -> bool {
    if std::env::var_os("PLATEAU_SPANS").is_none() {
        return false;
    }
    let spans: &'static Spans = Box::leak(Box::default());
    if tracing::subscriber::set_global_default(spans).is_err() {
        return false;
    }
    SPANS.set(spans).is_ok()
}

/// A frame ended, `took` long: if it was slow, what took its time, most first. The frame's times
/// begin again.
pub fn frame(took: Duration) -> Option<String> {
    let spans = SPANS.get()?;
    let times = std::mem::take(&mut *spans.frame.lock().unwrap());
    (took >= SLOW).then(|| format!("a frame of {} ms: {}", took.as_millis(), table(&times, 6, ", ")))
}

/// What each span took over the whole run, most of its own time first.
pub fn report() -> Option<String> {
    let spans = SPANS.get()?;
    let times = spans.run.lock().unwrap();
    let mut rows: Vec<_> = times.iter().collect();
    rows.sort_by_key(|(_, t)| std::cmp::Reverse(t.own));
    let mut out = format!("{:<28} {:>8} {:>10} {:>10} {:>10}\n", "span", "times", "own ms", "all ms", "longest ms");
    for (name, t) in rows.into_iter().take(25) {
        out.push_str(&format!("{name:<28} {:>8} {:>10} {:>10} {:>10}\n", t.count, t.own.as_millis(), t.all.as_millis(), t.longest.as_millis()));
    }
    let paths = spans.paths.lock().unwrap();
    let mut rows: Vec<_> = paths.iter().collect();
    rows.sort_by_key(|(_, t)| std::cmp::Reverse(t.all));
    out.push_str(&format!("\n{:<44} {:>8} {:>10}\n", "within > span", "times", "all ms"));
    for ((outer, name), t) in rows.into_iter().take(20) {
        out.push_str(&format!("{:<44} {:>8} {:>10}\n", format!("{outer} > {name}"), t.count, t.all.as_millis()));
    }
    Some(out)
}

fn table(times: &BTreeMap<&'static str, Times>, most: usize, between: &str) -> String {
    let mut rows: Vec<_> = times.iter().collect();
    rows.sort_by_key(|(_, t)| std::cmp::Reverse(t.own));
    rows.into_iter().take(most).map(|(name, t)| format!("{name} {} ms ({}×)", t.own.as_millis(), t.count)).collect::<Vec<_>>().join(between)
}

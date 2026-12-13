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
#[derive(Clone, Copy, Debug, Default)]
struct Times {
    count: u64,
    all: Duration,
    own: Duration,
    longest: Duration,
}

/// Interned static span names and accumulated timings behind one lock (bounded memory: `names`
/// holds one entry per distinct static span name, never growing with total span invocations).
#[derive(Default)]
struct State {
    names: Vec<&'static str>,
    run: BTreeMap<&'static str, Times>,
    frame: BTreeMap<&'static str, Times>,
    /// By the span within which each was entered: `outer > inner`.
    paths: BTreeMap<(&'static str, &'static str), Times>,
}

#[derive(Default)]
struct Spans {
    state: Mutex<State>,
}

thread_local! {
    /// The spans entered on this thread, innermost last: interned name id, since when, and the time
    /// of those within it.
    static OPEN: RefCell<Vec<(u64, Instant, Duration)>> = const { RefCell::new(Vec::new()) };
}

static SPANS: std::sync::OnceLock<&'static Spans> = std::sync::OnceLock::new();

impl Spans {
    fn intern(&self, name: &'static str) -> Id {
        let mut s = self.state.lock().unwrap();
        let idx = match s.names.iter().position(|&n| std::ptr::eq(n, name) || n == name) {
            Some(i) => i,
            None => {
                s.names.push(name);
                s.names.len() - 1
            }
        };
        Id::from_u64((idx + 1) as u64)
    }

    fn record_exit(&self, id: u64, outer: Option<u64>, all: Duration, within: Duration) {
        let mut s = self.state.lock().unwrap();
        let Some(&name) = s.names.get(id as usize - 1) else { return };
        let outer_name = outer.and_then(|o| s.names.get(o as usize - 1).copied()).unwrap_or("-");
        let add = |t: &mut Times| {
            t.count += 1;
            t.all += all;
            t.own += all.saturating_sub(within);
            t.longest = t.longest.max(all);
        };
        add(s.run.entry(name).or_default());
        add(s.frame.entry(name).or_default());
        add(s.paths.entry((outer_name, name)).or_default());
    }
}

impl Subscriber for &'static Spans {
    fn enabled(&self, _: &Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, span: &Attributes<'_>) -> Id {
        self.intern(span.metadata().name())
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, _: &Event<'_>) {}

    fn enter(&self, span: &Id) {
        OPEN.with(|o| o.borrow_mut().push((span.into_u64(), Instant::now(), Duration::ZERO)));
    }

    fn exit(&self, span: &Id) {
        let target = span.into_u64();
        let popped = OPEN.with(|o| {
            let mut stack = o.borrow_mut();
            let pos = stack.iter().rposition(|(id, _, _)| *id == target)?;
            let (_, since, within) = stack.remove(pos);
            let all = since.elapsed();
            let outer = pos.checked_sub(1).and_then(|p| stack.get_mut(p)).map(|outer| {
                outer.2 += all;
                outer.0
            });
            Some((outer, all, within))
        });
        let Some((outer, all, within)) = popped else { return };
        self.record_exit(target, outer, all, within);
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
    let times = std::mem::take(&mut spans.state.lock().unwrap().frame);
    (took >= SLOW).then(|| format!("a frame of {} ms: {}", took.as_millis(), table(&times, 6, ", ")))
}

/// What each span took over the whole run, most of its own time first.
pub fn report() -> Option<String> {
    let spans = SPANS.get()?;
    let s = spans.state.lock().unwrap();
    let mut rows: Vec<_> = s.run.iter().collect();
    rows.sort_by_key(|(_, t)| std::cmp::Reverse(t.own));
    let mut out = format!("{:<28} {:>8} {:>10} {:>10} {:>10}\n", "span", "times", "own ms", "all ms", "longest ms");
    for (name, t) in rows.into_iter().take(25) {
        out.push_str(&format!("{name:<28} {:>8} {:>10} {:>10} {:>10}\n", t.count, t.own.as_millis(), t.all.as_millis(), t.longest.as_millis()));
    }
    let mut rows: Vec<_> = s.paths.iter().collect();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nested_spans_separate_own_from_all_and_intern_names() {
        let spans: &'static Spans = Box::leak(Box::default());
        tracing::subscriber::with_default(spans, || {
            for _ in 0..50 {
                let _outer = tracing::info_span!("outer").entered();
                std::thread::sleep(Duration::from_micros(50));
                {
                    let _inner = tracing::info_span!("inner").entered();
                    std::thread::sleep(Duration::from_micros(100));
                }
            }
        });
        let s = spans.state.lock().unwrap();
        // Distinct static names only (never grows with invocation count).
        assert_eq!(s.names.len(), 2, "names leaked: {:?}", s.names);
        let outer = s.run["outer"];
        let inner = s.run["inner"];
        assert_eq!(outer.count, 50);
        assert_eq!(inner.count, 50);
        assert!(outer.all >= inner.all, "outer.all {:?} < inner.all {:?}", outer.all, inner.all);
        assert!(outer.own < outer.all, "outer.own {:?} should exclude inner", outer.own);
        assert_eq!(s.paths[&("outer", "inner")].count, 50);
        assert_eq!(s.paths[&("-", "outer")].count, 50);
    }

    #[test]
    fn out_of_order_span_exit_attributes_each_span_to_itself() {
        let spans: &'static Spans = Box::leak(Box::default());
        tracing::subscriber::with_default(spans, || {
            let a = tracing::info_span!("span_a").entered();
            let b = tracing::info_span!("span_b").entered();
            drop(a);
            drop(b);
        });
        let s = spans.state.lock().unwrap();
        assert_eq!(s.run["span_a"].count, 1);
        assert_eq!(s.run["span_b"].count, 1);
        assert!(OPEN.with(|o| o.borrow().is_empty()));
    }
}

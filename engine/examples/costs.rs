//! What each action of a kept session costs, and where it goes: a log replayed on its save, each
//! action timed with what settled after it (all a shared world waits for, `session`), the dearest
//! first, and the time of the spans inside them.
//!
//! `cargo run --release -p plateau-engine --example costs -- [--trace] [<save> <log>]...`: the
//! recordings of `tests/corpus/machines/` unless told otherwise. Spans cost some time themselves,
//! so the times are of a run without them, unless `--trace` asks where it went.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use plateau_engine::edit::WorldSave;
use plateau_engine::live::{Action, ActionLog, World, replay};
use plateau_engine::modules::ModuleCheck;
use plateau_engine::{Limits, Result};

thread_local! {
    /// The spans entered: their names, when, and how much of their time was in others within.
    static OPEN: RefCell<Vec<(&'static str, Instant, Duration)>> = const { RefCell::new(Vec::new()) };
    static NAMES: RefCell<BTreeMap<u64, &'static str>> = const { RefCell::new(BTreeMap::new()) };
    /// By span: how often, and its own time.
    static SPENT: RefCell<BTreeMap<&'static str, (u64, Duration)>> = const { RefCell::new(BTreeMap::new()) };
}

struct Timing(AtomicU64);

impl tracing::Subscriber for Timing {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }
    fn new_span(&self, span: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        let id = 1 + self.0.fetch_add(1, Ordering::Relaxed);
        NAMES.with_borrow_mut(|n| n.insert(id, span.metadata().name()));
        tracing::span::Id::from_u64(id)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn event(&self, _: &tracing::Event<'_>) {}
    fn enter(&self, id: &tracing::span::Id) {
        let name = NAMES.with_borrow_mut(|n| n.remove(&id.into_u64())).unwrap_or("?");
        OPEN.with_borrow_mut(|o| o.push((name, Instant::now(), Duration::ZERO)));
    }
    fn exit(&self, _: &tracing::span::Id) {
        OPEN.with_borrow_mut(|o| {
            let Some((name, since, within)) = o.pop() else { return };
            let whole = since.elapsed();
            SPENT.with_borrow_mut(|s| {
                let e = s.entry(name).or_default();
                *e = (e.0 + 1, e.1 + whole.saturating_sub(within));
            });
            if let Some(outer) = o.last_mut() {
                outer.2 += whole;
            }
        });
    }
}

fn main() -> Result<()> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let trace = args.iter().position(|a| a == "--trace").map(|i| args.remove(i)).is_some();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let played: Vec<[PathBuf; 2]> = if args.is_empty() {
        let kept = root.join("engine/tests/corpus/machines");
        ["crowd", "movers", "wilds"].map(|n| [kept.join(format!("{n}.plateau")), kept.join(format!("{n}.jsonl"))]).to_vec()
    } else {
        args.as_chunks::<2>().0.iter().map(|c| [PathBuf::from(&c[0]), PathBuf::from(&c[1])]).collect()
    };
    if trace {
        tracing::subscriber::set_global_default(Timing(AtomicU64::new(0))).expect("no subscriber yet");
    }
    for [save, log] in played {
        cost(&root, &save, &log)?;
    }
    Ok(())
}

fn cost(root: &Path, save: &Path, log: &Path) -> Result<()> {
    let lines = ActionLog::read(log)?;
    let mut world = World::open(WorldSave::load(save)?, None, root, Limits::default(), ModuleCheck::Strict, 1.7)?.0;
    // As a session's world is: no one looks at it (a window draws what is carved off its frame).
    world.runtime.leave_undrawn(true);
    SPENT.with_borrow_mut(BTreeMap::clear);
    let mut costs: Vec<(Duration, u64, &str, usize)> = Vec::new();
    for line in &lines {
        let started = Instant::now();
        replay(&mut world, std::slice::from_ref(line)).map_err(|e| wasmtime::format_err!("{}: {e}", log.display()))?;
        let took = started.elapsed();
        match costs.last_mut() {
            Some(c) if matches!(line.action, Action::Settle) => {
                c.0 += took;
                c.3 += 1;
            }
            _ => costs.push((took, line.seq, line.action.name(), 0)),
        }
    }
    let whole: Duration = costs.iter().map(|c| c.0).sum();
    println!("{}: {} actions in {:.2} s", log.display(), costs.len(), whole.as_secs_f64());
    costs.sort_by_key(|c| std::cmp::Reverse(c.0));
    for (took, seq, name, settles) in costs.iter().take(12) {
        println!("  {:8.1} ms  line {seq} {name}, settled {settles} times", took.as_secs_f64() * 1e3);
    }
    SPENT.with_borrow(|s| {
        let mut spans: Vec<_> = s.iter().collect();
        spans.sort_by_key(|(_, (_, own))| std::cmp::Reverse(*own));
        for (name, (times, own)) in spans.iter().take(16) {
            println!("    {:8.1} ms in `{name}`, {times} times", own.as_secs_f64() * 1e3);
        }
    });
    Ok(())
}

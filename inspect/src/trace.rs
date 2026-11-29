//! A Chrome trace of the engine's spans (`play --trace`, or the showcase's), as the inspector reads
//! it: each span, what it is inside (by time, on its thread), and the line of the action log it
//! belongs to. An `apply` span names its line (`seq`); what is inside it is that action's; what
//! comes after it, on any thread, until the next action (the chunks it made stale made again,
//! carvings drawn) followed from it.

use serde_json::Value;

/// A span of a trace.
#[derive(Clone, Debug, PartialEq)]
pub struct Span {
    pub id: usize,
    pub name: String,
    /// Microseconds from the trace's start, and how long.
    pub ts: f64,
    pub dur: f64,
    pub tid: u64,
    pub args: Value,
    pub parent: Option<usize>,
    pub depth: usize,
    /// The log line it belongs to (0: before any), and whether it came after that action rather
    /// than inside it.
    pub seq: u64,
    pub following: bool,
}

/// A trace's text: a JSON array of events, which may be cut off (as `play` leaves it while running,
/// one event a line, each followed by a comma).
pub fn read_trace(text: &str) -> Result<Vec<Span>, String> {
    let events: Vec<Value> = match serde_json::from_str::<Value>(text) {
        Ok(Value::Array(a)) => a,
        Ok(Value::Object(o)) => o.get("traceEvents").and_then(Value::as_array).cloned().ok_or("no traceEvents")?,
        _ => text
            .lines()
            .map(|l| l.trim().trim_end_matches(','))
            .filter(|l| l.starts_with('{'))
            .map(|l| serde_json::from_str(l).map_err(|e| format!("{e}: {l}")))
            .collect::<Result<_, _>>()?,
        };
    let mut spans: Vec<Span> = events
        .iter()
        .filter(|e| e["ph"] == "X")
        .map(|e| Span {
            id: 0,
            name: e["name"].as_str().unwrap_or_default().to_string(),
            ts: e["ts"].as_f64().unwrap_or_default(),
            dur: e["dur"].as_f64().unwrap_or_default(),
            tid: e["tid"].as_u64().unwrap_or_default(),
            args: e["args"].clone(),
            parent: None,
            depth: 0,
            seq: 0,
            following: false,
        })
        .collect();
    // In order of when each began, an outer one before what it holds.
    spans.sort_by(|a, b| a.ts.total_cmp(&b.ts).then(b.dur.total_cmp(&a.dur)).then(a.tid.cmp(&b.tid)));
    for (i, s) in spans.iter_mut().enumerate() {
        s.id = i;
    }
    nest(&mut spans);
    belong(&mut spans);
    Ok(spans)
}

/// A span's parent: the innermost span on its thread that began before it and ends after it.
fn nest(spans: &mut [Span]) {
    let mut open: std::collections::BTreeMap<u64, Vec<usize>> = std::collections::BTreeMap::new();
    for i in 0..spans.len() {
        let (ts, end, tid) = (spans[i].ts, spans[i].ts + spans[i].dur, spans[i].tid);
        let stack = open.entry(tid).or_default();
        // A little slack: begin and end are written to a thousandth of a microsecond.
        while let Some(&top) = stack.last() {
            if spans[top].ts + spans[top].dur + 0.002 >= end && spans[top].ts <= ts { break }
            stack.pop();
        }
        spans[i].parent = stack.last().copied();
        spans[i].depth = stack.len();
        stack.push(i);
    }
}

/// The log line of an `apply` span (`seq`, a number or, from `play`'s writer, its text).
fn seq_of(s: &Span) -> Option<u64> {
    if s.name != "apply" {
        return None;
    }
    match &s.args["seq"] {
        Value::Number(n) => n.as_u64(),
        Value::String(t) => t.parse().ok(),
        _ => None,
    }
    .filter(|&n| n > 0)
}

/// Each span's line: its `apply`'s, if it is in one or holds one (the window's `input` about it);
/// else the last action that ended before it began. A span of a name that holds actions, holding
/// none (a frame's input that asked nothing), is no action's.
fn belong(spans: &mut [Span]) {
    let mut wraps: std::collections::BTreeMap<usize, u64> = std::collections::BTreeMap::new();
    let mut wrapper_names: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for i in 0..spans.len() {
        if let Some(q) = seq_of(&spans[i]) {
            let mut up = spans[i].parent;
            while let Some(j) = up {
                wraps.entry(j).or_insert(q);
                wrapper_names.insert(spans[j].name.clone());
                up = spans[j].parent;
            }
        }
    }
    let mut last: (u64, f64) = (0, f64::NEG_INFINITY);
    let mut applies: Vec<(f64, f64, u64)> = spans.iter().filter_map(|s| seq_of(s).map(|q| (s.ts, s.ts + s.dur, q))).collect();
    applies.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut next = 0;
    for i in 0..spans.len() {
        let mut up = Some(i);
        let mut inside = None;
        while let Some(j) = up {
            if let Some(q) = seq_of(&spans[j]) {
                inside = Some(q);
                break;
            }
            up = spans[j].parent;
        }
        if let Some(q) = inside.or_else(|| wraps.get(&i).copied()) {
            spans[i].seq = q;
            continue;
        }
        if spans[i].parent.is_none() && wrapper_names.contains(&spans[i].name) {
            spans[i].seq = 0;
            continue;
        }
        while next < applies.len() && applies[next].1 <= spans[i].ts {
            if applies[next].1 > last.1 {
                last = (applies[next].2, applies[next].1);
            }
            next += 1;
        }
        spans[i].seq = last.0;
        spans[i].following = last.0 > 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_nest_by_time_and_belong_to_their_action() {
        let text = r#"[
{"name":"world_open","ph":"X","ts":0.0,"dur":10.0,"tid":1,"args":{}},
{"name":"tool","ph":"X","ts":21.0,"dur":2.0,"tid":1,"args":{}},
{"name":"apply","ph":"X","ts":20.0,"dur":30.0,"tid":1,"args":{"action":"sculpt","seq":1}},
{"name":"bake","ph":"X","ts":31.0,"dur":1.0,"tid":1,"args":{}},
{"name":"commit","ph":"X","ts":30.0,"dur":5.0,"tid":1,"args":{}},
{"name":"chunk","ph":"X","ts":60.0,"dur":9.0,"tid":7,"args":{"level":-4}},
{"name":"chunk_mesh","ph":"X","ts":63.0,"dur":4.0,"tid":7,"args":{}},
{"name":"apply","ph":"X","ts":80.0,"dur":5.0,"tid":1,"args":{"action":"undo","seq":"2"}},
{"name":"input","ph":"X","ts":79.0,"dur":7.0,"tid":1,"args":{"keys":"[KeyZ]"}},
{"name":"input","ph":"X","ts":90.0,"dur":1.0,"tid":1,"args":{"keys":"[KeyB]"}},
"#;
        let spans = read_trace(text).unwrap();
        let by = |n: &str| spans.iter().find(|s| s.name == n).unwrap();
        assert_eq!(by("world_open").seq, 0);
        assert_eq!((by("tool").seq, by("tool").depth), (1, 1));
        assert_eq!((by("bake").parent, by("bake").depth), (Some(by("commit").id), 2));
        assert_eq!((by("chunk").seq, by("chunk").following), (1, true));
        assert_eq!(by("chunk_mesh").parent, Some(by("chunk").id));
        assert_eq!(spans.iter().filter(|s| s.name == "apply").map(|s| s.seq).collect::<Vec<_>>(), [1, 2]);
        // The window's input about an action is that action's, its first stage; one asking none, no one's.
        let inputs: Vec<(u64, bool, usize)> = spans.iter().filter(|s| s.name == "input").map(|s| (s.seq, s.following, s.depth)).collect();
        assert_eq!(inputs, [(2, false, 0), (0, false, 0)]);
    }
}

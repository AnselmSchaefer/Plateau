//! Claude, asked through the Claude Code command line (`claude -p`), with the owner's own login
//! (POC_PLAN.md, "Decisions": a subscription, not an API key). One conversation an area: the first
//! question starts a session of a known id, every later one resumes it, so Claude has the whole
//! making in mind. The guide is the session's instructions in place of Claude Code's own. Claude
//! has no tools but when shown pictures, and then only Read.
//!
//! Each prompt requires a confirmed Claude subscription. Stop on reports of key use or overage.
//! Stream events arrive after dispatch, so only account settings can enforce a hard spending limit.
//! The reported cost is an API price estimate.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::{Reply, Writer};

/// The model and effort of POC_PLAN.md, "Decisions".
pub const MODEL: &str = "claude-opus-5-5";
pub const EFFORT: &str = "medium";
/// Default Antigravity CLI (`agy`) model when `--writer agy` is selected.
pub const AGY_MODEL: &str = "gemini-4-neon-high";

pub struct Claude {
    /// The file the guide is in (`crate::guide`), given as the instructions every time.
    guide: PathBuf,
    /// Where Claude Code runs: its sessions are kept by the folder they ran in, so it is the same
    /// for every question of one area.
    folder: PathBuf,
    model: String,
    session: String,
    started: bool,
    /// After a billing warning no repair or retry may continue this session.
    stopped: Option<String>,
    /// What the session would have cost so far at the API's prices: Claude Code's `total_cost_usd`
    /// is the whole session's, every question before included, not the last question's alone.
    spent: f64,
}

impl Claude {
    /// Claude for one area, made in `folder`, instructed by the guide in the file `guide`.
    pub fn new(guide: &Path, folder: &Path) -> Claude {
        Claude::with_model(guide, folder, None)
    }

    /// As `new`, overriding the model if `model` is `Some`.
    pub fn with_model(guide: &Path, folder: &Path, model: Option<&str>) -> Claude {
        Claude {
            guide: guide.to_path_buf(),
            folder: folder.to_path_buf(),
            model: model.unwrap_or(MODEL).to_string(),
            session: uuid(),
            started: false,
            stopped: None,
            spent: 0.0,
        }
    }
}

/// Claude Code with nothing in its environment that would have it ask as anyone but whoever is
/// logged in: no key, token, gateway or cloud account.
fn its_own() -> Command {
    let mut c = Command::new("claude");
    for (name, _) in std::env::vars_os() {
        if name.to_str().is_some_and(|n| n.starts_with("ANTHROPIC_") || n.starts_with("CLAUDE_CODE_USE_") || n == "CLAUDE_CODE_OAUTH_TOKEN") {
            c.env_remove(&name);
        }
    }
    c.stdin(Stdio::null());
    c
}

/// Why a login that says `status` (`claude auth status`) is not asked with: only a subscription is.
fn not_subscribed(status: &str) -> Option<String> {
    let json: serde_json::Value = match serde_json::from_str(status) {
        Ok(json) => json,
        Err(_) => return Some(format!("`claude auth status` does not say how it is logged in, so nothing is asked: {}", status.trim())),
    };
    let (method, provider) = (json["authMethod"].as_str().unwrap_or("none"), json["apiProvider"].as_str().unwrap_or("none"));
    if json["loggedIn"].as_bool() != Some(true) {
        return Some("Claude Code is not logged in: `claude auth login`".into());
    }
    if method != "claude.ai" || provider != "firstParty" {
        return Some(format!("Claude Code is logged in by {method} ({provider}). A Claude subscription is required: `claude auth login`"));
    }
    if !matches!(json["subscriptionType"].as_str(), Some("pro" | "max" | "ultra" | "team" | "enterprise")) {
        return Some("Claude Code did not confirm a paid subscription. No request was sent.".into());
    }
    if json["isUsingOverage"] == true {
        return Some("Claude Code reports extra usage. No request was sent.".into());
    }
    None
}

/// What one line of Claude Code's `stream-json` says that matters here.
#[derive(Debug, PartialEq)]
enum Heard {
    /// Stop when the CLI reports a billing risk.
    Stop(String),
    /// How much of the plan is used, in words.
    Plan(String),
    /// Its last line, whole.
    Result(serde_json::Value),
    Nothing,
}

fn heard(line: &str) -> Heard {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(line) else { return Heard::Nothing };
    match json["type"].as_str() {
        Some("system") if json["subtype"] == "init" => match json["apiKeySource"].as_str() {
            None | Some("none") => Heard::Nothing,
            Some(key) => Heard::Stop(format!("a key pays for it ({key})")),
        },
        Some("rate_limit_event") => {
            let limits = &json["rate_limit_info"];
            if limits["isUsingOverage"].as_bool() == Some(true) {
                return Heard::Stop("Claude Code reported extra usage".into());
            }
            let used = |window: &str, of: &str| limits["unifiedWindows"][window]["utilization"].as_f64().map(|u| format!("{:.0}% of {of}", 100.0 * u));
            let said: Vec<String> = [used("five_hour", "5 hours"), used("seven_day", "the week")].into_iter().flatten().collect();
            if said.is_empty() { Heard::Nothing } else { Heard::Plan(said.join(", ")) }
        }
        Some("result") => Heard::Result(json),
        _ => Heard::Nothing,
    }
}

/// What the result line `json` answers: the words, what they would have cost at the API's prices,
/// and what the whole session would have by now.
fn answered(json: &serde_json::Value, spent: f64) -> Result<(String, f64, f64), String> {
    if json["is_error"].as_bool().unwrap_or(false) {
        return Err(format!("claude failed: {}", json["result"].as_str().unwrap_or("it does not say why")));
    }
    let total = json["total_cost_usd"].as_f64().unwrap_or(spent);
    Ok((json["result"].as_str().unwrap_or_default().to_string(), (total - spent).max(0.0), spent.max(total)))
}

/// Parses `agy --output-format json` stdout into `(response_text, conversation_id)`.
pub(crate) fn parse_agy_output(stdout: &str, stderr: &str, success: bool) -> Result<(String, Option<String>), String> {
    let json: serde_json::Value = serde_json::from_str(stdout.trim())
        .or_else(|_| {
            stdout
                .lines()
                .rev()
                .find(|l| l.trim_start().starts_with('{'))
                .ok_or_else(|| serde_json::Error::io(std::io::Error::other("no JSON line")))
                .and_then(serde_json::from_str)
        })
        .map_err(|e| format!("agy answered what is not JSON ({e}): {stdout}{stderr}"))?;
    let cid = json["conversation_id"].as_str().map(str::to_string);
    let status = json["status"].as_str().unwrap_or("");
    if !success || (!status.is_empty() && status != "SUCCESS") {
        return Err(format!("agy failed: {json}"));
    }
    Ok((json["response"].as_str().unwrap_or_default().to_string(), cid))
}

impl Writer for Claude {
    fn write(&mut self, prompt: &str, pictures: Option<&Path>) -> Result<Reply, String> {
        self.ask(prompt, pictures, its_own)
    }
}

impl Claude {
    fn ask(&mut self, prompt: &str, pictures: Option<&Path>, command: impl Fn() -> Command) -> Result<Reply, String> {
        let started = Instant::now();
        if let Some(why) = &self.stopped {
            return Err(why.clone());
        }
        // Check every round in the same folder and environment as the prompt.
        let status = command().current_dir(&self.folder).args(["auth", "status", "--json"]).output().map_err(|e| format!("claude: {e}"))?;
        if !status.status.success() {
            return Err("Claude Code could not confirm the login. No request was sent.".into());
        }
        if let Some(why) = not_subscribed(&String::from_utf8_lossy(&status.stdout)) {
            return Err(why);
        }
        if !self.started {
            eprintln!("Claude Code may use paid credits if enabled. To limit usage to the subscription, disable credits in Claude Settings → Usage.");
        }
        let mut c = command();
        c.current_dir(&self.folder)
            .arg("-p")
            .arg(prompt)
            .args(["--model", &self.model, "--effort", EFFORT, "--output-format", "stream-json", "--verbose", "--system-prompt-file"])
            .arg(&self.guide);
        if self.started {
            c.args(["--resume", &self.session]);
        } else {
            c.args(["--session-id", &self.session]);
        }
        match pictures {
            Some(folder) => {
                c.args(["--tools", "Read", "--allowedTools", "Read", "--max-turns", "40", "--add-dir"]).arg(folder);
            }
            None => {
                c.args(["--tools", "", "--max-turns", "2"]);
            }
        }
        let mut child = c.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| format!("claude: {e}"))?;
        let mut stderr = child.stderr.take().expect("piped");
        // Read on its own, so that neither waits for the other to be read.
        let complaints = std::thread::spawn(move || {
            let mut said = String::new();
            stderr.read_to_string(&mut said).ok();
            said
        });
        let (mut result, mut plan) = (None, None);
        for line in BufReader::new(child.stdout.take().expect("piped")).lines() {
            match heard(&line.map_err(|e| format!("claude: {e}"))?) {
                Heard::Stop(why) => {
                    child.kill().ok();
                    child.wait().ok();
                    let message = format!("Stopped Claude Code because {why}. Usage may already have been charged. Check Claude Settings → Usage.");
                    self.stopped = Some(message.clone());
                    return Err(message);
                }
                Heard::Plan(used) => plan = Some(used),
                Heard::Result(json) => result = Some(json),
                Heard::Nothing => {}
            }
        }
        let status = child.wait().map_err(|e| format!("claude: {e}"))?;
        let Some(result) = result else {
            return Err(format!("claude ended without an answer ({status}): {}", complaints.join().unwrap_or_default().trim()));
        };
        let (text, cost, spent) = answered(&result, self.spent)?;
        self.started = true;
        self.spent = spent;
        Ok(Reply { text, cost, seconds: started.elapsed().as_secs_f64(), plan })
    }
}

/// A new random id, in the form Claude Code's sessions take (a version-4 UUID).
fn uuid() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut b);
    }
    // Never two the same, even without /dev/urandom: the time mixed in.
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    for (i, byte) in t.to_le_bytes().iter().enumerate() {
        b[i] ^= byte;
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}

/// Antigravity CLI (`agy -p`) writer, e.g. with `gemini-4-neon-high`.
/// Uses one persistent conversation per area/element via `--conversation <id>` and injects the
/// guide at the top of the first round's prompt.
pub struct Agy {
    guide: PathBuf,
    folder: PathBuf,
    model: String,
    conversation: Option<String>,
}

impl Agy {
    pub fn new(guide: &Path, folder: &Path, model: Option<&str>) -> Agy {
        Agy {
            guide: guide.to_path_buf(),
            folder: folder.to_path_buf(),
            model: model.unwrap_or(AGY_MODEL).to_string(),
            conversation: None,
        }
    }
}

impl Writer for Agy {
    fn write(&mut self, prompt: &str, pictures: Option<&Path>) -> Result<Reply, String> {
        let started = Instant::now();
        let full_prompt = if self.conversation.is_none() {
            let guide = std::fs::read_to_string(&self.guide).map_err(|e| format!("{}: {e}", self.guide.display()))?;
            format!(
                "{guide}\n\n---\n\nImportant: Do NOT write/edit files or run shell commands. You may ONLY read the reference image files listed below to inspect the site/renders. Answer with the complete Rust source in a single ```rust block.\n\n{prompt}"
            )
        } else {
            format!(
                "Important: Do NOT write/edit files or run shell commands (you may read any listed PNG pictures). Answer with the complete Rust source in a single ```rust block.\n\n{prompt}"
            )
        };
        let mut c = Command::new("agy");
        c.current_dir(&self.folder)
            .stdin(Stdio::null())
            .arg("-p")
            .arg(&full_prompt)
            .args([
                "--model",
                &self.model,
                "--output-format",
                "json",
                "--disable-slash-commands",
                "--dangerously-skip-permissions",
            ]);
        if let Some(id) = &self.conversation {
            c.args(["--conversation", id]);
        }
        if let Some(folder) = pictures {
            c.arg("--add-dir").arg(folder);
        }
        let out = c.output().map_err(|e| format!("agy: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let (text, cid) = parse_agy_output(&stdout, &stderr, out.status.success())?;
        if let Some(cid) = cid {
            self.conversation = Some(cid);
        }
        Ok(Reply { text, cost: 0.0, seconds: started.elapsed().as_secs_f64(), plan: None })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_told_with_what_it_would_have_cost() {
        let Heard::Result(json) = heard(r#"{"type":"result","is_error":false,"result":"```rust\n// ok\n```","total_cost_usd":1.25}"#) else { panic!("a result") };
        let (text, cost, total) = answered(&json, 0.5).unwrap();
        assert_eq!(text, "```rust\n// ok\n```");
        assert!((cost - 0.75).abs() < 1e-6 && (total - 1.25).abs() < 1e-6);
        let Heard::Result(json) = heard(r#"{"type":"result","is_error":true,"result":"quota exceeded","total_cost_usd":1.25}"#) else { panic!("a result") };
        assert!(answered(&json, 1.25).unwrap_err().contains("quota exceeded"));
    }

    #[test]
    fn require_a_subscription_before_dispatch_and_detect_reported_extra_usage() {
        let status = |method: &str, provider: &str| format!(r#"{{"loggedIn": true, "authMethod": "{method}", "apiProvider": "{provider}", "subscriptionType": "pro"}}"#);
        assert_eq!(not_subscribed(&status("claude.ai", "firstParty")), None);
        for (said, why) in [
            (status("api_key", "firstParty"), "subscription is required"),
            (status("claude.ai", "bedrock"), "subscription is required"),
            (r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty"}"#.into(), "paid subscription"),
            (status("claude.ai", "firstParty").replace("pro", "free"), "paid subscription"),
            (r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"max","isUsingOverage":true}"#.into(), "extra usage"),
            (r#"{"loggedIn": false}"#.into(), "not logged in"),
            ("Logged in as someone".into(), "does not say how"),
            ("{}".into(), "not logged in"),
        ] {
            assert!(not_subscribed(&said).is_some_and(|w| w.contains(why)), "{said}");
        }
        let init = |key: &str| format!(r#"{{"type":"system","subtype":"init","apiKeySource":"{key}"}}"#);
        assert_eq!(heard(&init("none")), Heard::Nothing);
        assert_eq!(heard(&init("ANTHROPIC_API_KEY")), Heard::Stop("a key pays for it (ANTHROPIC_API_KEY)".into()));
        let limits = |over: bool| {
            format!(r#"{{"type":"rate_limit_event","rate_limit_info":{{"status":"allowed","isUsingOverage":{over},"unifiedWindows":{{"five_hour":{{"utilization":0.29}},"seven_day":{{"utilization":0.58}}}}}}}}"#)
        };
        assert_eq!(heard(&limits(false)), Heard::Plan("29% of 5 hours, 58% of the week".into()));
        assert!(matches!(heard(&limits(true)), Heard::Stop(why) if why.contains("extra usage")));
        assert_eq!(heard("not json"), Heard::Nothing);
    }

    #[cfg(unix)]
    #[test]
    fn recheck_each_prompt_and_stop_the_session_on_overage() {
        let mut writer = Claude::new(Path::new("guide.md"), Path::new("."));
        let fake = |plan: &'static str, overage: bool| move || {
            let mut c = Command::new("sh");
            c.env("PLAN", plan).env("OVERAGE", overage.to_string()).args(["-c", r#"
                if [ "$1" = auth ]; then
                    printf '{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","subscriptionType":"%s"}\n' "$PLAN"
                else
                    printf '{"type":"rate_limit_event","rate_limit_info":{"isUsingOverage":%s}}\n' "$OVERAGE"
                    echo '{"type":"result","result":"ok"}'
                fi
            "#, "fake-claude"]);
            c
        };
        assert_eq!(writer.ask("first", None, fake("pro", false)).unwrap().text, "ok");
        assert!(writer.ask("second", None, fake("free", false)).unwrap_err().contains("No request was sent"));
        let why = writer.ask("third", None, fake("pro", true)).unwrap_err();
        assert!(why.contains("may already have been charged"));
        assert_eq!(writer.ask("retry", None, || panic!("must not restart")).unwrap_err(), why);
    }

    /// The one test that asks a model, twice, with the login there is:
    /// `cargo test --release -p plateau-make --lib -- --ignored for_real --nocapture`.
    #[test]
    #[ignore = "asks a model, on the owner's subscription"]
    fn a_subscription_is_asked_for_real() {
        let dir = std::env::temp_dir().join(format!("plateau-claude-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let guide = dir.join("guide.md");
        std::fs::write(&guide, "Answer in one word.").unwrap();
        let mut claude = Claude::with_model(&guide, &dir, Some("claude-haiku-5-5"));
        let first = claude.write("Answer with the word: ready", None).unwrap();
        println!("{:?}: {}", first.text, first.told());
        assert!(first.text.to_lowercase().contains("ready") && first.plan.is_some(), "{first:?}");
        let again = claude.write("Which word did you answer with?", None).unwrap();
        assert!(again.text.to_lowercase().contains("ready"), "it goes on with the same session: {again:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn parse_agy_output_extracts_trailing_json_and_conversation_id() {
        let stdout = "Connecting...\n{\"status\":\"SUCCESS\",\"response\":\"code\",\"conversation_id\":\"conv-42\"}\n";
        let (text, cid) = parse_agy_output(stdout, "", true).unwrap();
        assert_eq!(text, "code");
        assert_eq!(cid.as_deref(), Some("conv-42"));

        assert!(parse_agy_output(r#"{"status":"ERROR","response":""}"#, "", true).is_err());
        assert!(parse_agy_output("", "auth failed", false).unwrap_err().contains("auth failed"));
        assert!(parse_agy_output("no json here", "", true).is_err());
    }

    #[test]
    fn claude_with_model_records_requested_model() {
        let c = Claude::with_model(Path::new("g.md"), Path::new("."), Some("claude-opus-4-6"));
        assert_eq!(c.model, "claude-opus-4-6");
    }
}

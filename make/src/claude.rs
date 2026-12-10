//! Claude, asked through the Claude Code command line (`claude -p`), with the owner's own login
//! (POC_PLAN.md, "Decisions": a subscription, not an API key). One conversation an area: the first
//! question starts a session of a known id, every later one resumes it, so Claude has the whole
//! making in mind. The guide is the session's instructions in place of Claude Code's own. Claude
//! has no tools but when shown pictures, and then only Read.
//!
//! An `ANTHROPIC_API_KEY` in the environment would be used in place of the login without a word,
//! so it is taken out of Claude Code's.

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
    /// What the session is reckoned to have cost so far: Claude Code's `total_cost_usd` is the
    /// whole session's, every question before included, not the last question's alone.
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
            spent: 0.0,
        }
    }
}

/// Parses Claude Code's `--output-format json` stdout into `(text, delta_cost, new_spent)`.
pub(crate) fn parse_claude_output(stdout: &[u8], stderr: &[u8], success: bool, spent: f64) -> Result<(String, f64, f64), String> {
    let json: serde_json::Value = serde_json::from_slice(stdout).map_err(|e| {
        format!("claude answered what is not JSON ({e}): {}{}", String::from_utf8_lossy(stdout), String::from_utf8_lossy(stderr))
    })?;
    if json["is_error"].as_bool().unwrap_or(false) || !success {
        return Err(format!("claude failed: {json}"));
    }
    let total = json["total_cost_usd"].as_f64().unwrap_or(spent);
    let cost = (total - spent).max(0.0);
    let next_spent = spent.max(total);
    Ok((json["result"].as_str().unwrap_or_default().to_string(), cost, next_spent))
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
        let started = Instant::now();
        let mut c = Command::new("claude");
        c.current_dir(&self.folder)
            .env_remove("ANTHROPIC_API_KEY")
            .stdin(Stdio::null())
            .arg("-p")
            .arg(prompt)
            .args(["--model", &self.model, "--effort", EFFORT, "--output-format", "json", "--system-prompt-file"])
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
        let out = c.output().map_err(|e| format!("claude: {e}"))?;
        let (text, cost, next_spent) = parse_claude_output(&out.stdout, &out.stderr, out.status.success(), self.spent)?;
        self.started = true;
        self.spent = next_spent;
        Ok(Reply { text, cost, seconds: started.elapsed().as_secs_f64() })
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
        Ok(Reply { text, cost: 0.0, seconds: started.elapsed().as_secs_f64() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_claude_output_handles_success_cost_delta_and_errors() {
        let json = br#"{"type":"result","is_error":false,"result":"```rust\n// ok\n```","total_cost_usd":1.25}"#;
        let (text, cost, total) = parse_claude_output(json, b"", true, 0.5).unwrap();
        assert_eq!(text, "```rust\n// ok\n```");
        assert!((cost - 0.75).abs() < 1e-6);
        assert!((total - 1.25).abs() < 1e-6);

        let err_json = br#"{"is_error":true,"result":"quota exceeded","total_cost_usd":1.25}"#;
        let err = parse_claude_output(err_json, b"", true, 1.25).unwrap_err();
        assert!(err.contains("quota exceeded"), "{err}");

        assert!(parse_claude_output(b"not json", b"boom", false, 0.0).unwrap_err().contains("boom"));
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

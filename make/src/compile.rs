//! What was written, compiled to a module as `areas/build.sh` builds the areas: the pinned rustc, the
//! SDK built once as one rlib, one file, the same fixed flags, so the same source gives the same
//! bytes.
//!
//! The source is a stranger's (a model's, or a Gallery entry's), so the compiler is given nothing
//! else. It runs in the folder it writes to, with an empty environment (no key or token is there to
//! be read by `env!`), for so long and with so much memory. Plain rustc runs none of what it
//! compiles: no build script, no macro of its own, no network. What it could still do is read a
//! file by its path and put it into the module, or into its own words, which go back to the writer:
//! so a source that names one is refused (`reads_more`), as is one for which any file but its own
//! was read (rustc's own list), and words about another file are kept back.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The most of the compiler's words sent back.
const MOST_WORDS: usize = 12_000;
/// How long it may take, and how much memory it may ask for (KiB).
const LONGEST: Duration = Duration::from_secs(180);
const MOST_MEMORY: u64 = 8 << 20;

const FIXED: [&str; 11] =
    ["--edition", "2024", "--target", "wasm32-unknown-unknown", "-O", "-C", "codegen-units=1", "-C", "panic=abort", "-C", "strip=debuginfo"];

/// Builds areas, elements and characters to modules.
pub struct Builder {
    repo: PathBuf,
    /// The compiler itself, not rustup's stand-in for it, which would look for its settings.
    rustc: PathBuf,
    /// Where its own library's sources are, if they are installed: its words may be about them.
    library: PathBuf,
    sdk: PathBuf,
}

impl Builder {
    /// The SDK built, into `work`.
    pub fn new(repo: &Path, work: &Path) -> Result<Builder, String> {
        std::fs::create_dir_all(work).map_err(|e| e.to_string())?;
        let said = Command::new("rustc").current_dir(repo).args(["--print", "sysroot"]).output().map_err(|e| format!("rustc: {e}"))?;
        if !said.status.success() {
            return Err(format!("rustc: {}", String::from_utf8_lossy(&said.stderr)));
        }
        let sysroot = PathBuf::from(String::from_utf8_lossy(&said.stdout).trim());
        let rustc = sysroot.join("bin").join(format!("rustc{}", std::env::consts::EXE_SUFFIX));
        let sdk = work.join("libplateau_sdk.rlib");
        let out = Command::new(&rustc)
            .current_dir(repo)
            .args(FIXED)
            .args(["--crate-type", "rlib", "--crate-name", "plateau_sdk", "--remap-path-prefix"])
            .arg(format!("{}={}", repo.join("sdk").display(), "/sdk"))
            .arg(repo.join("sdk/src/lib.rs"))
            .arg("-o")
            .arg(&sdk)
            .output()
            .map_err(|e| format!("rustc: {e}"))?;
        if !out.status.success() {
            return Err(format!("the SDK does not build: {}", String::from_utf8_lossy(&out.stderr)));
        }
        Ok(Builder { repo: repo.to_path_buf(), rustc, library: sysroot.join("lib/rustlib/src/rust"), sdk })
    }

    /// The repository it builds in.
    pub fn repo(&self) -> &Path {
        &self.repo
    }

    /// The area `source` builds to, built in `dir` (as `dir/area.rs`), or the compiler's words.
    pub fn build(&self, source: &str, dir: &Path) -> Result<Vec<u8>, String> {
        self.compile("area", "area", source, dir)
    }

    /// The same of an element (`dir/element.rs`).
    pub fn build_element(&self, source: &str, dir: &Path) -> Result<Vec<u8>, String> {
        self.compile("area", "element", source, dir)
    }

    /// The same of a character (`dir/character.rs`).
    pub fn build_character(&self, source: &str, dir: &Path) -> Result<Vec<u8>, String> {
        self.compile("character", "character", source, dir)
    }

    fn compile(&self, called: &str, stem: &str, source: &str, dir: &Path) -> Result<Vec<u8>, String> {
        if let Some(why) = reads_more(source) {
            return Err(why);
        }
        let file = |e: std::io::Error| format!("{}: {e}", dir.display());
        let out = dir.join("build");
        std::fs::create_dir_all(&out).map_err(file)?;
        let dir = &dir.canonicalize().map_err(file)?;
        let out = dir.join("build");
        let (from, module, read, said) = (dir.join(format!("{stem}.rs")), out.join(format!("{stem}.wasm")), out.join("read.d"), out.join("said.txt"));
        std::fs::write(&from, source).map_err(file)?;
        for old in [&module, &read] {
            std::fs::remove_file(old).ok();
        }
        let mut rustc = self.bounded();
        rustc
            .env_clear()
            .env("TMPDIR", &out)
            .current_dir(&out)
            .args(["--crate-name", called])
            .args(FIXED)
            .args(["--crate-type", "cdylib", "-C", "link-arg=--max-memory=67108864", "-A", "warnings", "--remap-path-prefix"])
            .arg(format!("{}=/{stem}", dir.display()))
            .arg("--extern")
            .arg(format!("plateau_sdk={}", self.sdk.canonicalize().map_err(file)?.display()))
            .arg(format!("--emit=link={},dep-info={}", module.display(), read.display()))
            .arg(&from)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(std::fs::File::create(&said).map_err(file)?);
        let started = Instant::now();
        let mut child = rustc.spawn().map_err(|e| format!("rustc: {e}"))?;
        let status = loop {
            match child.try_wait().map_err(|e| format!("rustc: {e}"))? {
                Some(status) => break status,
                None if started.elapsed() > LONGEST => {
                    child.kill().ok();
                    child.wait().ok();
                    return Err(format!("the compiler was still at it after {} s, and was stopped: ask less of it", LONGEST.as_secs()));
                }
                None => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        // The list is there once every macro was opened out, whether or not it then built: an error
        // can hold what a file says, too.
        let list = std::fs::read_to_string(&read);
        if let Some(other) = list.as_deref().map(made_from).unwrap_or_default().into_iter().find(|p| *p != from) {
            return Err(format!("it reads {}: a module is made of its own source and the SDK alone", other.display()));
        }
        if !status.success() {
            let words = String::from_utf8_lossy(&std::fs::read(&said).map_err(file)?).into_owned();
            let known = [format!("/{stem}/"), "/sdk/".into(), "/rustc/".into(), format!("{}/", self.library.display())];
            return Err(told(words, &known));
        }
        list.map_err(|e| format!("{}: {e}", read.display()))?;
        std::fs::read(&module).map_err(file)
    }

    /// The compiler, held to its limits where the system has a way to (`ulimit`): so much memory
    /// and processor time, and no file larger than any module may be.
    fn bounded(&self) -> Command {
        if !cfg!(unix) {
            return Command::new(&self.rustc);
        }
        let mut sh = Command::new("/bin/sh");
        let limits = format!("ulimit -t {}; ulimit -f 262144; ulimit -v {MOST_MEMORY} 2>/dev/null; exec \"$0\" \"$@\"", 4 * LONGEST.as_secs());
        sh.arg("-c").arg(limits).arg(&self.rustc);
        sh
    }
}

/// The compiler's words as they go back to the writer: cut short, and kept back where they are
/// about a file that is under none of `known`: its own folder, the SDK's, and Rust's library's.
fn told(mut words: String, known: &[String]) -> String {
    let about = |l: &str| ["--> ", "::: "].iter().find_map(|mark| l.trim_start().strip_prefix(mark).map(str::to_string));
    let elsewhere = words.lines().filter_map(about).find(|at| !known.iter().any(|p| at.starts_with(p.as_str())));
    if let Some(at) = elsewhere {
        return format!("it has the compiler read {}: a module is made of its own source and the SDK alone", at.split(':').next().unwrap_or_default());
    }
    if words.len() > MOST_WORDS {
        let cut = (0..=MOST_WORDS).rev().find(|&i| words.is_char_boundary(i)).unwrap_or(0);
        words.truncate(cut);
        words += "\n[... the rest left out]";
    }
    words
}

/// The files `info` (rustc's `dep-info`) says the module was made from.
fn made_from(info: &str) -> Vec<PathBuf> {
    let Some(first) = info.lines().find(|l| !l.is_empty() && !l.starts_with('#')) else { return Vec::new() };
    let Some((_, files)) = first.split_once(": ") else { return Vec::new() };
    let mut out = vec![String::new()];
    let mut chars = files.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.last_mut().expect("one at least").extend(chars.next()),
            ' ' => out.push(String::new()),
            c => out.last_mut().expect("one at least").push(c),
        }
    }
    out.into_iter().filter(|f| !f.is_empty()).map(PathBuf::from).collect()
}

/// Why `source` is not given to the compiler: it names a way to read another file. Its comments and
/// strings are read as its code is, so that nothing depends on telling them apart.
fn reads_more(source: &str) -> Option<String> {
    let whole = |i: usize, word: &str| {
        let part = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        !part(source[..i].chars().next_back()) && !part(source[i + word.len()..].chars().next())
    };
    let uses = |word: &str, how: &dyn Fn(&str, &str) -> bool| source.match_indices(word).any(|(i, _)| whole(i, word) && how(source[..i].trim_end(), source[i + word.len()..].trim_start()));
    let found = if uses("include_str", &|_, _| true) {
        "include_str"
    } else if uses("include_bytes", &|_, _| true) {
        "include_bytes"
    } else if uses("include", &|_, after| after.starts_with(['!', ',', ')', ']', '}', ';'])) {
        "include!"
    } else if uses("path", &|before, after| before.ends_with(['[', '(', ',']) && after.starts_with('=') && !after.starts_with("==")) {
        "#[path = …]"
    } else {
        return None;
    };
    Some(format!("it says `{found}`, which reads a file: a module is made of its own source and the SDK alone. Write what it needs in the source itself, and use other words in its comments."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn builder(test: &str) -> (Builder, PathBuf) {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().canonicalize().unwrap();
        let work = repo.join("target/plateau-make-tests/compile").join(test);
        (Builder::new(&repo, &work).unwrap(), work)
    }

    #[test]
    fn a_carried_element_builds_to_the_bytes_it_is_carried_as() {
        let (builder, work) = builder("bytes");
        type Build = fn(&Builder, &str, &Path) -> Result<Vec<u8>, String>;
        let kinds: [(&str, &str, &str, Build); 4] = [
            ("elements", "tree", "element.rs", Builder::build_element),
            ("elements", "spreading-oak", "element.rs", Builder::build_element),
            ("characters", "plain-person", "character.rs", Builder::build_character),
            ("areas", "ground", "area.rs", Builder::build),
        ];
        for (folder, name, file, build) in kinds {
            let source = std::fs::read_to_string(builder.repo().join(folder).join(name).join(file)).unwrap();
            let carried = std::fs::read(builder.repo().join(folder).join("modules").join(format!("{name}.wasm"))).unwrap();
            assert!(build(&builder, &source, &work.join(name)).unwrap() == carried, "{name}");
        }
    }

    #[test]
    fn nothing_made_or_carried_is_taken_to_read_a_file() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let mut read = 0;
        for folder in ["elements", "characters", "areas", "made", "made/elements", "made/characters"] {
            for dir in std::fs::read_dir(repo.join(folder)).unwrap().flatten() {
                for file in ["element.rs", "character.rs", "area.rs"] {
                    let Ok(source) = std::fs::read_to_string(dir.path().join(file)) else { continue };
                    assert_eq!(reads_more(&source), None, "{}", dir.path().display());
                    read += 1;
                }
            }
        }
        assert!(read > 30, "only {read}");
    }

    #[test]
    fn what_the_compiler_says_of_rusts_own_library_is_told() {
        let (builder, work) = builder("library");
        let tree = std::fs::read_to_string(builder.repo().join("elements/tree/element.rs")).unwrap();
        let said = builder.build_element(&format!("{tree}\nfn f() {{ vec![1.0f32].sort(); }}\n"), &work).unwrap_err();
        assert!(said.contains("the trait bound `f32: Ord` is not satisfied") && said.contains("required by a bound in"), "{said}");
        let said = builder.build_element(&format!("{tree}\nfn g() -> Point {{ point(1.0) }}\n"), &work).unwrap_err();
        assert!(said.contains("--> /element/element.rs:") && said.contains("/sdk/src/lib.rs:"), "{said}");
    }

    #[test]
    fn a_source_reads_no_file_but_its_own_and_no_environment() {
        let (builder, work) = builder("reads");
        let secret = work.join("secret.rs");
        std::fs::write(&secret, "\"the key is 12345\"").unwrap();
        let secret = secret.display().to_string();
        let tree = std::fs::read_to_string(builder.repo().join("elements/tree/element.rs")).unwrap();
        for (more, why) in [
            (format!("const X: &str = include_str!({secret:?});"), "`include_str`"),
            (format!("const X: &[u8] = include_bytes ! ({secret:?});"), "`include_bytes`"),
            (format!("const X: &str = include!({secret:?});"), "`include!`"),
            (format!("macro_rules! m {{ ($a:ident, $b:literal) => {{ $a!($b) }} }} const X: &str = m!(include, {secret:?});"), "`include!`"),
            (format!("#[path = {secret:?}] mod x;"), "`#[path = …]`"),
            (format!("#[cfg_attr(all(), path = {secret:?})] mod x;"), "`#[path = …]`"),
            // Past the words: told by what the compiler read.
            (format!("macro_rules! m {{ ($a:ident $b:literal) => {{ $a!($b) }} }} pub const X: &str = m!(include {secret:?});"), "secret.rs"),
            (format!("macro_rules! m {{ ($a:ident $b:literal) => {{ #[$a = $b] mod x; }} }} m!(path {secret:?});"), "secret.rs"),
            (format!("macro_rules! m {{ ($a:ident $b:literal) => {{ compile_error!($a!($b)); }} }} m!(include {secret:?});"), "secret.rs"),
            (format!("macro_rules! m {{ ($a:ident $b:literal) => {{ const X: () = panic!(\"{{}}\", $a!($b)); }} }} m!(include {secret:?});"), "secret.rs"),
        ] {
            let said = builder.build_element(&format!("{tree}\n{more}\n"), &work.join("reads")).unwrap_err();
            assert!(said.contains(why) && said.contains("its own source and the SDK alone") && !said.contains("12345"), "{more}: {said}");
        }
        let said = builder.build_element(&format!("{tree}\nconst X: &str = env!(\"PATH\");\n"), &work.join("env")).unwrap_err();
        assert!(said.contains("`PATH` not defined"), "{said}");
        // Words that only look alike are let be.
        assert_eq!(reads_more("// Its parts include, among others, a path = way.\nlet path = 3; let includes = f(path == 3);"), Some(reads_more("m!(include, 1)").unwrap()), "a comment is read too");
        assert_eq!(reads_more("// Its parts include a path.\nlet path = 3; let includes = f(path == 3);"), None);
    }

    #[test]
    fn what_was_read_is_told_from_the_compilers_list() {
        assert_eq!(made_from("/o/a.wasm: /my\\ own/a.rs /b.rs\n\n/b.rs:\n"), [PathBuf::from("/my own/a.rs"), PathBuf::from("/b.rs")]);
        assert_eq!(made_from("# env-dep:X\n"), Vec::<PathBuf>::new());
    }
}

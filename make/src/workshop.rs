//! An element or a character made (ISLAND_PLAN.md, I4): its brief agreed first (`agree`, `brief`),
//! then written, built, judged and mended until it keeps it (`make`), all in its folder
//! (`made/elements/NAME/`, `made/characters/NAME/`):
//!
//! - `brief.json` and `tests.json`: what it is held to. Between the two steps they are whoever asked
//!   for it's, to read and change; the writer is told them, and cannot change them after.
//! - `element.rs` (or `character.rs`): its source, and, only while it keeps every law and every test,
//!   its module beside it. If nothing kept them, the last draft is left there without a module, so it
//!   can be changed by hand (`plateau check-element`), or gone on with (`make` begins from it), but
//!   neither placed nor published.
//! - `report.md`: how it was judged, and what was seen in each of its tests. `log.md`: the words it
//!   was asked for in (private), and every round with what it cost. `rounds/`: what was asked and
//!   answered in each.
//!
//! What goes back to the writer is what broke: the compiler's words, the laws', or what a test saw
//! step by step up to where it was not so. At most `MOST_FIXES` answers go back in one go, and one
//! more of what was made better at the look.

use std::path::{Path, PathBuf};
use std::time::Instant;

use plateau_engine::gallery::{Gallery, Kind, observe};
use plateau_engine::revision;
use plateau_engine::trial::{Changed, Expect, Step, TESTS, Tests};
use serde::{Deserialize, Serialize};

use crate::brief::{BRIEF, Brief, Form};
use crate::gallery::{LINEAGE, held_by, lineage_in, named, remix, remix_dir};
use crate::{
    Builder, FitLaw, Judged, MOST_FIXES, Made, Round, Settings, Site, Writer, character_sheet, judge_character, judge_element, judge_element_at,
    site_pictures, source_of,
};

/// The most answers sent back for a brief that is none.
pub const MOST_BRIEF_FIXES: usize = 2;
/// How long what lives is left alone before it is kept (seconds of the world's clock).
pub(crate) const LEFT_ALONE: f32 = 600.0;
/// The rounds of a folder, a line each, over every time it was gone on with.
const ROUNDS: &str = "rounds/rounds.jsonl";

/// A source that was not kept: what that is called, what is asked next, and in what words.
type SentBack = (String, &'static str, String);

/// The file of a `kind`'s source and module, without its ending.
fn stem(kind: Kind) -> &'static str {
    match kind {
        Kind::Element => "element",
        Kind::Character => "character",
        Kind::Area => "area",
        Kind::Blueprint => "blueprint",
    }
}

/// One round as it is kept.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Kept {
    asked: String,
    cost: f64,
    seconds: f64,
    came: String,
}

fn rounds_of(dir: &Path) -> Vec<Kept> {
    let text = std::fs::read_to_string(dir.join(ROUNDS)).unwrap_or_default();
    text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Asks, and keeps what was asked and answered: the answer, and which round of the folder's it is.
fn ask(writer: &mut dyn Writer, dir: &Path, asked: &str, prompt: &str, pictures: Option<&Path>, say: &mut dyn FnMut(&str)) -> Result<(crate::Reply, usize), String> {
    let n = rounds_of(dir).len() + 1;
    let kept = dir.join("rounds");
    std::fs::create_dir_all(&kept).map_err(|e| format!("{}: {e}", kept.display()))?;
    // What is kept does not say where on this machine it was made.
    let here = dir.ancestors().find(|a| a.join("made").is_dir()).map(|root| format!("{}/", root.display()));
    std::fs::write(kept.join(format!("{n}-{asked}-asked.md")), here.map_or_else(|| prompt.to_string(), |root| prompt.replace(&root, ""))).ok();
    say(&format!("round {n}: asking ({asked})"));
    let reply = writer.write(prompt, pictures)?;
    std::fs::write(kept.join(format!("{n}-{asked}-answer.md")), &reply.text).ok();
    say(&format!("round {n}: {}", reply.told()));
    Ok((reply, n))
}

fn note(dir: &Path, round: &Round) -> Result<(), String> {
    use std::io::Write;
    let line = serde_json::to_string(&Kept { asked: round.asked.into(), cost: round.reply.cost, seconds: round.reply.seconds, came: round.came.clone() }).map_err(|e| e.to_string())?;
    let path = dir.join(ROUNDS);
    let mut f = std::fs::File::options().create(true).append(true).open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    writeln!(f, "{line}").map_err(|e| format!("{}: {e}", path.display()))
}

/// What a new thing is made from, if it is not made from nothing.
struct Parent {
    name: String,
    source: String,
    /// Every test that was held to: what is made of it is held to them too (`revision::inherit`).
    had: Tests,
    /// Whether no entry has them: it was never published.
    unpublished: bool,
}

/// Begins the thing `name` in its folder, made from `from` (a Gallery entry whose author lets it be
/// remixed, or the name of another made folder that is not published yet) if that is given: the
/// folder, with the source, and the lineage and tests an unpublished one has, copied into it.
/// Nothing made or agreed to is ever begun over.
pub fn begin(root: &Path, kind: Kind, name: &str, from: Option<&str>) -> Result<PathBuf, String> {
    named(name)?;
    let dir = remix_dir(root, kind, name);
    let source = format!("{}.rs", stem(kind));
    if dir.join(BRIEF).exists() && !dir.join(&source).with_extension("wasm").exists() {
        return Err(format!("{} has a brief already: go on with it with --brief {name}, or give the new one another --name", dir.display()));
    }
    if dir.join(&source).exists() {
        return Err(format!("{} is there already: give the new one another --name (to make it from that one, --from {name} too)", dir.display()));
    }
    let Some(from) = from else {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        return Ok(dir);
    };
    let gallery = Gallery::at(root);
    match gallery.resolve(from) {
        Ok(m) if m.kind == kind => remix(root, &gallery, &m, name),
        Ok(m) => Err(format!("{} is no {} but a {}", m.authored.name, kind.name(), m.kind.name())),
        Err(e) => {
            // Not published: its source, and what that was made from.
            let other = remix_dir(root, kind, from);
            let text = std::fs::read_to_string(other.join(&source)).map_err(|_| format!("nothing to make it from: {e:#}, and there is no {}", other.join(&source).display()))?;
            std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            std::fs::write(dir.join(&source), text).map_err(|e| format!("{}: {e}", dir.display()))?;
            for file in [LINEAGE, TESTS].into_iter().filter(|f| other.join(f).exists()) {
                std::fs::copy(other.join(file), dir.join(file)).map_err(|e| format!("{}: {e}", dir.join(file).display()))?;
            }
            Ok(dir)
        }
    }
}

/// What the thing in `dir` is made from, as `begin` left it: tests are there already only of one that
/// was not published.
fn parent(root: &Path, kind: Kind, dir: &Path) -> Result<Option<Parent>, String> {
    let Some(source) = source_in(kind, dir) else { return Ok(None) };
    let own = Tests::beside(dir)?;
    let unpublished = own.is_some();
    let had = held_to(root, dir, own.unwrap_or_default())?;
    let name = match lineage_in(root, dir)?.parent.filter(|_| !unpublished) {
        Some(sha) => Gallery::at(root).manifest(&sha).map_err(|e| format!("{e:#}"))?.authored.name,
        None => format!("another {} made here", kind.name()),
    };
    Ok(Some(Parent { name, source, had, unpublished }))
}

fn source_in(kind: Kind, dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(format!("{}.rs", stem(kind)))).ok()
}

/// Makes `brief` whole for a thing in `dir` made from the unpublished `p`: `held`, every test it is
/// held to, becomes its own, since no entry has `p`'s to be inherited from, and it names the forms
/// they come to. A reason to change one is kept only for what an entry further back is held to, where
/// it is asked for again. The reasons that are not.
fn carry(root: &Path, dir: &Path, p: &Parent, held: Tests, brief: &mut Brief) -> Result<Vec<Changed>, String> {
    let older = match lineage_in(root, dir)?.parent {
        Some(sha) => Gallery::at(root).manifest(&sha).map_err(|e| format!("{e:#}"))?.authored.tests.cases,
        None => Vec::new(),
    };
    let (mut changed, told): (Vec<Changed>, Vec<Changed>) = held.changed.into_iter().partition(|c| older.iter().any(|o| o.name == c.name));
    for c in &p.had.changed {
        if !changed.iter().any(|k| k.name == c.name) {
            changed.push(c.clone());
        }
    }
    for step in held.cases.iter().flat_map(|c| &c.steps) {
        if let Step::Expect(Expect { form: Some(name), .. }) = step
            && !brief.forms.iter().any(|f| f.name == *name)
        {
            brief.forms.push(Form { name: name.clone(), when: format!("as {} came to it", p.name) });
        }
    }
    brief.tests = Tests { cases: held.cases, changed };
    Ok(told)
}

/// All the tests the thing in `dir` is held to: `own`, and those of the Gallery entry it was made
/// from.
pub fn held_to(root: &Path, dir: &Path, own: Tests) -> Result<Tests, String> {
    held_by(&Gallery::at(root), lineage_in(root, dir)?.parent.as_deref(), own)
}

/// The brief agreed on for the thing in `dir`, if it has one, and every test it is held to. Changed by
/// hand into what cannot be held to, it is not gone on from.
pub fn agreed(root: &Path, kind: Kind, dir: &Path) -> Result<Option<(Brief, Tests)>, String> {
    let Some(brief) = Brief::load(dir)? else { return Ok(None) };
    let held = held_to(root, dir, brief.tests.clone())?;
    brief.check(kind, &held).map_err(|why| format!("{}: {why}", dir.join(BRIEF).display()))?;
    Ok(Some((brief, held)))
}

/// Asks for the brief of what `words` ask for, begun in `dir`, for `site` if it is made for one, and
/// keeps it there for whoever asked to agree to. A brief that is none, or that would drop what the
/// thing it is made from did without saying why, goes back with the reason.
pub fn agree(writer: &mut dyn Writer, root: &Path, kind: Kind, dir: &Path, words: &str, site: Option<&Site>, say: &mut dyn FnMut(&str)) -> Result<Brief, String> {
    let from = parent(root, kind, dir)?;
    let what = kind.name();
    let mut prompt = format!("Someone asks for this Plateau {what}: {words}\n\n");
    if let Some(site) = site {
        prompt += &format!("It is made for this site:\n\n{}\n", site.context.describe_for_prompt());
    }
    if let Some(p) = &from {
        prompt += &format!("It is made from {}, whose source is:\n\n```rust\n{}```\n\n", p.name, p.source);
        if !p.had.cases.is_empty() {
            let tests = serde_json::to_string_pretty(&p.had.cases).unwrap_or_default();
            prompt += &format!("It is held to these tests of that too, without your repeating them. To change one or leave it out, name it in `changed` and say why:\n\n```json\n{tests}\n```\n\n");
        }
    }
    prompt += &format!(
        "Do not write any Rust yet. First say what the {what} will do, for whoever asks to agree to: its brief, as \"The brief\" in your guide has it. Say \
         under `cannot` what of the request nothing here can do. Answer with one ```json block."
    );
    let mut asked = "brief";
    for left in (0..=MOST_BRIEF_FIXES).rev() {
        let (reply, n) = ask(writer, dir, asked, &prompt, None, say)?;
        let mut dropped = Vec::new();
        let brief = Brief::of_answer(&reply.text, words).and_then(|mut b| {
            let held = match &from {
                Some(p) => revision::inherit(&p.name, &p.had, b.tests.clone())?,
                None => held_to(root, dir, b.tests.clone())?,
            };
            b.check(kind, &held)?;
            if let Some(p) = from.as_ref().filter(|p| p.unpublished) {
                dropped = carry(root, dir, p, held, &mut b)?;
            }
            Ok(b)
        });
        let came = brief.as_ref().map_or_else(|why| format!("no brief: {why}"), |b| format!("a brief with {}", tests(b.tests.cases.len())));
        say(&format!("round {n}: {came}"));
        note(dir, &Round { asked, reply, came: came.clone() })?;
        match brief {
            Ok(brief) => {
                for c in dropped {
                    say(&format!("no longer held to {:?}: {}", c.name, c.why));
                }
                brief.save(dir)?;
                write(&dir.join("log.md"), log(words, dir, "It has a brief to be agreed to. Nothing is made yet", None))?;
                return Ok(brief);
            }
            Err(why) if left > 0 => prompt = format!("That is no brief to agree to: {why}\n\nAnswer with the whole of it again, put right, in one ```json block."),
            Err(why) => {
                write(&dir.join("log.md"), log(words, dir, "No brief came of it", Some(&why)))?;
                return Err(format!("no brief came of it after {} answers. The last: {why}", MOST_BRIEF_FIXES + 1));
            }
        }
        asked = "rebrief";
    }
    unreachable!("the last answer is a brief or an error")
}

/// What is to be made, and all it is held to: the laws alone, if it has no brief and no tests.
pub struct Job<'a> {
    pub root: &'a Path,
    pub kind: Kind,
    pub words: &'a str,
    /// Its folder.
    pub dir: &'a Path,
    pub site: Option<&'a Site>,
    pub brief: Option<&'a Brief>,
    /// Every test it is held to (`held_to`).
    pub tests: Tests,
    pub settings: Settings,
}

/// What came of one answer.
pub(crate) enum Came {
    /// It keeps everything. What is said of it, and, where one look is still to be had, its pictures
    /// and what is asked with them.
    Kept { source: String, said: String, look: Option<(PathBuf, String)> },
    /// What it is called, what is asked next, and in what words. What was written is kept to be gone
    /// on with, if anything was.
    Broke { source: Option<String>, said: String, next: &'static str, words: String },
}

/// Asks for `first`, and goes on asking with what `judge` says of each answer (its round, and whether
/// the one look was had), until one keeps everything and was looked at, or `MOST_FIXES` were sent
/// back. What was made better at the look and broke may be put right once more, however many there
/// were. What was kept is in `made`; what is returned is the last that was not, if none was.
pub(crate) fn go_round(
    writer: &mut dyn Writer, dir: &Path, first: (String, Option<PathBuf>), made: &mut Made, judge: &mut dyn FnMut(&str, usize, bool) -> Result<Came, String>, say: &mut dyn FnMut(&str),
) -> Result<Option<String>, String> {
    let (mut prompt, mut pictures) = first;
    let mut asked = "write";
    let mut draft = None;
    loop {
        let (reply, n) = match ask(writer, dir, asked, &prompt, pictures.as_deref(), say) {
            Ok(answered) => answered,
            Err(e) if made.kept.is_some() => {
                say(&format!("stopped ({e}); keeping the last version that kept everything"));
                break;
            }
            Err(e) => return Err(e),
        };
        pictures = None;
        if asked == "look" {
            made.looked = true;
        }
        let (came, next) = match judge(&reply.text, n, made.looked)? {
            Came::Kept { source, said, look } => {
                (made.kept, made.last) = (Some(source), None);
                (said, look.map(|(folder, words)| {
                    pictures = Some(folder);
                    ("look", words)
                }))
            }
            Came::Broke { source, said, next, words } => {
                draft = source.or(draft);
                made.last = Some(words.clone());
                (said, Some((next, words)))
            }
        };
        say(&format!("round {n}: {came}"));
        let round = Round { asked, reply, came };
        note(dir, &round)?;
        made.rounds.push(round);
        let Some((kind, words)) = next else { break };
        if kind != "look" {
            if made.fixes >= MOST_FIXES + usize::from(made.looked) {
                break;
            }
            made.fixes += 1;
        }
        asked = kind;
        prompt = words;
    }
    if made.kept.is_some() {
        made.last = None;
        return Ok(None);
    }
    Ok(draft)
}

impl Job<'_> {
    fn source(&self) -> PathBuf {
        self.dir.join(format!("{}.rs", stem(self.kind)))
    }

    fn module(&self) -> PathBuf {
        self.source().with_extension("wasm")
    }

    /// The laws, then the brief and the tests: a module that breaks a law is not tried further.
    pub fn judge(&self, module: &[u8]) -> Judged {
        let started = Instant::now();
        let mut judged = match (self.kind, self.site) {
            (Kind::Character, _) => judge_character(module),
            (_, Some(site)) => judge_element_at(module, site, self.settings),
            (_, None) => judge_element(module, self.settings),
        };
        if !judged.kept() {
            return judged;
        }
        let mut lives = false;
        match observe(module, self.kind, stem(self.kind)) {
            Ok(is) => {
                lives = !is.forms.is_empty();
                judged.broken.extend(self.brief.map(|b| b.unkept(&is)).unwrap_or_default());
            }
            Err(e) => judged.broken.push(("being observed".into(), format!("{e:#}"))),
        }
        match revision::try_tests(self.root, module, self.kind, stem(self.kind), &self.tests) {
            Ok(tried) => judged.tried = tried,
            Err(why) => judged.broken.push(("its tests".into(), why)),
        }
        for t in &judged.tried {
            if let Some(why) = &t.broke {
                let saw: String = t.saw.iter().map(|s| format!("\n  - {s}")).collect();
                judged.broken.push((format!("the test {:?}", t.name), format!("{why}. What was seen on the way:{saw}")));
            }
        }
        // Whatever it would go on to do, the engine stops it: how, whoever asked for it is told.
        if lives && judged.kept() {
            match revision::leave(self.root, module, stem(self.kind), &self.tests, LEFT_ALONE) {
                Ok(left) => judged.left = Some(left),
                Err(why) => judged.broken.push(("being left alone".into(), why)),
            }
        }
        judged.seconds = started.elapsed().as_secs_f64();
        judged
    }

    /// `source` built and judged, and kept in the folder if it is to be: how it was judged, or what
    /// goes back to the writer.
    fn try_source(&self, builder: &Builder, source: &str) -> Result<Result<Box<Judged>, SentBack>, String> {
        let file = format!("{}.rs", stem(self.kind));
        let build = self.dir.join("build");
        let built = match self.kind {
            Kind::Character => builder.build_character(source, &build),
            _ => builder.build_element(source, &build),
        };
        std::fs::remove_dir_all(&build).ok();
        let module = match built {
            Ok(module) => module,
            Err(words) => {
                let said = format!("It does not build. The compiler says:\n\n```\n{words}\n```\n\nAnswer with the whole of `{file}` again, fixed, in one ```rust block.");
                return Ok(Err(("does not build".into(), "compile", said)));
            }
        };
        let judged = self.judge(&module);
        if judged.kept() {
            write(&self.source(), source.to_string())?;
            std::fs::write(self.module(), &module).map_err(|e| format!("{}: {e}", self.module().display()))?;
            write(&self.dir.join("report.md"), report(&module, &judged, self.brief))?;
            return Ok(Ok(Box::new(judged)));
        }
        let names: Vec<_> = judged.broken.iter().map(|b| b.0.clone()).collect();
        let list: String = judged.broken.iter().map(|(law, why)| format!("- **{law}**: {why}\n")).collect();
        let said = format!("It builds, but it breaks:\n\n{list}\nAnswer with the whole of `{file}` again, fixed, in one ```rust block.");
        Ok(Err((format!("breaks: {}", names.join(", ")), "laws", said)))
    }

    /// What is asked for first, with where its pictures are, if it is given any.
    fn first(&self, from: Option<&str>, begun: Option<&str>) -> Result<(String, Option<PathBuf>), String> {
        let file = format!("{}.rs", stem(self.kind));
        let mut pictures = None;
        let mut prompt = match (self.kind, self.site) {
            (Kind::Character, _) => format!("Make this Plateau character (`plateau:character@0.2.0`): {}\n\n", self.words),
            (_, None) => format!("Make this standalone composable Plateau element: {}\n\n", self.words),
            (_, Some(site)) => {
                site.context.save(&self.dir.join("element.site")).map_err(|e| format!("{e:#}"))?;
                let folder = self.dir.join("site");
                let shown = site_pictures(site, None, &folder, self.settings)?;
                let prompt = site_prompt(self.words, site, &folder, &shown);
                pictures = Some(folder);
                prompt
            }
        };
        if let Some(brief) = self.brief {
            let whole = Brief { tests: self.tests.clone(), ..brief.clone() };
            prompt += &format!(
                "## Its brief\n\nThis is agreed with whoever asked. It is held to every form and param by its name, and every test is run on it. None of it is yours to \
                 change: if a test seems wrong, make what it asks for.\n\n```json\n{}\n```\n\n",
                whole.json()
            );
        }
        if let Some(source) = from {
            prompt += &format!("## What it is made from\n\nBegin from this source, and change what the brief asks for and nothing else:\n\n```rust\n{source}```\n\n");
        }
        if let Some(said) = begun {
            // It ends with what to answer with.
            return Ok((prompt + said, pictures));
        }
        Ok((prompt + &format!("Answer with the whole of `{file}` in one ```rust block."), pictures))
    }

    /// Its pictures, for the one look it is given once it is kept, and what is said of them.
    fn look(&self, judged: &Judged) -> Result<Option<(PathBuf, String)>, String> {
        let folder = self.dir.join("pictures");
        if let Some(site) = self.site {
            let module = std::fs::read(self.module()).map_err(|e| e.to_string())?;
            let shown = site_pictures(site, Some(&module), &folder, self.settings)?;
            return Ok(Some((folder.clone(), fitted_said(&folder, &shown, &judged.notes))));
        }
        if self.kind != Kind::Character {
            return Ok(None);
        }
        let module = std::fs::read(self.module()).map_err(|e| e.to_string())?;
        let sheet = folder.join("look.png");
        let Ok(caption) = character_sheet(&module, &sheet, 220) else { return Ok(None) };
        std::fs::copy(&sheet, self.dir.join("look.png")).ok();
        let said = format!(
            "It builds and keeps every law. This is its sheet, as the engine poses it and the game draws it: `{}` (read it with your Read tool). {caption}\n\n\
             Look at it as a player would: are its proportions right, does it read as what was asked from every side, has it a face (or the markings of its \
             kind), do the joints overlap so no gap opens as they turn, do its feet stand on the ground and stay flat while planted, does it sit well? Make it \
             better. Answer with the whole of `character.rs` again in one ```rust block.",
            sheet.display()
        );
        Ok(Some((folder, said)))
    }

    /// Writes it, builds it, judges it and has it mended, until it keeps everything or has been sent
    /// back `MOST_FIXES` times. A draft that is there already (left by the last time, or changed by
    /// hand since) is judged first, and gone on from.
    pub fn work(&self, writer: &mut dyn Writer, builder: &Builder, say: &mut dyn FnMut(&str)) -> Result<Made, String> {
        let started = Instant::now();
        std::fs::create_dir_all(self.dir.join("rounds")).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let mut made = Made { kept: None, rounds: Vec::new(), fixes: 0, looked: false, seconds: 0.0, last: None };
        // What is there is what `begin` left to begin from, or a draft since.
        let written = rounds_of(self.dir).iter().any(|r| !r.asked.ends_with("brief"));
        let there = source_in(self.kind, self.dir);
        let (from, draft) = if written { (None, there) } else { (there, None) };
        let mut begun = None;
        if let Some(source) = &draft {
            match self.try_source(builder, source)? {
                Ok(_) => {
                    say("what is there keeps every law and every test");
                    made.kept = Some(source.clone());
                    made.seconds = started.elapsed().as_secs_f64();
                    return Ok(made);
                }
                Err((came, _, words)) => {
                    say(&format!("what is there {came}: going on from it"));
                    // No longer what its source builds to.
                    std::fs::remove_file(self.module()).ok();
                    begun = Some(format!("## What there is of it\n\n```rust\n{source}```\n\n{words}"));
                }
            }
        }
        let first = self.first(from.as_deref(), begun.as_deref())?;
        let mut judge = |answer: &str, n: usize, looked: bool| {
            let Some(source) = source_of(answer) else {
                let words = format!("There is no ```rust block in your answer. Answer with the whole of `{}.rs` in one ```rust block.", stem(self.kind));
                return Ok(Came::Broke { source: None, said: "no source".into(), next: "compile", words });
            };
            std::fs::write(self.dir.join(format!("rounds/{n}.rs")), &source).ok();
            Ok(match self.try_source(builder, &source)? {
                Ok(judged) => {
                    let said = match judged.tried.len() {
                        0 => "keeps every law".to_string(),
                        t => format!("keeps every law and {}", tests(t)),
                    };
                    Came::Kept { source, said, look: if looked { None } else { self.look(&judged)? } }
                }
                Err((said, next, words)) => Came::Broke { source: Some(source), said, next, words },
            })
        };
        // Nothing kept everything: the last draft is there to be gone on with, and no module.
        if let Some(last) = go_round(writer, self.dir, first, &mut made, &mut judge, say)?.or(draft).filter(|_| made.kept.is_none()) {
            write(&self.source(), last)?;
        }
        made.seconds = started.elapsed().as_secs_f64();
        Ok(made)
    }
}

/// Makes the thing begun in `dir` as its brief has it, or goes on with what there is of it.
#[allow(clippy::too_many_arguments)]
pub fn make(writer: &mut dyn Writer, builder: &Builder, root: &Path, kind: Kind, dir: &Path, site: Option<&Site>, settings: Settings, say: &mut dyn FnMut(&str)) -> Result<Made, String> {
    let (brief, tests) = agreed(root, kind, dir)?.ok_or_else(|| format!("{} has no brief to be made by", dir.display()))?;
    let job = Job { root, kind, words: &brief.asked, dir, site, brief: Some(&brief), tests, settings };
    let made = job.work(writer, builder, say)?;
    let state = if made.kept.is_some() { "Keeps everything it is held to" } else { "Does not keep everything it is held to" };
    write(&dir.join("log.md"), log(&brief.asked, dir, state, made.last.as_deref()))?;
    Ok(made)
}

fn tests(n: usize) -> String {
    if n == 1 { "1 test".into() } else { format!("{n} tests") }
}

pub(crate) fn write(path: &Path, text: String) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// How a module was judged: its hash, its brief, the laws, and what was seen in each test. None of
/// it is the prompt.
pub fn report(module: &[u8], judged: &Judged, brief: Option<&Brief>) -> String {
    let mut s = format!("# Judged\n\nModule `{}`, {} bytes.\n\n", plateau_engine::modules::sha256_hex(module), module.len());
    if let Some(brief) = brief {
        s += &format!("{}\n\n", brief.does);
        for c in &brief.cannot {
            s += &format!("- cannot: {}: {}\n", c.asked, c.why);
        }
    }
    s += if judged.kept() { "\n## Laws\n\nKept every one.\n" } else { "\n## What it breaks\n\n" };
    for (law, why) in &judged.broken {
        s += &format!("- **{law}**: {why}\n");
    }
    for n in &judged.notes {
        s += &format!("- noted: {n}\n");
    }
    if let Some(left) = &judged.left {
        s += "\n## Left alone\n\n";
        for line in left.lines() {
            s += &format!("- {line}\n");
        }
        s += "\nIn the game, `Shift+0` pauses the one aimed at and lets it go on, and `P`, then `X`, takes it away.\n";
    }
    if !judged.tried.is_empty() {
        s += "\n## Tests\n";
    }
    for t in &judged.tried {
        s += &format!("\n### {}: {}\n\n", t.name, t.broke.as_ref().map_or("kept".to_string(), |why| format!("BROKE, {why}")));
        for saw in &t.saw {
            s += &format!("- {saw}\n");
        }
    }
    s
}

/// The making of what is in `dir` in words, for its `log.md`: what state it is in, every round so
/// far, over every time it was gone on with, and what was last said of it, if it is not kept.
pub fn log(words: &str, dir: &Path, state: &str, last: Option<&str>) -> String {
    let rounds = rounds_of(dir);
    let total = |of: fn(&Kept) -> f64| rounds.iter().map(of).sum::<f64>();
    let mut s = format!(
        "# {words}\n\n{state}, after {} rounds, {:.0} s of the writer's, worth {} (estimated, actual billing unknown).\n\n| Round | Asked | Took | At the API's prices | Came |\n|---|---|---|---|---|\n",
        rounds.len(),
        total(|r| r.seconds),
        crate::price(total(|r| r.cost))
    );
    for (i, r) in rounds.iter().enumerate() {
        s += &format!("| {} | {} | {:.0} s | ${:.2} | {} |\n", i + 1, r.asked, r.seconds, r.cost, r.came.replace('|', "\\|").replace('\n', " "));
    }
    if let Some(last) = last {
        s += &format!("\n## What was last said of it\n\n{last}\n");
    }
    s
}

/// The first prompt for an element made for a site.
fn site_prompt(words: &str, site: &Site, dir: &Path, shown: &[(String, String)]) -> String {
    let list: String = shown.iter().map(|(file, what)| format!("- `{}`: {what}\n", dir.join(file).display())).collect();
    let law = match site.held_to() {
        FitLaw::Cavity => {
            "It is made **for this opening** and is held to it (\"Fitting an opening\" in your guide): its frame meets the wall all the way round, going a \
             little into it; a leaf, if it has one, shuts it all, and `F` opens and shuts it; and whoever could walk in through the bare opening still can.\n\n"
        }
        FitLaw::Ground => "It is made **for this ground** and is held to it: it stands on the ground in every quarter of its footprint, where that is not water.\n\n",
        FitLaw::Span => {
            "It is made **to span this gap** and is held to it: its deck runs along its local x or z, both its ends rest on the ground on either side, \
             there is a gap under its middle, and someone as tall as whoever measured the site walks across it from end to end.\n\n"
        }
        FitLaw::Wall => {
            "It is made **for this wall** and is held to it: its back (its local -Z side, at z = 0) lies on the wall's face over at least three quarters \
             of it, neither standing off it nor sunk into it.\n\n"
        }
        _ => "It is made to go here, at the frame's origin; nothing holds it to the site but sense.\n\n",
    };
    format!(
        "Make this standalone composable Plateau element: {words}\n\n## Its site\n\n{}\n{law}Pictures of the site (read them with your Read tool before \
         writing):\n\n{list}\n",
        site.context.describe_for_prompt()
    )
}

/// What to say when a site's element keeps every law: look at it in its place.
fn fitted_said(dir: &Path, shown: &[(String, String)], notes: &[String]) -> String {
    let list: String = shown.iter().map(|(file, what)| format!("- `{}`: {what}\n", dir.join(file).display())).collect();
    let noted: String = if notes.is_empty() {
        String::new()
    } else {
        format!("Noted, not held against it:\n\n{}\n", notes.iter().map(|n| format!("- {n}\n")).collect::<String>())
    };
    format!(
        "It builds, keeps every law, and fits. These are pictures of it in its place, as the engine draws it (read them with your Read tool; its \
         tints are not drawn):\n\n{list}\n{noted}Look at them as the one who asked for it would. Does it look like what was asked, and as if it \
         had always been there? Is anything missing, wrong, or too plain? Then answer with the whole of `element.rs` again, made better, in one ```rust block, \
         keeping every law. If it is already as good as you can make it, answer with it unchanged."
    )
}

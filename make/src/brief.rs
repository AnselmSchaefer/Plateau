//! What a thing is to do, said before any of it is written (ISLAND_PLAN.md, I4: "Agree on observable
//! behaviour").
//!
//! The writer is asked for it first, in answer to the words the thing was asked for in: what it does,
//! what it can be given, the forms it goes through, what was asked that no element can do here, and
//! tests (`plateau_engine::trial`) that show the rest. Whoever asked reads it, changes it if they
//! like (`brief.json` and `tests.json` in the made folder), and only then is it made
//! (`workshop::make`), held to every word of it that can be observed. The writer cannot change it
//! any more.
//!
//! A brief is checked as strictly as a module is: every form is reached by a test, and no test asks
//! for what is never seen. So what no law of the world can do is found here, and said under
//! `cannot`, not found out after the last repair.

use std::collections::BTreeSet;
use std::path::Path;

use plateau_engine::gallery::{Kind, Observed};
use plateau_engine::trial::{Case, Step, TESTS, Tests};
use serde::{Deserialize, Serialize};

/// The brief, beside the source it is of. Its tests are apart, in `tests.json`, as every made
/// thing's are.
pub const BRIEF: &str = "brief.json";
/// The param every growing body declares first (`make/ELEMENT_GUIDE.md`): the engine's, not the
/// brief's to name.
const REVISION: &str = "body revision";
const MOST_NAMED: usize = 16;
const LONGEST: usize = 600;

/// What a thing is to do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Brief {
    /// The words it was asked for in.
    #[serde(default)]
    pub asked: String,
    /// What whoever comes upon it sees it do, in a few sentences.
    pub does: String,
    /// What it can be given when it is placed, by the names it declares.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<Setting>,
    /// The forms its life goes through.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<Form>,
    /// What was asked and cannot be.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cannot: Vec<Cannot>,
    #[serde(default, skip_serializing_if = "Tests::is_empty")]
    pub tests: Tests,
}

/// One thing it can be given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Setting {
    pub name: String,
    pub low: f32,
    pub high: f32,
    pub initial: f32,
    /// What it is, and in what unit.
    pub means: String,
}

/// One form of its life.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Form {
    pub name: String,
    /// What brings it to that.
    pub when: String,
}

/// What was asked that nothing here can do.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cannot {
    pub asked: String,
    pub why: String,
    /// What it does in its place, if anything.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub instead: String,
}

impl Brief {
    /// The brief in an answer to `words`: its last ```json block, not checked yet.
    pub fn of_answer(text: &str, words: &str) -> Result<Brief, String> {
        let json = crate::block_of(text, "json").ok_or("there is no ```json block in your answer")?;
        let mut brief: Brief = serde_json::from_str(&json).map_err(|e| format!("it is not a brief as the guide has it: {e}"))?;
        brief.asked = words.to_string();
        Ok(brief)
    }

    /// Whether it says enough, and nothing a `kind` can never be seen to do. `held`: every test it is
    /// held to, its own and those of what it is made from.
    pub fn check(&self, kind: Kind, held: &Tests) -> Result<(), String> {
        let said = |what: &str, text: &str| match text.trim().len() {
            1..=LONGEST => Ok(()),
            _ => Err(format!("say {what} in 1 to {LONGEST} bytes")),
        };
        said("what it does (`does`)", &self.does)?;
        if [self.params.len(), self.forms.len(), self.cannot.len()].into_iter().any(|n| n > MOST_NAMED) {
            return Err(format!("a brief names at most {MOST_NAMED} params, forms, and things that cannot be"));
        }
        for c in &self.cannot {
            said("what was asked", &c.asked)?;
            said(&format!("why {:?} cannot be", c.asked), &c.why)?;
        }
        if kind != Kind::Element && !(self.params.is_empty() && self.forms.is_empty()) {
            return Err(format!("a {} has no params by name and no forms", kind.name()));
        }
        if self.forms.is_empty() && !self.params.is_empty() {
            return Err("only an element with forms names its params: give it a form to be in, or leave its params out".into());
        }
        let mut names = BTreeSet::new();
        for p in &self.params {
            said(&format!("what the param {:?} means", p.name), &p.means)?;
            if p.name.trim().is_empty() || !names.insert(&p.name) {
                return Err(format!("two params are named {:?}, or it has no name", p.name));
            }
            if ![p.low, p.high, p.initial].iter().all(|v| v.is_finite()) || !(p.low..=p.high).contains(&p.initial) {
                return Err(format!("the param {:?} goes from its low to its high, and is within them at first", p.name));
            }
        }
        let mut forms = BTreeSet::new();
        for f in &self.forms {
            said(&format!("when it comes to be {:?}", f.name), &f.when)?;
            if f.name.trim().is_empty() || !forms.insert(f.name.as_str()) {
                return Err(format!("two forms are named {:?}, or it has no name", f.name));
            }
        }
        self.tests.check(kind)?;
        if self.tests.is_empty() {
            return Err("it has no tests: show what it does with one at least".into());
        }
        held.check(kind)?;
        let expected = |case: &Case| case.steps.iter().filter_map(|s| if let Step::Expect(e) = s { e.form.clone() } else { None }).collect::<Vec<_>>();
        // What it is made from came to these.
        let theirs: BTreeSet<String> = held.cases.iter().filter(|c| !self.tests.cases.contains(c)).flat_map(expected).collect();
        for case in &self.tests.cases {
            for (name, v) in case.params.iter().filter(|(n, _)| *n != REVISION) {
                let p = self.params.iter().find(|p| p.name == *name).ok_or_else(|| format!("the test {:?} gives it {name:?}, which is no param of the brief", case.name))?;
                if !(p.low..=p.high).contains(v) {
                    return Err(format!("the test {:?} gives it {name} {v}, outside {} to {}", case.name, p.low, p.high));
                }
            }
            if let Some(form) = expected(case).into_iter().find(|f| !forms.contains(f.as_str()) && !theirs.contains(f)) {
                return Err(format!("the test {:?} expects the form {form:?}, which is none of the brief's", case.name));
            }
        }
        let seen: BTreeSet<String> = held.cases.iter().flat_map(expected).collect();
        match self.forms.iter().find(|f| !seen.contains(&f.name)) {
            Some(f) => Err(format!("no test comes to the form {:?}: show that it does, or leave it out", f.name)),
            None => Ok(()),
        }
    }

    /// What of it a module that is `is` does not declare as it says: each by what of the brief it is
    /// of, and why.
    pub fn unkept(&self, is: &Observed) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for f in self.forms.iter().filter(|f| !is.forms.contains(&f.name)) {
            out.push(("the brief's forms".to_string(), format!("it declares no form {:?} (it has {})", f.name, listed(&is.forms))));
        }
        for p in &self.params {
            let why = match is.params.iter().find(|q| q.name == p.name) {
                None => format!("it declares no param {:?} (it has {})", p.name, listed(&is.params.iter().map(|q| q.name.clone()).collect::<Vec<_>>())),
                Some(q) if (q.low, q.high, q.initial) != (p.low, p.high, p.initial) => {
                    format!("its param {:?} goes from {} to {} and is {} at first, not {} to {} and {}", p.name, q.low, q.high, q.initial, p.low, p.high, p.initial)
                }
                Some(_) => continue,
            };
            out.push(("the brief's params".to_string(), why));
        }
        out
    }

    /// All of it in lines, for whoever is to agree to it.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![self.does.clone()];
        out.extend(self.params.iter().map(|p| format!("takes   {} {} to {}, {} at first: {}", p.name, p.low, p.high, p.initial, p.means)));
        out.extend(self.forms.iter().map(|f| format!("form    {}: {}", f.name, f.when)));
        out.extend(self.cannot.iter().map(|c| {
            let instead = if c.instead.is_empty() { String::new() } else { format!("; instead: {}", c.instead) };
            format!("CANNOT  {}: {}{instead}", c.asked, c.why)
        }));
        out.extend(self.tests.cases.iter().map(|c| format!("test    {c}")));
        out.extend(self.tests.changed.iter().map(|c| format!("no longer held to {:?}: {}", c.name, c.why)));
        out
    }

    /// The whole of it as the writer is given it.
    pub fn json(&self) -> String {
        serde_json::to_string_pretty(&Brief { asked: String::new(), ..self.clone() }).unwrap_or_default()
    }

    /// Kept in `dir`: `brief.json`, and its tests in `tests.json`.
    pub fn save(&self, dir: &Path) -> Result<(), String> {
        let write = |name: &str, json: serde_json::Result<String>| {
            let path = dir.join(name);
            std::fs::write(&path, json.map_err(|e| e.to_string())? + "\n").map_err(|e| format!("{}: {e}", path.display()))
        };
        write(BRIEF, serde_json::to_string_pretty(&Brief { tests: Tests::default(), ..self.clone() }))?;
        write(TESTS, serde_json::to_string_pretty(&self.tests))
    }

    /// The brief kept in `dir`, if there is one, as it was agreed to or changed by hand since, not
    /// checked again.
    pub fn load(dir: &Path) -> Result<Option<Brief>, String> {
        let Some(mut brief): Option<Brief> = crate::gallery::read_beside(&dir.join(BRIEF), |t| serde_json::from_str(t))? else { return Ok(None) };
        brief.tests = Tests::beside(dir)?.unwrap_or_default();
        Ok(Some(brief))
    }
}

fn listed(names: &[String]) -> String {
    if names.is_empty() { "none".into() } else { names.iter().map(|n| format!("{n:?}")).collect::<Vec<_>>().join(", ") }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WILLOW: &str = r#"{
        "does": "A cutting that grows into a willow while its foot is wet.",
        "params": [{"name": "patience", "low": 1, "high": 60, "initial": 2, "means": "seconds between its steps"}],
        "forms": [{"name": "a cutting", "when": "planted"}, {"name": "a willow", "when": "its foot was wet long enough"}],
        "cannot": [{"asked": "weeps real tears", "why": "an element pours no water", "instead": "its leaves hang"}],
        "tests": {"cases": [
            {"name": "in dry ground it waits", "steps": [{"wait": 9}, {"expect": {"form": "a cutting"}}]},
            {"name": "in wet ground it grows", "wet": true, "params": {"patience": 1}, "steps": [{"wait": 5}, {"expect": {"form": "a willow", "grew": [0.5, 3]}}]}
        ]}
    }"#;

    fn read_as(json: &str, kind: Kind) -> Result<Brief, String> {
        let brief = Brief::of_answer(&format!("Here:\n```json\n{json}\n```\n"), "a willow that weeps")?;
        brief.check(kind, &brief.tests).map(|()| brief)
    }

    fn read(json: &str) -> Result<Brief, String> {
        read_as(json, Kind::Element)
    }

    #[test]
    fn a_brief_is_kept_as_it_was_agreed_to() {
        let brief = read(WILLOW).unwrap();
        assert_eq!(brief.asked, "a willow that weeps");
        let dir = std::env::temp_dir().join(format!("plateau-brief-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(Brief::load(&dir).unwrap(), None);
        brief.save(&dir).unwrap();
        assert!(!std::fs::read_to_string(dir.join(BRIEF)).unwrap().contains("cases"), "its tests are in one place");
        assert_eq!(Brief::load(&dir).unwrap(), Some(brief.clone()));
        std::fs::write(dir.join(TESTS), "{\"case\": []}").unwrap();
        assert!(Brief::load(&dir).unwrap_err().contains("tests.json: unknown field `case`"));
        std::fs::remove_dir_all(&dir).unwrap();
        let lines = brief.lines().join("\n");
        assert!(lines.contains("CANNOT  weeps real tears: an element pours no water; instead: its leaves hang"), "{lines}");
        assert!(lines.contains("test    \"in wet ground it grows\": in a puddle, given patience 1, 5 s pass; it is \"a willow\", grown by 0.5 to 3 m"), "{lines}");
        assert!(!brief.json().contains("weeps\""), "the words are given apart");
    }

    #[test]
    fn a_brief_that_could_not_be_held_to_is_refused_with_why() {
        for (from, to, why) in [
            ("\"does\": \"A cutting that grows into a willow while its foot is wet.\"", "\"does\": \" \"", "say what it does"),
            ("\"form\": \"a cutting\"", "\"form\": \"a seed\"", "expects the form \"a seed\", which is none"),
            ("{\"form\": \"a willow\", \"grew\": [0.5, 3]}", "{\"form\": \"a cutting\"}", "no test comes to the form \"a willow\""),
            ("{\"patience\": 1}", "{\"patience\": 99}", "gives it patience 99, outside 1 to 60"),
            ("{\"patience\": 1}", "{\"hurry\": 1}", "which is no param of the brief"),
            ("\"initial\": 2", "\"initial\": 0", "is within them at first"),
            ("\"grew\"", "\"can\": [\"fly\"], \"grew\"", "no element is ever seen to `fly`"),
            ("\"why\": \"an element pours no water\"", "\"why\": \"\"", "why \"weeps real tears\" cannot be"),
            ("\"does\"", "\"do\"", "unknown field `do`"),
        ] {
            assert!(WILLOW.contains(from), "{from}");
            let said = read(&WILLOW.replace(from, to)).unwrap_err();
            assert!(said.contains(why), "{from} -> {to}: {said}");
        }
        assert!(Brief::of_answer("I will not.", "x").unwrap_err().contains("no ```json block"));
        assert!(read_as(WILLOW, Kind::Character).unwrap_err().contains("no params by name and no forms"));
    }

    #[test]
    fn what_it_is_made_from_shows_its_forms_for_it() {
        let whole = read(WILLOW).unwrap();
        // Its own test shows the willow; that it waits as a cutting is shown by its parent's.
        let own = Tests { cases: vec![whole.tests.cases[1].clone()], changed: vec![] };
        let brief = Brief { tests: own.clone(), ..whole.clone() };
        assert!(brief.check(Kind::Element, &own).unwrap_err().contains("no test comes to the form \"a cutting\""));
        assert_eq!(brief.check(Kind::Element, &whole.tests), Ok(()));
        // And a form of its parent's that it does not name is no slip.
        let quiet = Brief { forms: vec![whole.forms[1].clone()], ..whole.clone() };
        assert!(quiet.check(Kind::Element, &whole.tests).unwrap_err().contains("which is none of the brief's"));
        let quiet = Brief { tests: own, ..quiet };
        assert_eq!(quiet.check(Kind::Element, &whole.tests), Ok(()));
    }

    /// What the guides show is what is asked for: every example in them is one.
    #[test]
    fn the_guides_examples_are_briefs_and_tests() {
        let make = Path::new(env!("CARGO_MANIFEST_DIR"));
        for (guide, kind) in [("ELEMENT_GUIDE.md", Kind::Element), ("CHARACTER_GUIDE.md", Kind::Character)] {
            let text = std::fs::read_to_string(make.join(guide)).unwrap();
            let (mut briefs, mut tests) = (0, 0);
            for block in text.split("```json\n").skip(1).map(|b| b.split("```").next().unwrap()) {
                if block.contains("\"does\"") {
                    read_as(block, kind).unwrap_or_else(|e| panic!("{guide}: {e}\n{block}"));
                    briefs += 1;
                } else {
                    serde_json::from_str::<Tests>(block).map_err(|e| e.to_string()).and_then(|t| t.check(kind)).unwrap_or_else(|e| panic!("{guide}: {e}\n{block}"));
                    tests += 1;
                }
            }
            assert!(briefs == 1 && tests >= 1, "{guide}: {briefs} briefs, {tests} tests");
        }
    }

    #[test]
    fn a_module_is_held_to_the_names_and_ranges_of_its_brief() {
        let brief = read(WILLOW).unwrap();
        let param = |low, name: &str| plateau_engine::gallery::Param { name: name.into(), low, high: 60.0, initial: 2.0 };
        let is = |forms: &[&str], params| Observed { forms: forms.iter().map(|f| f.to_string()).collect(), params, ..Observed::default() };
        assert_eq!(brief.unkept(&is(&["a cutting", "a willow", "a stump"], vec![param(1.0, "patience"), param(0.0, "more")])), []);
        let said = brief.unkept(&is(&["a cutting"], vec![param(0.0, "patience")]));
        assert_eq!(said.len(), 2);
        assert!(said[0].1.contains("no form \"a willow\" (it has \"a cutting\")") && said[1].1.contains("from 0 to 60"), "{said:?}");
        assert!(brief.unkept(&is(&["a cutting", "a willow"], vec![]))[0].1.contains("no param \"patience\" (it has none)"));
    }
}

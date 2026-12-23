//! A thing asked for in words, agreed on, made, tested and mended (ISLAND_PLAN.md, I4), with a
//! script for the model: no test here asks one. What the script answers is the carried growing oak
//! and its like, whole or with something wrong in it, so that what is made can be told from what is
//! carried byte by byte.
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use plateau_engine::gallery::{Gallery, Kind};
use plateau_make::brief::Brief;
use plateau_make::workshop::{agree, begin, make};
use plateau_make::{Builder, Made, Scripted, Settings, gallery};

fn repo() -> &'static Path {
    static REPO: OnceLock<PathBuf> = OnceLock::new();
    REPO.get_or_init(|| Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().canonicalize().unwrap())
}

fn builder() -> &'static Builder {
    static BUILDER: OnceLock<Builder> = OnceLock::new();
    BUILDER.get_or_init(|| Builder::new(repo(), &repo().join("target/plateau-make-tests/workshop-sdk")).unwrap())
}

/// A root of the test's own, with open ground to try things on.
fn root(test: &str) -> PathBuf {
    let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("workshop").join(test);
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(root.join("areas/modules")).unwrap();
    std::fs::copy(repo().join("areas/modules/ground.wasm"), root.join("areas/modules/ground.wasm")).unwrap();
    root
}

fn read(path: &str) -> String {
    std::fs::read_to_string(repo().join(path)).unwrap()
}

fn rust(source: &str) -> String {
    format!("Here it is.\n\n```rust\n{source}```\n")
}

fn json(brief: &str) -> String {
    format!("What it will do:\n\n```json\n{brief}\n```\n")
}

const WORDS: &str = "a thirsty oak that grows from an acorn and comes again from its stump";

const OAK: &str = r#"{
    "does": "An acorn that becomes a sapling and then a grown oak while its foot is in water, and waits where it is dry. Sawn down, its stump sprouts again.",
    "forms": [
        {"name": "acorn", "when": "planted"},
        {"name": "sapling", "when": "a second in water"},
        {"name": "mature oak", "when": "another second in water"},
        {"name": "resprouted oak", "when": "sawn low, a second in water with nothing lying on the stump"}
    ],
    "cannot": [{"asked": "drinks the puddle dry", "why": "no element takes water away once it is placed", "instead": "it only needs it"}],
    "tests": {"cases": [
        {"name": "in dry ground it waits", "steps": [{"wait": 6}, {"expect": {"form": "acorn"}}]},
        {"name": "in a puddle it grows", "wet": true, "steps": [
            {"wait": 1.2}, {"expect": {"form": "sapling"}},
            {"wait": 1.2}, {"expect": {"form": "mature oak", "grew": [2, 4], "can": ["climb"]}}
        ]},
        {"name": "its stump sprouts and its trunk does not", "wet": true, "params": {"body revision": 2}, "steps": [
            {"cut": {"at": [0, 0.55, 0]}}, {"expect": {"piece": 1, "alive": false}},
            {"take": 1}, {"wait": 3}, {"expect": {"form": "resprouted oak"}}
        ]}
    ]}
}"#;

/// The oak that does not look whether it is wet.
fn heedless(oak: &str) -> String {
    let wrong = oak.replace("let wet = now.samples[0].value.ok_or(Failure::Unavailable)?;", "let wet = now.samples[0].value.is_some();");
    assert_ne!(wrong, oak);
    wrong
}

fn came(made: &Made) -> Vec<(&str, &str)> {
    made.rounds.iter().map(|r| (r.asked, r.came.as_str())).collect()
}

fn work(script: &mut Scripted, root: &Path, kind: Kind, dir: &Path) -> Made {
    make(script, builder(), root, kind, dir, None, Settings::default(), &mut |_| {}).unwrap()
}

/// A model asked for something that grows is shown how that is written: it can open no file.
#[test]
fn the_guide_shows_what_a_life_is_and_one_that_grows() {
    let guide = plateau_make::element_guide(repo()).unwrap();
    for said in ["pub trait Lifecycle {", "impl Lifecycle for Oak {", "record definition-input", "## The brief (`brief.json`)", "MatureSize"] {
        assert!(guide.contains(said), "{said}");
    }
}

#[test]
fn what_is_asked_for_is_agreed_on_then_made_and_mended_until_it_does_it() {
    let root = root("oak");
    let dir = begin(&root, Kind::Element, "thirsty-oak", None).unwrap();
    assert_eq!(dir, root.join("made/elements/thirsty-oak"));

    // A brief that could not be held to goes back with why; nothing is written of the oak yet.
    let mut script = Scripted::new([json(&OAK.replace("{\"form\": \"sapling\"}", "{\"form\": \"a sprig\"}")), json(OAK)]);
    let brief = agree(&mut script, &root, Kind::Element, &dir, WORDS, None, &mut |_| {}).unwrap();
    assert!(script.asked[0].0.contains(WORDS) && script.asked[0].0.contains("Do not write any Rust yet"), "{}", script.asked[0].0);
    assert!(script.asked[1].0.contains("expects the form \"a sprig\", which is none of the brief's"), "{}", script.asked[1].0);
    assert!(brief.lines().iter().any(|l| l.starts_with("CANNOT  drinks the puddle dry")));
    assert!(dir.join("brief.json").exists() && dir.join("tests.json").exists() && !dir.join("element.rs").exists());
    // Asked for again, it is not begun over.
    assert!(begin(&root, Kind::Element, "thirsty-oak", None).unwrap_err().contains("has a brief already"));

    // Changed by hand into what could not be held to, it is not gone on from, and no one is asked.
    let tests = std::fs::read_to_string(dir.join("tests.json")).unwrap();
    std::fs::write(dir.join("tests.json"), "{}").unwrap();
    let said = make(&mut Scripted::default(), builder(), &root, Kind::Element, &dir, None, Settings::default(), &mut |_| {}).unwrap_err();
    assert!(said.contains("brief.json: it has no tests"), "{said}");

    // Whoever asked changes it before it is made: it is to wait longer in the dry.
    let longer = tests.replace("6.0", "9.0");
    assert_ne!(longer, tests);
    std::fs::write(dir.join("tests.json"), longer).unwrap();

    let oak = read("elements/growing-oak/element.rs");
    let mut script = Scripted { cost: 0.25, ..Scripted::new([rust(&heedless(&oak)), rust("fn oak( {"), rust(&oak)]) };
    let made = work(&mut script, &root, Kind::Element, &dir);
    assert_eq!(came(&made), [("write", "breaks: the test \"in dry ground it waits\""), ("laws", "does not build"), ("compile", "keeps every law and 3 tests")]);
    assert_eq!((made.fixes, made.cost(), &made.last), (2, 0.75, &None));
    // The writer is told what is agreed, as it was changed, and, when it breaks, what was seen.
    let first = &script.asked[0].0;
    assert!(first.contains("None of it is yours to change") && first.contains("9.0") && first.contains("drinks the puddle dry"), "{first}");
    let broke = &script.asked[1].0;
    assert!(broke.contains("step 2: it is \"mature oak\", not \"acorn\"") && broke.contains("- step 1, 9 s pass: \"mature oak\", 3.000 m tall"), "{broke}");
    assert_eq!(std::fs::read(dir.join("element.wasm")).unwrap(), std::fs::read(repo().join("elements/modules/growing-oak.wasm")).unwrap());

    let log = std::fs::read_to_string(dir.join("log.md")).unwrap();
    assert!(log.starts_with(&format!("# {WORDS}\n\nKeeps everything it is held to, after 5 rounds, 0 s of the writer's, worth $0.75 at the API's prices (estimated, actual billing unknown).")), "{log}");
    let report = std::fs::read_to_string(dir.join("report.md")).unwrap();
    assert!(report.contains("### its stump sprouts and its trunk does not: kept") && report.contains("piece 1 without life") && !report.contains(WORDS), "{report}");
    // Left alone where it wants for nothing, it is told how far it may grow and what it came to.
    assert!(report.contains("## Left alone\n\n- 4 left alone in puddles for 10 min") && report.contains("each may grow to 3.7 m tall, 1.56 m out and 0.2 m deep, the size its author gave it") && report.contains("4 came to \"mature oak\", 3.00 m tall, at rest"), "{report}");

    let left = gallery::run(&root, &["leave".into(), dir.display().to_string(), "--minutes".into(), "1".into()]).unwrap();
    assert!(left.contains("4 left alone in puddles for 1 min") && left.contains("none of them goes on"), "{left}");

    // Published, it is what the next one who asks for as much is offered.
    let said = gallery::run(&root, &["publish".into(), dir.display().to_string()]).unwrap();
    assert!(said.starts_with("published thirsty-oak"), "{said}");
    let offer = gallery::offer(&root, "a thirsty oak", Kind::Element).unwrap();
    assert!(offer.contains("thirsty-oak"), "{offer}");
    assert!(begin(&root, Kind::Element, "thirsty-oak", None).unwrap_err().contains("is there already"));
}

#[test]
fn a_draft_that_never_keeps_its_brief_is_left_private_to_be_gone_on_with() {
    let root = root("never");
    let dir = begin(&root, Kind::Element, "oak", None).unwrap();
    agree(&mut Scripted::new([json(OAK)]), &root, Kind::Element, &dir, WORDS, None, &mut |_| {}).unwrap();
    let oak = read("elements/growing-oak/element.rs");
    let wrong = heedless(&oak);

    // Three answers go back, and no more.
    let mut script = Scripted::new(vec![rust(&wrong); 9]);
    let made = work(&mut script, &root, Kind::Element, &dir);
    assert_eq!((made.rounds.len(), made.fixes, made.kept.is_none(), script.asked.len()), (4, 3, true, 4));
    assert!(made.last.as_ref().unwrap().contains("in dry ground it waits"));
    assert_eq!(std::fs::read_to_string(dir.join("element.rs")).unwrap(), wrong);
    let log = std::fs::read_to_string(dir.join("log.md")).unwrap();
    assert!(log.contains("Does not keep everything it is held to, after 5 rounds") && log.contains("## What was last said of it") && log.contains("\"mature oak\", not \"acorn\""), "{log}");
    // It is nothing to place or publish.
    let refused = gallery::run(&root, &["publish".into(), dir.display().to_string()]).unwrap_err();
    assert!(refused.contains("no element.wasm") && !root.join("catalog").exists(), "{refused}");

    // Gone on with, the writer is shown the draft and what is wrong with it.
    let mut script = Scripted::new([rust(&oak)]);
    let made = work(&mut script, &root, Kind::Element, &dir);
    assert_eq!(came(&made), [("write", "keeps every law and 3 tests")]);
    assert!(script.asked[0].0.contains("## What there is of it") && script.asked[0].0.contains("value.is_some()") && script.asked[0].0.contains("\"mature oak\", not \"acorn\""));
    assert!(dir.join("element.wasm").exists() && dir.join("rounds/6.rs").exists());

    // Spoiled by hand and put right by hand, it is judged as it is, and no one is asked.
    std::fs::write(dir.join("element.rs"), &wrong).unwrap();
    assert!(make(&mut Scripted::default(), builder(), &root, Kind::Element, &dir, None, Settings::default(), &mut |_| {}).unwrap_err().contains("no more answers"));
    assert!(!dir.join("element.wasm").exists(), "a module that is no longer its source's is not left there");
    std::fs::write(dir.join("element.rs"), &oak).unwrap();
    let made = work(&mut Scripted::default(), &root, Kind::Element, &dir);
    assert!(made.rounds.is_empty() && made.kept.is_some() && dir.join("element.wasm").exists() && !dir.join("build").exists());

    // A brief that never comes is given up on too.
    let dir = begin(&root, Kind::Element, "nothing", None).unwrap();
    let mut script = Scripted::new(vec!["I would rather not."; 9]);
    let said = agree(&mut script, &root, Kind::Element, &dir, WORDS, None, &mut |_| {}).unwrap_err();
    assert!(said.contains("after 3 answers") && script.asked.len() == 3 && !dir.join("brief.json").exists(), "{said}");
}

#[test]
fn a_changed_rule_is_a_remix_held_to_what_its_parent_did() {
    let root = root("remix");
    for folder in ["elements/modules", "elements/tree"] {
        std::fs::create_dir_all(root.join(folder)).unwrap();
    }
    for file in ["elements/modules/tree.wasm", "elements/tree/element.rs", "elements/tree/tests.json"] {
        std::fs::copy(repo().join(file), root.join(file)).unwrap();
    }
    gallery::run(&root, &["import".into(), "elements/modules/tree.wasm".into()]).unwrap();
    let store = Gallery::at(&root);
    let tree = store.resolve("tree").unwrap();
    assert_eq!(tree.authored.tests.cases.len(), 2);

    let words = "the oak, putting out a bough over wet ground";
    let dir = begin(&root, Kind::Element, "bough", Some("tree")).unwrap();
    assert_eq!(std::fs::read_to_string(dir.join("element.rs")).unwrap(), read("elements/tree/element.rs"));
    let own = read("elements/spreading-oak/tests.json");
    let brief = |more: &str| {
        let forms = r#"[{"name": "an old oak", "when": "planted"}, {"name": "an oak with a new bough", "when": "some seconds over wet ground"}]"#;
        json(&format!("{{\"does\": \"The old oak, which puts out a bough over wet ground.\", \"forms\": {forms}, \"tests\": {}}}", own.replacen("\"cases\": [", &format!("\"cases\": [{more}"), 1)))
    };
    // It may not quietly do otherwise than the oak did.
    let quiet = r#"{"name": "it stands whole in wet ground", "scale": 0.5, "steps": [{"expect": {"can": ["solid"]}}]},"#;
    let mut script = Scripted::new([brief(quiet), brief("")]);
    agree(&mut script, &root, Kind::Element, &dir, words, None, &mut |_| {}).unwrap();
    assert!(script.asked[0].0.contains("It is made from tree") && script.asked[0].0.contains("a bite out of its trunk stays open"));
    assert!(script.asked[1].0.contains("is another here: say why in `changed`"), "{}", script.asked[1].0);

    let mut script = Scripted::new([rust(&read("elements/tree/element.rs")), rust(&read("elements/spreading-oak/element.rs"))]);
    let made = work(&mut script, &root, Kind::Element, &dir);
    let came = came(&made);
    assert!(came[0].1.starts_with("breaks: the brief's forms, the brief's forms, the test \"in dry ground it stays an old oak\""), "{came:?}");
    assert_eq!(came[1], ("laws", "keeps every law and 5 tests"), "its own three and the oak's two");
    assert!(script.asked[0].0.contains("Begin from this source, and change what the brief asks for and nothing else"));

    gallery::run(&root, &["publish".into(), dir.display().to_string()]).unwrap();
    let bough = store.resolve("bough").unwrap();
    assert_eq!((bough.lineage.parent.as_deref(), bough.authored.tests.cases.len()), (Some(tree.sha256.as_str()), 5));
    assert!(store.descendants(&tree.sha256).iter().any(|m| m.sha256 == bough.sha256));
    assert!(begin(&root, Kind::Element, "none", Some("nowhere")).unwrap_err().contains("nothing to make it from"));
    assert!(begin(&root, Kind::Element, "../none", Some("tree")).unwrap_err().contains("a name is letters"));

    // Made from one that no entry keeps, it keeps that one's own tests itself.
    std::fs::rename(&dir, root.join("made/elements/unpublished")).unwrap();
    let next = begin(&root, Kind::Element, "next", Some("unpublished")).unwrap();
    assert!(!next.join("brief.json").exists() && !next.join("element.wasm").exists());
    let changed = |why: &str| {
        let forms = r#"[{"name": "an old oak", "when": "planted"}, {"name": "an oak with a new bough", "when": "some seconds over wet ground"}]"#;
        let cases = r#"[{"name": "it is wood", "scale": 0.5, "steps": [{"expect": {"can": ["solid"]}}]}, {"name": "over wet ground it puts out a bough", "scale": 0.5, "wet": true, "steps": [{"wait": 9}, {"expect": {"form": "an oak with a new bough"}}]}]"#;
        json(&format!("{{\"does\": \"The same oak, slower.\", \"forms\": {forms}, \"tests\": {{\"cases\": {cases}, \"changed\": [{why}]}}}}"))
    };
    let why = r#"{"name": "over wet ground it puts out a bough", "why": "it takes its time now"}"#;
    let mut said = Vec::new();
    let mut script = Scripted::new([changed(""), changed(why)]);
    agree(&mut script, &root, Kind::Element, &next, "the same, slower", None, &mut |l| said.push(l.to_string())).unwrap();
    assert!(script.asked[0].0.contains("It is made from another element made here") && script.asked[0].0.contains("it grows on around a bite") && script.asked[0].0.contains("it stands whole in wet ground"));
    assert!(script.asked[1].0.contains("the test \"over wet ground it puts out a bough\" of another element made here is another here"), "{}", script.asked[1].0);
    assert!(said.iter().any(|l| l == "no longer held to \"over wet ground it puts out a bough\": it takes its time now"), "{said:?}");
    let kept = Brief::load(&next).unwrap().unwrap().tests;
    let mut names: Vec<&str> = kept.cases.iter().map(|c| c.name.as_str()).collect();
    names.sort();
    assert_eq!(names, ["a bite out of its trunk stays open", "in dry ground it stays an old oak", "it grows on around a bite", "it is wood", "it stands whole in wet ground", "over wet ground it puts out a bough"]);
    assert_eq!(kept.changed, [], "the reason was for a draft's test, which no entry asks after");
    // It is still the oak's descendant, and what was there of the draft keeps what it is held to now.
    let mut script = Scripted::new([rust(&read("elements/spreading-oak/element.rs"))]);
    assert_eq!(work(&mut script, &root, Kind::Element, &next).rounds[0].came, "keeps every law and 6 tests");
    assert_eq!(gallery::lineage_in(&root, &next).unwrap().parent, Some(tree.sha256));
}

#[test]
fn a_character_is_agreed_on_and_tried_as_an_element_is() {
    let root = root("character");
    let dir = begin(&root, Kind::Character, "climber", None).unwrap();
    let brief = |tall: &str| json(&format!(r#"{{"does": "Someone tiny who climbs.", "tests": {{"cases": [{{"name": "small, and quick on her feet", "steps": [{{"walk": 2}}, {{"expect": {{"tall": {tall}, "went": [0.02, 1], "can": ["climb"]}}}}]}}]}}}}"#));
    let agreed = agree(&mut Scripted::new([brief("[0.01, 0.03]")]), &root, Kind::Character, &dir, "a tiny climber", None, &mut |_| {}).unwrap();
    assert_eq!(Brief::load(&dir).unwrap(), Some(agreed));
    let good = rust(&read("characters/nimble-tiny/character.rs"));
    let mut script = Scripted::new([rust(&read("characters/strong-person/character.rs")), good.clone(), good]);
    let made = work(&mut script, &root, Kind::Character, &dir);
    assert_eq!(came(&made), [("write", "breaks: the test \"small, and quick on her feet\""), ("laws", "keeps every law and 1 test"), ("look", "keeps every law and 1 test")]);
    assert!(script.asked[2].1.as_ref().unwrap().join("look.png").exists());
    assert!(dir.join("character.wasm").exists() && dir.join("report.md").exists());
}

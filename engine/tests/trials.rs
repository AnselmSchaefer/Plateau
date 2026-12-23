//! I4: the tests an entry carries, run on open ground. The carried ones keep theirs; what a test
//! asks and is not so is told with the step it was asked at; and a test that asks nothing, too
//! much, or what a thing of its kind has not, is refused before it is run.
use std::path::{Path, PathBuf};

use plateau_engine::gallery::Kind;
use plateau_engine::revision::{GROUND, facts, try_tests};
use plateau_engine::trial::{Tests, Tried, run};

fn repo() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

fn module(path: &str) -> Vec<u8> {
    std::fs::read(repo().join(path)).unwrap()
}

/// How `steps` go for the carried `path`.
fn tried(path: &str, kind: Kind, case: &str) -> Result<Tried, String> {
    let tests: Tests = serde_json::from_str(&format!("{{\"cases\": [{case}]}}")).map_err(|e| e.to_string())?;
    let stem = Path::new(path).file_stem().unwrap().to_str().unwrap();
    Ok(run(&module(GROUND), &module(path), kind, stem, &tests)?.remove(0))
}

fn oak(steps: &str) -> Result<Tried, String> {
    tried("elements/modules/spreading-oak.wasm", Kind::Element, &format!("{{\"name\": \"it\", \"scale\": 0.5, \"wet\": true, \"steps\": [{steps}]}}"))
}

fn broke(t: Result<Tried, String>) -> String {
    t.unwrap().broke.expect("it is not so")
}

#[test]
fn everything_carried_keeps_the_tests_beside_its_source() {
    let mut run = 0;
    for (folder, kind) in [("elements", Kind::Element), ("characters", Kind::Character)] {
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(repo().join(folder)).unwrap().flatten().map(|e| e.path()).filter(|p| p.join("tests.json").is_file()).collect();
        dirs.sort();
        for dir in dirs {
            let name = dir.file_name().unwrap().to_str().unwrap();
            let text = std::fs::read_to_string(dir.join("tests.json")).unwrap();
            let tests: Tests = serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert_eq!(serde_json::from_str::<Tests>(&serde_json::to_string(&tests).unwrap()).unwrap(), tests, "kept as it is written");
            let bytes = module(&format!("{folder}/modules/{name}.wasm"));
            let tried = try_tests(repo(), &bytes, kind, name, &tests).unwrap();
            assert_eq!(tried.len(), tests.cases.len());
            assert!(tried.iter().all(|t| t.broke.is_none()), "{name}: {tried:?}");
            assert_eq!(try_tests(repo(), &bytes, kind, name, &tests).unwrap(), tried, "{name} comes to the same again");
            assert!(facts(&bytes, kind, name, &tests).unwrap().len() > tests.cases.len());
            run += tried.len();
        }
    }
    assert!(run >= 8, "only {run} tests");
}

#[test]
fn what_is_not_so_is_told_with_its_step() {
    assert_eq!(broke(oak("{\"wait\": 0.5}, {\"expect\": {\"form\": \"a pine\"}}")), "step 2: it is \"an old oak\", not \"a pine\"");
    assert_eq!(broke(oak("{\"expect\": {\"solid\": [[0, 1, 0], [3, 1, 3]]}}")), "step 1: [3.0, 1.0, 3.0] is open, not solid");
    assert_eq!(broke(oak("{\"expect\": {\"open\": [[0, 1, 0]]}}")), "step 1: [0.0, 1.0, 0.0] is solid, not open");
    assert!(broke(oak("{\"expect\": {\"tall\": [1, 2]}}")).starts_with("step 1: it is this tall (m): "));
    assert!(broke(oak("{\"expect\": {\"can\": [\"grows\", \"seat\"]}}")).starts_with("step 1: it has no `seat` (it has grows"));
    assert!(broke(oak("{\"carve\": {\"at\": [9, 1, 9], \"radius\": 0.1}}, {\"expect\": {\"form\": \"an old oak\"}}")).starts_with("step 1: there is nothing within 0.1 m"));
    // One that does not fit where it grows is told so, not left out.
    let whole = tried("elements/modules/spreading-oak.wasm", Kind::Element, "{\"name\": \"whole\", \"steps\": [{\"expect\": {\"form\": \"an old oak\"}}]}");
    assert!(broke(whole).contains("Its room here is 4 m"));
    let given = tried("elements/modules/tree.wasm", Kind::Element, "{\"name\": \"given\", \"params\": {\"speed\": 2}, \"steps\": [{\"expect\": {\"can\": [\"solid\"]}}]}");
    assert_eq!(broke(given), "it declares no parameter \"speed\"");
    let plain = |expect: &str| tried("characters/modules/plain-person.wasm", Kind::Character, &format!("{{\"name\": \"it\", \"steps\": [{{\"walk\": 1}}, {{\"expect\": {expect}}}]}}"));
    assert!(broke(plain("{\"went\": [5, 9]}")).starts_with("step 2: it went (m) "));
    assert!(broke(plain("{\"carries\": [1, 2]}")).starts_with("step 2: it carries (kg) 1400"));
    assert_eq!(plain("{\"tall\": [1.7, 1.7], \"went\": [1, 1.5]}").unwrap().broke, None);
}

#[test]
fn a_test_that_can_ask_nothing_is_not_run() {
    for (steps, why) in [
        ("", "1 to 32 steps"),
        ("{\"wait\": 1}", "it expects nothing"),
        ("{\"expect\": {}}", "it expects nothing"),
        ("{\"wait\": 601}, {\"expect\": {\"form\": \"an old oak\"}}", "0 to 600 s"),
        ("{\"wait\": 400}, {\"wait\": 400}, {\"expect\": {\"form\": \"an old oak\"}}", "it runs 800 s, at most 600"),
        ("{\"walk\": 1}, {\"expect\": {\"form\": \"an old oak\"}}", "an element does not walk"),
        ("{\"expect\": {\"went\": [0, 1]}}", "it expects what no element has"),
        ("{\"expect\": {\"tall\": [2, 1]}}", "it expects what no number can be"),
        ("{\"carve\": {\"at\": [0, 1, 0], \"radius\": 0}}, {\"expect\": {\"form\": \"an old oak\"}}", "it carves where it cannot"),
        ("{\"expect\": {\"colour\": \"red\"}}", "unknown field `colour`"),
        ("{\"burn\": 1}", "unknown variant `burn`"),
    ] {
        let said = oak(steps).unwrap_err();
        assert!(said.contains(why), "{steps}: {said}");
    }
    let twice: Tests = serde_json::from_str("{\"cases\": [{\"name\": \"a\", \"steps\": [{\"expect\": {\"can\": [\"solid\"]}}]}, {\"name\": \"a\", \"steps\": [{\"expect\": {\"can\": [\"solid\"]}}]}]}").unwrap();
    assert_eq!(twice.check(Kind::Element).unwrap_err(), "two tests are named \"a\"");
}

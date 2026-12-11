//! What the engine is, as one number: two worlds stay the same only if the same engine runs them, so a
//! server and a client built of different sources refuse each other at once, and say why, instead of
//! coming apart at some line an hour in.

use std::path::{Path, PathBuf};

fn main() {
    let mut files = vec![PathBuf::from("../engine/Cargo.toml"), PathBuf::from("src/talk.rs")];
    gather(Path::new("../engine/src"), &mut files);
    files.sort();
    // FNV-1a, over each file's name and text (its lines however they end).
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for file in &files {
        println!("cargo::rerun-if-changed={}", file.display());
        let text = std::fs::read(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let name = file.to_string_lossy().replace('\\', "/");
        for b in name.bytes().chain(text.into_iter().filter(|b| *b != b'\r')) {
            hash = (hash ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    println!("cargo::rerun-if-changed=../engine/src");
    println!("cargo::rustc-env=PLATEAU_ENGINE={hash:016x}");
}

fn gather(folder: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())).flatten() {
        let path = entry.path();
        if path.is_dir() {
            gather(&path, into);
        } else if path.extension().is_some_and(|e| e == "rs") {
            into.push(path);
        }
    }
}

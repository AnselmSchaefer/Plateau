use std::path::Path;

/// `elements/<name>.rs`'s text built as `elements/build.sh` does, for what no carried element does.
pub fn build_element(dir: &Path, name: &str, src: &str) {
    let modules = dir.join("elements/modules");
    std::fs::create_dir_all(&modules).unwrap();
    let (rs, rlib) = (dir.join(format!("{name}.rs")), dir.join("libplateau_sdk.rlib"));
    std::fs::write(&rs, src).unwrap();
    let fixed = ["--edition", "2024", "--target", "wasm32-unknown-unknown", "-O", "-C", "codegen-units=1", "-C", "panic=abort", "-C", "strip=debuginfo"];
    let rustc = |more: &[&str], from: &Path, to: &Path| {
        assert!(std::process::Command::new("rustc").args(fixed).args(more).arg(from).arg("-o").arg(to).status().unwrap().success());
    };
    rustc(&["--crate-type", "rlib", "--crate-name", "plateau_sdk"], &Path::new(env!("CARGO_MANIFEST_DIR")).join("../sdk/src/lib.rs"), &rlib);
    let sdk = format!("plateau_sdk={}", rlib.display());
    rustc(&["--crate-type", "cdylib", "--crate-name", "area", "-C", "link-arg=--max-memory=67108864", "--extern", &sdk], &rs, &modules.join(format!("{name}.wasm")));
}

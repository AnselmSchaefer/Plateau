//! `plateau-server`: one world, for everyone who comes to it.
//!
//! ```text
//! plateau-server <world.plateau | area.wasm> [options]
//!
//!   --listen <address>     where players come in (127.0.0.1:7528: this machine alone;
//!                          0.0.0.0:7528: everyone on the home network)
//!   --save <file>          where the world is kept (an area's own: target/saves/shared-<area>.plateau;
//!                          a world's: where it was read from); if it is there already, it is played on
//!   --password <word>      only who knows it may come in
//!   --public <name>        the areas no one owns are <name>'s from now on, and everyone may dig, build
//!                          and cut there (kept with the world). Without it they are wilderness as
//!                          soon as two are in: there one may place things, and take up one's own
//!   --mode <world|workshop>  how a new world is played
//!   --seed <number>        a new world's
//!   --landscape <file>     a new world's lies on this one, `--wild <module>` beyond its areas
//!   --most <number>        players at once (16)
//!   --root <folder>        where its modules lie (here)
//!   --log <file>           writes every change down
//! ```

use std::path::PathBuf;
use std::process::ExitCode;

use plateau_engine::edit::{SavedLandscape, SavedTile, WorldSave};
use plateau_engine::landscape::Landscape;
use plateau_engine::modules::{relative_to_root, sha256_hex};
use plateau_engine::physics::WorldMode;
use plateau_engine::rules::{AreaPolicy, RolePolicy};
use plateau_net::server::{Options, Server};

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("plateau-server: {why}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut what: Option<PathBuf> = None;
    let mut save_to: Option<PathBuf> = None;
    let (mut listen, mut password, mut log, mut public) = (None, None, None, None::<String>);
    let (mut mode, mut seed, mut most) = (None, 7u64, None);
    let (mut landscape, mut wild): (Option<PathBuf>, _) = (None, PathBuf::from("areas/modules/ground.wasm"));
    let mut root = PathBuf::from(".");
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        let mut needs = |what: &str| args.next().ok_or(format!("{arg} takes {what}"));
        match arg.as_str() {
            "--listen" => listen = Some(needs("an address, as 0.0.0.0:7528")?),
            "--save" => save_to = Some(needs("a file")?.into()),
            "--password" => password = Some(needs("a word")?),
            "--public" => public = Some(needs("a player's name")?),
            "--mode" => {
                let name = needs("`world` or `workshop`")?;
                mode = Some(WorldMode::from_name(&name).ok_or("--mode takes `world` or `workshop`")?);
            }
            "--seed" => seed = needs("a number")?.parse().map_err(|_| "--seed takes a number")?,
            "--most" => most = Some(needs("a number")?.parse().map_err(|_| "--most takes a number")?),
            "--landscape" => landscape = Some(needs("a .landscape file")?.into()),
            "--wild" => wild = needs("a module")?.into(),
            "--root" => root = needs("a folder")?.into(),
            "--log" => log = Some(needs("a file")?.into()),
            other if other.starts_with('-') => return Err(format!("there is no option {other} (they are at the top of net/src/bin/server.rs)")),
            _ => what = Some(arg.into()),
        }
    }
    let what = what.ok_or("which world? plateau-server <world.plateau | area.wasm> [--listen 0.0.0.0:7528]")?;
    let root = std::fs::canonicalize(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let is_save = what.extension().is_some_and(|e| e == "plateau");
    let save_to = save_to.unwrap_or_else(|| {
        if is_save {
            return what.clone();
        }
        let stem = what.file_stem().filter(|s| *s != "area").or_else(|| what.parent()?.file_name()).map_or("world".into(), |s| s.to_string_lossy().into_owned());
        root.join(format!("target/saves/shared-{stem}.plateau"))
    });
    let read = |path: &PathBuf| WorldSave::load(path).map_err(|e| format!("{}: {e:#}", path.display()));
    let mut save = if save_to.exists() {
        eprintln!("playing on from {}", save_to.display());
        read(&save_to)?
    } else if is_save {
        read(&what)?
    } else {
        let mut save = WorldSave::new("", seed, Vec::new());
        save.mode = WorldMode::World;
        save.tiles.push(SavedTile { at: [0, 0], module: relative_to_root(&what.to_string_lossy(), &root), seed });
        if let Some(path) = &landscape {
            let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
            let spec = Landscape::decode(&bytes).map_err(|e| format!("{}: {e:#}", path.display()))?.spec;
            let (path, wild) = (relative_to_root(&path.to_string_lossy(), &root), relative_to_root(&wild.to_string_lossy(), &root));
            save.landscape = Some(SavedLandscape { path, sha256: sha256_hex(&bytes), spec, wild });
        }
        save
    };
    let theirs = public.as_ref().map(|name| make_public(&mut save, name));
    let wild = save.tiles.iter().any(|t| save.rules.area_policy(t.at).is_none_or(|a| !a.is_claimed()));
    let mut options = Options::new(WorldSave { mode: mode.unwrap_or(save.mode), ..save }, root, save_to.clone());
    options.password = password;
    options.log = log;
    options.listen = listen.unwrap_or(options.listen);
    options.most_players = most.unwrap_or(options.most_players);
    let open = options.password.is_none();
    let server = Server::start(options)?;
    let alone = server.at.ip().is_loopback();
    eprintln!("the world is open at {}{}; it is kept at {}", server.at, if alone { " (this machine alone; --listen 0.0.0.0:7528 for the home network)" } else { "" }, save_to.display());
    if !alone && open {
        eprintln!("anyone who reaches this machine may come in (--password <word> to ask for one)");
    }
    if let (Some(name), Some(n)) = (&public, theirs) {
        eprintln!("{n} of its areas are {name}'s now: everyone may dig, build and cut there");
    }
    if wild {
        eprintln!("no one owns its areas: with two in it one may place things there, not dig (--public <name> opens them)");
    }
    eprintln!("join it: plateau-play --connect <this machine>:{} --player <name>", server.at.port());
    let stop = server.stopper();
    ctrlc::set_handler(stop).map_err(|e| e.to_string())?;
    server.wait()?;
    eprintln!("stopped; the world is kept");
    Ok(())
}

/// Every area no one owns made `name`'s, a public one: whoever comes may build there as its owner
/// may. How many there were.
fn make_public(save: &mut WorldSave, name: &str) -> usize {
    let mut made = 0;
    for at in save.tiles.iter().map(|t| t.at).collect::<Vec<_>>() {
        if save.rules.area_policy(at).is_some_and(AreaPolicy::is_claimed) {
            continue;
        }
        made += 1;
        let policy = save.rules.area_policy(at).cloned().unwrap_or_else(|| AreaPolicy::open(at));
        save.rules.set_area(AreaPolicy { owners: vec![name.to_string()], visitor_policy: RolePolicy::builder(), ..policy });
    }
    made
}

#[cfg(test)]
mod tests {
    use plateau_engine::rules::Action;

    use super::*;

    #[test]
    fn in_a_public_area_everyone_digs_and_on_unowned_land_no_two() {
        let mut save = WorldSave::new("", 7, Vec::new());
        save.tiles.push(SavedTile { at: [0, 0], module: "a.wasm".into(), seed: 7 });
        let dig = Action::Sculpt { lo: [30.0, 0.0, 30.0], hi: [31.0, 1.0, 31.0], player_size: 1.7, is_water: false };
        assert!(save.rules.check_in("bob", &dig, true).is_err());
        assert_eq!(make_public(&mut save, "ann"), 1);
        let back = WorldSave::from_text(&save.to_text()).expect("what it wrote");
        for who in ["ann", "bob"] {
            assert!(back.rules.check_in(who, &dig, true).is_ok(), "{who}");
        }
        assert_eq!(make_public(&mut save, "bob"), 0, "it stays ann's");
    }
}

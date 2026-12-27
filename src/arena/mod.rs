//! `ghosthand arena`: small games on a local page that time a hand on a mouse and keyboard, and keep the scores. A person, any agent or the built in
//! script (`--script`, the hands alone with nothing to think about) can play; the page keeps score, so nobody marks their own work.
mod browser;
mod player;
mod scores;
mod server;

use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

use crate::gate::{EXIT_FAILED, EXIT_USAGE};

const USAGE: &str = "usage: ghosthand arena [--game ID[,ID...]|all] [--seed N] [--level 1-3] [--by NAME] [--port N] [--no-open] [--script]";

#[derive(Debug, PartialEq)]
struct Options { games: String, seed: u32, level: u32, by: String, port: u16, open: bool, script: bool }

fn options(args: &[String]) -> Result<Options, String> {
    let mut o = Options { games: String::new(), seed: 1, level: 1, by: String::new(), port: 0, open: true, script: false };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--no-open" => { o.open = false; continue }
            "--script" => { o.script = true; continue }
            "--game" | "--seed" | "--level" | "--by" | "--port" => {}
            _ => return Err(USAGE.into()),
        }
        let v = it.next().ok_or_else(|| format!("{a} needs a value"))?;
        let bad = |what: &str| format!("{a} is {what}, not {v:?}");
        match a.as_str() {
            "--game" if !v.is_empty() && v.bytes().all(|b| b.is_ascii_lowercase() || b == b',') => o.games = v.clone(),
            "--game" => return Err(bad("the names of games, with commas between")),
            "--seed" => o.seed = v.parse().map_err(|_| bad("a whole number"))?,
            "--level" => o.level = v.parse().ok().filter(|n| (1..=3).contains(n)).ok_or_else(|| bad("1, 2 or 3"))?,
            "--port" => o.port = v.parse().map_err(|_| bad("a port number"))?,
            _ => o.by = v.clone(),
        }
    }
    if o.script {
        if o.games.is_empty() { o.games = "all".into(); }
        if o.by.is_empty() { o.by = format!("script {}", env!("CARGO_PKG_VERSION")); }
    }
    Ok(o)
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.,".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn address(o: &Options, port: u16) -> String {
    let mut url = format!("http://127.0.0.1:{port}/?seed={}&level={}", o.seed, o.level);
    if !o.by.is_empty() { url += &format!("&by={}", encode(&o.by)); }
    if !o.games.is_empty() { url += &format!("&play={}", o.games); }
    if o.script { url += "&script=1&limit=60"; }
    url
}

pub fn run(args: &[String]) -> i32 {
    let o = match options(args) { Ok(o) => o, Err(e) => { eprintln!("{e}"); return EXIT_USAGE } };
    let listener = match server::listen(o.port) { Ok(l) => l, Err(e) => { eprintln!("can't open port {}: {e}", o.port); return EXIT_FAILED } };
    let port = match listener.local_addr() { Ok(a) => a.port(), Err(e) => { eprintln!("{e}"); return EXIT_FAILED } };
    let arena = Arc::new(server::Arena { port, scores: scores::file(), script: o.script.then(Mutex::default) });
    let url = address(&o, port);
    println!("{url}");
    // a script gets a clean browser of its own if there is one
    let own = if o.open && o.script { browser::Window::open(&url).and_then(Result::ok) } else { None };
    if o.open && own.is_none() && Command::new("xdg-open").arg(&url).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map(|mut c| std::thread::spawn(move || c.wait())).is_err() {
        eprintln!("open that address in a browser");
    }
    if !o.script {
        println!("scores are kept in {}. Ctrl+C to stop.", arena.scores.display());
        server::serve(arena, listener);
        return 0;
    }
    let serving = arena.clone();
    std::thread::spawn(move || server::serve(serving, listener));
    let code = player::play(&arena);
    drop(own);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(words: &[&str]) -> Result<Options, String> { options(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>()) }

    #[test]
    fn options_are_checked() {
        assert_eq!(opts(&[]).unwrap(), Options { games: String::new(), seed: 1, level: 1, by: String::new(), port: 0, open: true, script: false });
        for bad in [&["--level", "4"][..], &["--seed", "x"], &["--game", "a&b"], &["--by"], &["click"]] { assert!(opts(bad).is_err(), "{bad:?}"); }
    }

    #[test]
    fn a_script_plays_everything_under_its_own_name() {
        let url = address(&opts(&["--script", "--seed", "9"]).unwrap(), 80);
        assert!(url.contains("play=all") && url.contains("script=1") && url.contains("seed=9") && url.contains("by=script%20"), "{url}");
        assert!(address(&opts(&["--by", "a&b=c"]).unwrap(), 80).ends_with("&by=a%26b%3Dc"));
    }
}

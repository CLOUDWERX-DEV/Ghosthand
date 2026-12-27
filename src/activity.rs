//! What agents did with the mouse and keyboard, for you to read back: who, why, when and which actions. Typed text is never kept, only how long it was.
//!
//! One JSON object a line in `~/.local/state/ghosthand/activity.jsonl`, readable by you alone. `"activity": false` in the config keeps nothing.
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;

use serde_json::{json, Value};

use crate::gate::{EXIT_DENIED, EXIT_FAILED, EXIT_REVOKED, EXIT_USAGE};
use crate::paths;
use crate::util::now;

/// Past this size the oldest entries go, down to `KEEP`.
const MOST_BYTES: u64 = 400_000;
const KEEP: usize = 500;
/// Actions kept of one run.
const ACTIONS: usize = 60;

const HELP: &str = "ghosthand activity [N]          the last N things agents did (20)
ghosthand activity --json [N]   the same as JSON lines
ghosthand activity clear        forget all of it";

pub struct Entry<'a> { pub who: &'a str, pub why: &'a str, pub scope: &'a str, pub actions: &'a [String], pub begun: f64, pub code: i32 }

/// A key that writes a character: letters pressed one by one are typed text too.
fn writes(combo: &str) -> bool {
    let mut parts = combo.split('+').rev();
    parts.next().is_some_and(|k| k.chars().count() == 1) && parts.all(|m| m.eq_ignore_ascii_case("shift"))
}

/// The action without anything that was typed.
pub fn masked(action: &str) -> String {
    let action = action.trim();
    let (verb, rest) = action.split_once(char::is_whitespace).unwrap_or((action, ""));
    match verb {
        "type" | "paste" => format!("{verb} ({} characters)", rest.chars().count()),
        "key" | "keydown" | "keyup" => {
            let keys: Vec<&str> = rest.split_whitespace().map(|k| if writes(k) { "(a character)" } else { k }).collect();
            format!("{verb} {}", keys.join(" "))
        }
        _ => action.to_string(),
    }
}

fn outcome(code: i32) -> &'static str {
    match code { 0 => "done", EXIT_REVOKED => "taken back", EXIT_DENIED => "not allowed", EXIT_USAGE => "not understood", EXIT_FAILED => "failed", _ => "nobody to ask" }
}

fn line(e: &Entry, at: f64) -> Value {
    json!({
        "t": (e.begun * 1000.0).round() / 1000.0, "ms": ((at - e.begun) * 1000.0).round(), "who": e.who, "why": e.why, "scope": e.scope,
        "result": outcome(e.code), "count": e.actions.len(), "actions": e.actions.iter().take(ACTIONS).map(|a| masked(a)).collect::<Vec<_>>(),
    })
}

fn write(path: &std::path::Path, entry: &Value) -> std::io::Result<()> {
    if let Some(dir) = path.parent() { std::fs::create_dir_all(dir)?; }
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MOST_BYTES) {
        let old = std::fs::read_to_string(path)?;
        let lines: Vec<&str> = old.lines().collect();
        let fresh = path.with_extension(format!("{}.new", std::process::id()));
        let mut f = std::fs::OpenOptions::new().create(true).truncate(true).write(true).mode(0o600).open(&fresh)?;
        f.write_all((lines[lines.len().saturating_sub(KEEP)..].join("\n") + "\n").as_bytes())?;
        std::fs::rename(&fresh, path)?;
    }
    // one write, so two programs at once don't end up in each other's line
    std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path)?.write_all(format!("{entry}\n").as_bytes())
}

/// Note it down. It never stands in the way of the work: when it can't be written, nothing happens.
pub fn note(e: &Entry) { let _ = write(&paths::activity_file(), &line(e, now())); }

fn clock(t: f64) -> String {
    let (at, mut out) = (t as libc::time_t, unsafe { std::mem::zeroed::<libc::tm>() });
    unsafe { libc::localtime_r(&at, &mut out) };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", out.tm_year + 1900, out.tm_mon + 1, out.tm_mday, out.tm_hour, out.tm_min)
}

pub fn run(args: &[String]) -> i32 {
    let (json, rest) = match args { [first, rest @ ..] if first == "--json" => (true, rest), all => (false, all) };
    let count = match rest {
        [] => 20,
        [word] if word == "clear" && !json => {
            return match std::fs::remove_file(paths::activity_file()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => { eprintln!("couldn't clear it: {e}"); EXIT_FAILED }
                _ => { println!("cleared"); 0 }
            };
        }
        [n] => match n.parse::<usize>() { Ok(n) if n > 0 => n, _ => { eprintln!("{HELP}"); return EXIT_USAGE } },
        _ => { eprintln!("{HELP}"); return EXIT_USAGE }
    };
    let text = std::fs::read_to_string(paths::activity_file()).unwrap_or_default();
    let entries: Vec<Value> = text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    for e in &entries[entries.len().saturating_sub(count)..] {
        if json { println!("{e}"); continue }
        let word = |k: &str| e[k].as_str().unwrap_or("").to_string();
        let actions: Vec<&str> = e["actions"].as_array().map(|a| a.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
        println!("{}  {}  {}  {:.1} s  {}\n    {}", clock(e["t"].as_f64().unwrap_or(0.0)), word("who"), word("result"), e["ms"].as_f64().unwrap_or(0.0) / 1000.0, word("why"), actions.join(", "));
    }
    if entries.is_empty() && !json { println!("nothing yet"); }
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_typed_is_kept() {
        assert_eq!(masked("type hunter2 é"), "type (9 characters)");
        assert_eq!(masked("paste secret"), "paste (6 characters)");
        assert_eq!(masked("key h shift+U n Return"), "key (a character) (a character) (a character) Return");
        assert_eq!(masked("key ctrl+s F5 super+shift+a"), "key ctrl+s F5 super+shift+a");
        assert_eq!(masked("click 10 20"), "click 10 20");
        assert_eq!(masked("click"), "click");
    }

    #[test]
    fn the_file_is_private_and_stops_growing() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("gh-activity-{}", std::process::id())).join("activity.jsonl");
        let actions = ["type hello".to_string(), "click 1 2".into()];
        let entry = line(&Entry { who: "Claude", why: "a test", scope: "mouse and keyboard", actions: &actions, begun: 10.0, code: 3 }, 11.5);
        assert_eq!((entry["ms"].as_f64(), entry["result"].as_str(), entry["count"].as_u64()), (Some(1500.0), Some("taken back"), Some(2)));
        for _ in 0..2 { write(&path, &entry).unwrap(); }
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 2);
        std::fs::write(&path, format!("{entry}\n").repeat(3000)).unwrap();
        write(&path, &entry).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), KEEP + 1);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }
}

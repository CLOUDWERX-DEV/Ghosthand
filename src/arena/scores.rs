//! Arena results: one JSON object a line in `$XDG_DATA_HOME/ghosthand/arena.jsonl`.
use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub fn file() -> PathBuf {
    let data = std::env::var("XDG_DATA_HOME").ok().filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| crate::paths::home().join(".local/share"));
    data.join("ghosthand").join("arena.jsonl")
}

fn number(v: &Value, key: &str) -> Result<f64, String> {
    v[key].as_f64().filter(|n| n.is_finite() && *n >= 0.0).ok_or_else(|| format!("{key} needs to be a number, 0 or more"))
}

/// Check what a page sent and keep only the fields a result has.
pub fn clean(v: &Value, version: &str, at: f64) -> Result<Value, String> {
    let game = v["game"].as_str().filter(|g| !g.is_empty() && g.len() <= 40 && g.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())).ok_or("a result needs the game it is for")?;
    let ok = v["ok"].as_bool().ok_or("ok needs to be true or false")?;
    let by: String = v["by"].as_str().unwrap_or("").chars().filter(|c| !c.is_control()).take(60).collect();
    Ok(json!({"game": game, "seed": number(v, "seed")?, "level": number(v, "level")?, "by": if by.trim().is_empty() { "someone" } else { by.trim() }, "ok": ok,
        "ms": number(v, "ms")?, "actions": number(v, "actions")?, "hits": number(v, "hits")?, "wrong": number(v, "wrong")?, "version": version, "at": at}))
}

pub fn add(path: &Path, result: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| e.to_string())?;
    f.write_all(format!("{result}\n").as_bytes()).map_err(|e| e.to_string())
}

/// The newest `limit` results, newest first. A line that can't be read is skipped.
pub fn list(path: &Path, limit: usize) -> Vec<Value> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    text.lines().rev().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["game"].is_string()).take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn good() -> Value { json!({"game": "click", "seed": 7, "level": 1, "by": "me", "ok": true, "ms": 1200.5, "actions": 10, "hits": 10, "wrong": 0, "junk": "x"}) }

    #[test]
    fn a_result_keeps_its_fields_and_nothing_else() {
        let r = clean(&good(), "1.0.0", 5.0).unwrap();
        assert_eq!((r["game"].as_str(), r["version"].as_str(), r["at"].as_f64()), (Some("click"), Some("1.0.0"), Some(5.0)));
        assert!(r["junk"].is_null());
    }

    #[test]
    fn a_result_without_a_game_or_with_odd_numbers_is_refused() {
        for (key, value) in [("game", Value::Null), ("game", json!("../etc")), ("ok", json!("yes")), ("ms", json!(-1)), ("hits", json!("many"))] {
            let mut v = good();
            v[key] = value;
            assert!(clean(&v, "1", 0.0).is_err(), "{key}");
        }
    }

    #[test]
    fn results_come_back_newest_first_and_a_broken_line_is_skipped() {
        let path = crate::paths::use_temp_runtime_dir().join("deep").join("arena.jsonl");
        assert!(list(&path, 10).is_empty());
        for ms in [1.0, 2.0] { add(&path, &json!({"game": "click", "ms": ms})).unwrap(); }
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{half\n[]\n").unwrap();
        add(&path, &json!({"game": "tiny", "ms": 3.0})).unwrap();
        let back: Vec<f64> = list(&path, 10).iter().map(|v| v["ms"].as_f64().unwrap()).collect();
        assert_eq!(back, [3.0, 2.0, 1.0]);
        assert_eq!(list(&path, 1).len(), 1);
    }
}

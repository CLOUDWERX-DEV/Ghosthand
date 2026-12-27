//! The script player: the page says what the next right action is and the hands do it, through the same gate as everyone else. There's nothing to
//! look for or decide, so what's left is how fast and how accurate the hands are.
use std::time::{Duration, Instant};

use serde_json::Value;

use super::server::Arena;
use crate::gate::EXIT_FAILED;
use crate::geometry::{output_info, Info};
use crate::session::SessionRequest;

const WHO: &str = "Arena script";

/// A target box in page pixels to the middle of it in screenshot pixels.
fn middle(v: &Value, ratio: f64) -> Option<(f64, f64)> {
    let n: Vec<f64> = v.as_array()?.iter().filter_map(Value::as_f64).collect();
    (n.len() == 4).then(|| (((n[0] + n[2] / 2.0) * ratio).round(), ((n[1] + n[3] / 2.0) * ratio).round()))
}

/// Does the page fill the output? Only then are page pixels and screen pixels the same thing but for the scale.
fn fills(page: &Value, info: &Info) -> bool {
    let (Some(w), Some(h), Some(r)) = (page["width"].as_f64(), page["height"].as_f64(), page["ratio"].as_f64()) else { return false };
    (w * r - info.width as f64).abs() <= 3.0 && (h * r - info.height as f64).abs() <= 3.0
}

/// The actions for one target, in the words any client uses.
fn actions(t: &Value, ratio: f64) -> Option<Vec<String>> {
    let at = |key: &str| middle(&t[key], ratio);
    let text = || t["text"].as_str().map(|s| s.replace('\\', "\\\\").replace('\n', "\\n"));
    Some(match t["do"].as_str()? {
        "click" => { let (x, y) = at("box")?; vec![format!("click {x} {y}")] }
        "rclick" => { let (x, y) = at("box")?; vec![format!("rclick {x} {y}")] }
        "hover" => { let (x, y) = at("box")?; vec![format!("move {x} {y}")] }
        "drag" => { let ((x, y), (a, b)) = (at("box")?, at("to")?); vec![format!("drag {x} {y} {a} {b}")] }
        "scroll" => {
            let ((x, y), by) = (at("box")?, t["by"].as_f64()?);
            let notches = (by / 120.0).round().clamp(-30.0, 30.0);
            vec![format!("scroll {} {x} {y}", if notches == 0.0 { by.signum() } else { notches })]
        }
        "path" => {
            let mut points = t["points"].as_array()?.iter().filter_map(|p| Some(((p[0].as_f64()? * ratio).round(), (p[1].as_f64()? * ratio).round())));
            let (x, y) = points.next()?;
            let mut out = vec![format!("move {x} {y}"), "down".into()];
            out.extend(points.map(|(x, y)| format!("move {x} {y}")));
            out.push("up".into());
            out
        }
        "type" => vec![format!("type {}", text()?)],
        "key" => vec![format!("key {}", t["text"].as_str()?)],
        _ => return None,
    })
}

/// A page that hasn't said anything for this long may not be in front any more.
const FRESH: Duration = Duration::from_millis(700);

struct Seen { state: Value, turn: u64, fresh: bool }

fn look(arena: &Arena) -> Option<Seen> {
    let s = arena.script.as_ref()?.lock().ok()?;
    Some(Seen { state: s.state.clone(), turn: s.turn, fresh: s.at.is_some_and(|t| t.elapsed() < FRESH) })
}

fn act(list: &[String]) -> Result<(), i32> {
    let out = crate::app::run_actions(WHO, "Playing the arena", 0, list);
    if out.code == 0 { return Ok(()) }
    eprintln!("{}", out.message);
    Err(out.code)
}

pub fn play(arena: &Arena) -> i32 {
    let info = match output_info(crate::config::Config::load().output().as_deref()) { Ok(i) => i, Err(e) => { eprintln!("couldn't read the screen: {e}"); return EXIT_FAILED } };
    let ask = SessionRequest { who: WHO.into(), reason: "Playing the arena's games to time the mouse and keyboard. It only clicks and types on its own page.".into(), scope: "mouse and keyboard".into(), seconds: 1800.0, idle: 180.0, countdown: 30 };
    let had = crate::sessions::current().is_some_and(|s| s.covers(&ask.scope));
    let asked = crate::app::start_session(&ask);
    if asked.code != 0 {
        eprintln!("{}", asked.message);
        return asked.code;
    }
    let code = games(arena, &info).err().unwrap_or(0);
    if !had { crate::sessions::end(); }
    let results = arena.script.as_ref().and_then(|s| s.lock().ok()).map(|s| s.results.clone()).unwrap_or_default();
    println!("{:<12} {:>9} {:>6} {:>6}  finished", "game", "ms/action", "right", "wrong");
    for r in &results {
        let n = |k: &str| r[k].as_f64().unwrap_or(0.0);
        println!("{:<12} {:>9.0} {:>6} {:>6}  {}", r["game"].as_str().unwrap_or(""), n("ms") / n("actions").max(1.0), n("hits"), n("wrong"), if r["ok"] == true { "yes" } else { "no" });
    }
    code
}

fn games(arena: &Arena, info: &Info) -> Result<(), i32> {
    let (start, mut pressed, mut last) = (Instant::now(), false, 0u64);
    let mut idle = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(4));
        let Some(seen) = look(arena) else { return Err(EXIT_FAILED) };
        let (s, page) = (&seen.state, &seen.state["page"]);
        if s["finished"] == true { return Ok(()) }
        if s.is_null() || s["waiting"] == true {
            if start.elapsed() > Duration::from_secs(60) {
                eprintln!("the page never filled the screen, so nothing was clicked. Put the browser window in front, press F11, and try again.");
                return Err(EXIT_FAILED);
            }
            if seen.fresh && page["focus"] == true && !fills(page, info) && !pressed && start.elapsed() > Duration::from_secs(3) {
                pressed = true;
                act(&["key F11".into()])?;
            }
            idle = Instant::now();
            continue;
        }
        if s["gone"] == true {
            eprintln!("another window or tab came in front of the page, so the script stopped.");
            return Err(EXIT_FAILED);
        }
        // between two games the page is quiet for a moment. Nothing is pressed until it speaks again.
        if !seen.fresh {
            if idle.elapsed() > Duration::from_secs(5) { eprintln!("the page went quiet, so the script stopped."); return Err(EXIT_FAILED) }
            continue;
        }
        if seen.turn == last {
            if idle.elapsed() > Duration::from_secs(75) { eprintln!("the page doesn't get any further"); return Err(EXIT_FAILED) }
            // it said nothing new after the last action: that one may have missed, so do it again
            if idle.elapsed() < Duration::from_millis(1500) { continue }
        }
        if !fills(page, info) || page["focus"] != true {
            eprintln!("the page lost the screen or the keyboard, so the script stopped before clicking something else.");
            return Err(EXIT_FAILED);
        }
        let ratio = page["ratio"].as_f64().unwrap_or(1.0);
        let Some(list) = s["targets"].get(0).and_then(|t| actions(t, ratio)) else { if seen.turn != last { last = seen.turn; idle = Instant::now(); } continue };
        act(&list)?;
        // wait for the page to notice, so the same target isn't hit twice
        let (before, hits) = (seen.state.clone(), Instant::now());
        while hits.elapsed() < Duration::from_millis(400) && look(arena).is_some_and(|n| n.state == before) {
            std::thread::sleep(Duration::from_millis(2));
        }
        last = seen.turn;
        idle = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn page_pixels_become_screen_pixels() {
        assert_eq!(actions(&json!({"do": "click", "box": [100, 200, 40, 20]}), 1.25).unwrap(), ["click 150 263"]);
        assert_eq!(actions(&json!({"do": "drag", "box": [0, 0, 10, 10], "to": [100, 100, 10, 10]}), 2.0).unwrap(), ["drag 10 10 210 210"]);
        assert_eq!(actions(&json!({"do": "path", "points": [[1, 2], [3, 4]]}), 1.0).unwrap(), ["move 1 2", "down", "move 3 4", "up"]);
    }

    #[test]
    fn text_goes_through_the_action_language_unchanged() {
        assert_eq!(actions(&json!({"do": "type", "text": "a\\b\n"}), 1.0).unwrap(), ["type a\\\\b\\n"]);
        assert_eq!(actions(&json!({"do": "scroll", "box": [0, 0, 2, 2], "by": 30}), 1.0).unwrap(), ["scroll 1 1 1"]);
        assert!(actions(&json!({"do": "format", "text": "/"}), 1.0).is_none() && actions(&json!({"do": "click"}), 1.0).is_none());
    }

    #[test]
    fn a_window_that_does_not_fill_the_screen_is_noticed() {
        let info = Info { name: "X".into(), width: 2560, height: 1600, scale: 1.25 };
        assert!(fills(&json!({"width": 2048, "height": 1280, "ratio": 1.25}), &info));
        assert!(!fills(&json!({"width": 2048, "height": 1200, "ratio": 1.25}), &info));
        assert!(!fills(&Value::Null, &info));
    }
}

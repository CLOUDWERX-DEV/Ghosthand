//! Live mode: `ghosthand live "open the printer page"`. A model on your own computer looks at the screen, says what to do in short commands, and
//! each one runs as soon as its line is complete. Then the screen settles and it looks again, always at the newest picture.
//!
//! It goes through the same gate as everything else: one card for the whole task, the pill while it runs, the panic key stops it.
mod cli;
mod command;
mod http;
mod model;

use std::time::Instant;

pub use cli::main;
use command::{Command, Keys, View};

use crate::gate::{EXIT_FAILED, EXIT_REVOKED};
use crate::image::{Image, Region};
use crate::session::Outcome;

/// Commands taken from one answer at most: what comes after was decided on a picture that is getting old.
const PER_LOOK: usize = 5;
/// The same command this often in a row means it's going round in circles.
const SAME: usize = 3;
/// How much of the target may look different from what the model saw before a click is held back, and how far around it that's checked.
const MOVED: f64 = 0.5;
const AROUND: i64 = 14;
/// A shortcut opened something when at least this much of the screen looks different. A launcher or a window is; a chat that prints a few lines is less.
const OPENED: f64 = 0.12;
/// After it was allowed to think, this many looks without.
const REST: usize = 6;
/// A note is no longer than about this.
const NOTE: usize = 600;
/// And a click did something when this much of it does.
const CHANGED: f64 = 0.001;

pub struct Limits { pub steps: usize, pub seconds: f64, pub careful: bool, pub avoid: Vec<String> }

/// One question to the model: the words that go with the picture.
/// `think`: let it reason before it answers, which takes seconds instead of a fraction of one.
pub struct Ask { pub text: String, pub think: bool }

/// What live mode needs from the machine, so tests can play all the parts.
pub trait World {
    fn look(&mut self) -> Result<Image, String>;
    /// Wait until the screen stops moving. An error means it was taken back.
    fn settle(&mut self) -> Result<(), String>;
    fn ask(&mut self, picture: &Image, ask: &Ask, each: &mut dyn FnMut(&mut Self, &str) -> Result<bool, String>) -> Result<(), String>;
    fn act(&mut self, actions: &[String]) -> Outcome;
    /// The app that has the focus.
    fn app(&mut self) -> String;
    /// Is it still allowed to go on? An error says why not.
    fn allowed(&mut self) -> Result<(), String>;
    fn say(&mut self, line: &str);
    /// The width of the picture the model gets, and whether it counts in that picture's pixels.
    fn picture(&self) -> (u32, bool);
}

/// Going round in circles: the same command came back this often among the last few.
fn circling(history: &[String]) -> bool {
    const LAST: usize = 9;
    let did: Vec<&String> = history.iter().rev().filter(|h| !h.starts_with("note ") && !h.starts_with("scroll") && !h.starts_with("key")).take(LAST).collect();
    did.first().is_some_and(|last| did.iter().filter(|h| h == &last).count() >= SAME)
}

/// What one answer led to.
enum After { Look, Think, Zoom(Region), Done(String), End(i32, String) }

/// The part of the screen to show for `zoom`: two fifths of it, around that place.
fn part(full: Region, (x, y): (f64, f64)) -> Region {
    let (w, h) = (full[2] * 2 / 5, full[3] * 2 / 5);
    [(x as i64 - w / 2).clamp(0, full[2] - w), (y as i64 - h / 2).clamp(0, full[3] - h), w, h]
}

/// Does the place look different now from the picture the model decided on?
fn moved(then: &Image, now: &Image, (x, y): (f64, f64)) -> bool {
    let around = [x as i64 - AROUND, y as i64 - AROUND, AROUND * 2, AROUND * 2];
    let (Ok(a), Ok(b)) = (then.crop(around), now.crop(around)) else { return true };
    if a.rgb.len() != b.rgb.len() { return true }
    let differ = a.rgb.chunks_exact(3).zip(b.rgb.chunks_exact(3)).filter(|(p, q)| p.iter().zip(*q).any(|(m, n)| m.abs_diff(*n) > 32)).count();
    differ as f64 > MOVED * (a.rgb.len() / 3) as f64
}

/// Does more than this share of the screen look different?
fn changed(before: &Image, now: &Image, share: f64) -> bool {
    if before.rgb.len() != now.rgb.len() { return true }
    let differ = before.rgb.chunks_exact(3).zip(now.rgb.chunks_exact(3)).filter(|(p, q)| p.iter().zip(*q).any(|(m, n)| m.abs_diff(*n) > 24)).count();
    differ as f64 > share * (now.rgb.len() / 3) as f64
}

pub fn run<W: World>(task: &str, limits: &Limits, w: &mut W) -> Outcome {
    let begun = Instant::now();
    // Thinking takes seconds, so only when it asks for it or gets nowhere, and not again right after.
    let (mut think, mut thought) = (false, None::<usize>);
    let (mut history, mut zoom, mut claimed) = (Vec::<String>::new(), None::<Region>, None::<String>);
    // Is the keyboard where the model wants it? Not until it clicked something, or a desktop shortcut opened something: before that, whatever
    // happens to be in front (a chat, a terminal) would get the text, and Return would send it.
    let (mut aimed, mut pressed) = (false, None::<Image>);
    // The last click aimed on the whole screen, and what the screen looked like then.
    let (mut clicked, mut misses) = (None::<(String, Image)>, 0usize);
    let end = |w: &mut W, code: i32, text: String, steps: usize| {
        w.say(&format!("{} after {steps} steps and {:.1} s: {text}", if code == 0 { "done" } else { "stopped" }, begun.elapsed().as_secs_f64()));
        Outcome { code, message: if code == 0 { String::new() } else { text }, ..Default::default() }
    };
    for step in 0..limits.steps {
        if let Err(e) = w.allowed() { return end(w, EXIT_REVOKED, e, step) }
        if begun.elapsed().as_secs_f64() > limits.seconds { return end(w, EXIT_FAILED, "out of time".into(), step) }
        let app = w.app();
        if limits.avoid.iter().any(|a| !a.is_empty() && app.to_lowercase().contains(&a.to_lowercase())) {
            return end(w, EXIT_FAILED, format!("{app} is in front, and live mode doesn't look at that"), step);
        }
        let started = Instant::now();
        let screen = match w.look() { Ok(s) => s, Err(e) => return end(w, EXIT_FAILED, format!("couldn't look at the screen: {e}"), step) };
        if let Some(before) = pressed.take() {
            aimed = changed(&before, &screen, OPENED);
            if !aimed { history.push("(that shortcut opened nothing)".into()); }
        }
        let full = [0, 0, i64::from(screen.width), i64::from(screen.height)];
        let region = zoom.take().unwrap_or(full);
        let (width, pixels) = w.picture();
        let shown = match screen.crop(region) { Ok(p) => p.shrink(width), Err(e) => return end(w, EXIT_FAILED, e, step) };
        let view = View { region, across: if pixels { shown.width.into() } else { 1000.0 }, down: if pixels { shown.height.into() } else { 1000.0 } };
        let ask = Ask { text: question(task, &history, region != full, claimed.as_deref()), think: std::mem::take(&mut think) };
        let (mut after, mut count, mut odd) = (After::Look, 0usize, None::<String>);
        let mut noted = false;
        let answer = w.ask(&shown, &ask, &mut |w, line| {
            let Some(parsed) = command::parse(line, &view) else { return Ok(true) };
            count += 1;
            let command = match parsed {
                Ok(c) => c,
                // a note that went on over several lines, like a board drawn out
                Err(_) if noted && count == 1 => {
                    count = 0;
                    if let Some(n) = history.last_mut().filter(|n| n.len() < NOTE) { *n += " / "; *n += line.trim(); }
                    return Ok(true);
                }
                Err(e) => { odd = Some(e); return Ok(false) }
            };
            let took = started.elapsed().as_secs_f64();
            w.say(&format!("{took:5.2}s  {}", line.trim()));
            match command {
                Command::Note(t) => { history.push(format!("note {t}")); (noted, count) = (true, count - 1); return Ok(true) }
                Command::Think => { after = After::Think; return Ok(false) }
                Command::Wait => { history.push("wait".into()); return Ok(false) }
                Command::Zoom(x, y) => { after = After::Zoom(part(full, (x, y))); history.push("zoom".into()); return Ok(false) }
                Command::Done(t) => { after = After::Done(t); return Ok(false) }
                Command::Stuck(t) => { after = After::End(EXIT_FAILED, format!("the model is stuck: {t}")); return Ok(false) }
                Command::Do { actions, name, at } => {
                    if limits.careful && command::risky(&name) {
                        after = After::End(EXIT_FAILED, format!("the next step is '{name}': that one is yours"));
                        return Ok(false);
                    }
                    let to = actions.first().map_or(Keys::None, |a| command::keys(a));
                    if to == Keys::Window && !aimed {
                        history.push(format!("{} (not done: click the field or window it's for first)", line.trim()));
                        return Ok(false);
                    }
                    // only the first one: what the model decided on is still what it saw. Later lines expect the earlier ones to change things.
                    if let (1, Some(p)) = (count, at) {
                        if moved(&screen, &w.look()?, p) { history.push(format!("{} (held back: it moved before you could)", line.trim())); return Ok(false) }
                    }
                    // the same click again, and the last one changed nothing: it's probably beside the target. Let it aim again, closer.
                    if let (true, Some(p), Some((same, before))) = (region == full, at, &clicked) {
                        if same == line.trim() && !changed(before, &screen, CHANGED) {
                            misses += 1;
                            after = if misses >= SAME { After::End(EXIT_FAILED, format!("'{}' does nothing, {SAME} times in a row", line.trim())) } else { After::Zoom(part(full, p)) };
                            history.push(format!("{} (not done again: it changed nothing. Look closer and aim again)", line.trim()));
                            return Ok(false);
                        }
                    }
                    if let Err(e) = w.allowed() { after = After::End(EXIT_REVOKED, e); return Ok(false) }
                    let o = w.act(&actions);
                    match o.code {
                        0 => {
                            history.push(line.trim().to_string());
                            if to == Keys::Desktop { aimed = false; pressed = Some(screen.clone()); }
                            else if at.is_some() {
                                aimed = true;
                                let aim = if region == full { line.trim().to_string() } else { clicked.take().map_or(String::new(), |c| c.0) };
                                clicked = Some((aim, screen.clone()));
                            }
                        }
                        EXIT_FAILED | crate::gate::EXIT_USAGE => { history.push(format!("{} (failed: {})", line.trim(), o.message)); return Ok(false) }
                        code => { after = After::End(code, o.message); return Ok(false) }
                    }
                    if history.len() >= SAME && history[history.len() - SAME..].windows(2).all(|p| p[0] == p[1]) && at.is_none() && !line.trim_start().starts_with("scroll") && !line.trim_start().starts_with("key") {
                        after = if thought.is_some() { After::End(EXIT_FAILED, format!("it did '{}' {SAME} times in a row", line.trim())) } else { After::Think };
                        return Ok(false);
                    }
                }
            }
            Ok(count < PER_LOOK)
        });
        if let Err(e) = answer { return end(w, EXIT_FAILED, e, step + 1) }
        if count == 0 && !noted { odd = Some("your answer was empty".into()); }
        if let Some(e) = odd { history.push(format!("(that wasn't understood: {e})")); }
        let bad = history.iter().rev().take_while(|h| h.starts_with("(that")).count();
        if bad >= SAME { return end(w, EXIT_FAILED, format!("the model doesn't answer in commands {}", history.last().map_or("", String::as_str)), step + 1) }
        match after {
            After::End(code, text) => return end(w, code, text, step + 1),
            After::Done(t) if claimed.is_some() => return end(w, 0, t, step + 1),
            After::Done(t) => claimed = Some(t),
            After::Zoom(r) => { zoom = Some(r); continue }
            After::Look => claimed = None,
            After::Think => think = true,
        }
        if circling(&history) { think = true; }
        if think && thought.is_some_and(|t| step - t < REST) { think = false; }
        if think { thought = Some(step); }
        if let Err(e) = w.settle() { return end(w, EXIT_REVOKED, e, step + 1) }
    }
    end(w, EXIT_FAILED, "it used all its steps".into(), limits.steps)
}

/// The words that go with the picture. The task and the past come first and only grow, so a server that remembers a prompt reads little again.
fn question(task: &str, history: &[String], zoomed: bool, claimed: Option<&str>) -> String {
    let mut t = format!("Task: {task}\n");
    if !history.is_empty() {
        t += "Done so far:\n";
        let skip = history.len().saturating_sub(24);
        for (i, h) in history.iter().enumerate().skip(skip) { t += &format!("{}. {h}\n", i + 1); }
    }
    if zoomed { t += "This picture is a part of the screen, larger. X and Y count within it.\n"; }
    t += &match claimed {
        Some(c) => format!("You said it's done ({c}). Check that in this new picture. If it shows the task is finished, answer done and what you did. If not, go on.\n"),
        None if circling(history) => "You are going round in circles. Look again, and find another way.\nWhat now?\n".to_string(),
        None => "What now?\n".to_string(),
    };
    t
}

#[cfg(test)]
mod bench;
#[cfg(test)]
mod tests;

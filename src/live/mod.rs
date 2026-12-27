//! Live mode: `ghosthand live "open the printer page"`. A model on your own computer looks at the screen, says what to do in short commands, and
//! each one runs as soon as its line is complete. Then the screen settles and it looks again, always at the newest picture.
//!
//! It goes through the same gate as everything else: one card for the whole task, the pill while it runs, the panic key stops it.
mod cli;
mod actions;
mod command;
mod confirm;
mod context;
mod http;
mod model;
mod step;
mod talk;
mod talk_cli;

use std::time::Instant;

pub use cli::main;
use command::Command;
use step::{circling, After, Hands, Verdict};

use crate::gate::{EXIT_FAILED, EXIT_REVOKED};
use crate::image::Image;
use crate::session::Outcome;

pub struct Limits { pub steps: usize, pub seconds: f64, pub careful: bool, pub avoid: Vec<String> }

/// One question to the model: the words that go with the picture.
/// `think`: let it reason before it answers, which takes seconds instead of a fraction of one.
pub struct Ask { pub text: String, pub think: bool }

/// What came of waiting for the model.
pub enum Line { Is(String), Nothing, Over }

/// What live mode needs from the machine, so tests can play all the parts.
pub trait World {
    fn look(&mut self) -> Result<Image, String>;
    /// Wait until the screen stops moving. An error means it was taken back.
    fn settle(&mut self) -> Result<(), String>;
    /// Put a question to the model. Its answer comes from `line`.
    fn ask(&mut self, picture: &Image, ask: &Ask) -> Result<(), String>;
    /// The next line of the answer, waiting a moment for it.
    fn line(&mut self) -> Result<Line, String>;
    /// The rest of the answer isn't needed.
    fn hush(&mut self) {}
    fn act(&mut self, actions: &[String]) -> Outcome;
    /// The app that has the focus.
    fn app(&mut self) -> String;
    /// Is it still allowed to go on? An error says why not.
    fn allowed(&mut self) -> Result<(), String>;
    fn say(&mut self, line: &str);
    /// The width of the picture the model gets, and whether it counts in that picture's pixels.
    fn picture(&self) -> (u32, bool);

    // The rest is for a conversation. A single task has nobody to talk to.
    /// Words for the person.
    fn tell(&mut self, text: &str) { self.say(text); }
    /// Is there something new to hear before going on? `sure`: a step is about to be done, so an unfinished sentence has to be waited for.
    fn interrupted(&mut self, _sure: bool) -> bool { false }
    /// Are there words of its own on the screen, near the pointer?
    fn words(&self) -> bool { false }
    /// Only say what it would do?
    fn dry(&self) -> bool { false }
    /// May it do this?
    fn confirm(&mut self, _: &Command) -> Verdict { Verdict::Go }
    /// One of the named actions it was given.
    fn run(&mut self, name: &str, _: &[String]) -> Result<String, String> { Err(format!("there is no action called {name}")) }
}

pub fn run<W: World>(task: &str, limits: &Limits, w: &mut W) -> Outcome {
    let begun = Instant::now();
    let mut hands = Hands::default();
    let end = |w: &mut W, code: i32, text: String, steps: usize| {
        w.say(&format!("{} after {steps} steps and {:.1} s: {text}", if code == 0 { "done" } else { "stopped" }, begun.elapsed().as_secs_f64()));
        Outcome { code, message: if code == 0 { String::new() } else { text }, ..Default::default() }
    };
    for step in 0..limits.steps {
        if let Err(e) = w.allowed() { return end(w, EXIT_REVOKED, e, step) }
        if begun.elapsed().as_secs_f64() > limits.seconds { return end(w, EXIT_FAILED, "out of time".into(), step) }
        let after = match hands.step(w, limits, &|h, zoomed| question(task, &h.history, zoomed, h.claimed.as_deref())) { Ok(a) => a, Err((code, e)) => return end(w, code, e, step + 1) };
        match after {
            After::End(code, text) => return end(w, code, text, step + 1),
            After::Done(t) if hands.claimed.is_some() => return end(w, 0, t, step + 1),
            After::Done(t) => hands.claimed = Some(t),
            After::Idle => return end(w, 0, "nothing to do".into(), step + 1),
            _ if hands.zooming() => continue,
            After::Look | After::Cut => hands.claimed = None,
            After::Think => {}
        }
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
#[cfg(test)]
mod talk_tests;

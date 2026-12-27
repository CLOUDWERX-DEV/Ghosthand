//! A conversation: somebody talks, live mode looks, answers and does things, and listens while it works. What was heard comes in as orders,
//! what it says and does goes out as `Told`. Where both come from (stdin and stdout, or a test) is the `Voice`'s business.
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;

use super::confirm::{self, plain, Mode, Now};
use super::context::{tokens, Context};
use super::step::{circling, After, Hands, Verdict};
use super::{command::Command, Ask, Limits, Line, World};
use crate::gate::EXIT_REVOKED;
use crate::image::Image;
use crate::session::Outcome;

/// A question waits this long for a yes.
const ASK_SECONDS: f64 = 20.0;
/// How long to hold still for the rest of an unfinished sentence.
const REST_OF_SENTENCE: f64 = 4.0;
/// With nothing to do, look up this often to see whether it's still allowed.
const IDLE: f64 = 1.0;
/// Orders taken in before they're looked at.
const AT_ONCE: usize = 64;

#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    /// A sentence that isn't finished. `pause`: the person stopped talking for a moment, so it might be.
    Partial { text: String, pause: bool },
    Heard(String),
    Stop,
    Pause,
    Resume,
    Yes,
    No,
    End,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Told {
    /// listening, looking, working, asking, paused
    State(&'static str),
    Say(String),
    Step(String),
    Ask(String),
    Answered(bool),
    Done(String),
    /// Heard, but not meant for it.
    Ignored,
    Error(String),
    /// About how many tokens the last question was, without its picture.
    Context(usize),
}

pub trait Voice: World {
    /// The next order, waiting this many seconds at most.
    fn order(&mut self, seconds: f64) -> Option<Order>;
    fn told(&mut self, what: Told);
    fn now(&mut self) -> f64;
    /// The title of the window in front.
    fn title(&mut self) -> String { String::new() }
    /// What's in front, and tips for it.
    fn scene(&mut self) -> String { String::new() }
    /// Did the person take the mouse? Says so once, and watches again.
    fn taken(&mut self) -> bool { false }
    /// Does this named action always ask?
    fn asks(&self, _: &str) -> bool { false }
}

/// The world with an ear: everything goes on to the voice, but new words come first.
struct Ears<'a, V: Voice> {
    v: &'a mut V,
    queue: VecDeque<Order>,
    mode: Mode,
    /// Typed since the last click or Return.
    typed: String,
    /// The unfinished sentence this look was started with. Nothing is said or done until the finished one turns out the same.
    guess: Option<String>,
    refused: Vec<String>,
    /// Why this task can't go on.
    over: Option<String>,
    state: &'static str,
}

impl<V: Voice> Ears<'_, V> {
    fn state(&mut self, s: &'static str) { if self.state != s { self.state = s; self.v.told(Told::State(s)); } }

    /// Take in what was said, waiting this long for the first of it.
    fn pull(&mut self, seconds: f64) -> bool {
        let first = self.v.order(seconds);
        let some = first.is_some();
        self.queue.extend(first);
        // never more than this at once, so whoever talks without end can't fill the memory
        while self.queue.len() < AT_ONCE { let Some(o) = self.v.order(0.0) else { break }; self.queue.push_back(o); }
        some
    }

    /// Did the sentence turn out to be something else than the guess? Settles it when the finished one is there.
    fn guessed_wrong(&mut self, guess: &str, sure: bool) -> bool {
        let until = self.v.now() + REST_OF_SENTENCE;
        self.pull(0.0);
        loop {
            match self.queue.front() {
                Some(Order::Heard(t)) if plain(t) == plain(guess) => { self.queue.pop_front(); self.guess = None; return false }
                Some(Order::Partial { text, .. }) if plain(text) == plain(guess) => { self.queue.pop_front(); }
                Some(_) => return true,
                None if !sure => return false,
                None => { let left = until - self.v.now(); if left <= 0.0 || !self.pull(left) { return true } }
            }
        }
    }

    /// Something that changes what to do. An unfinished "no..." or "stop..." holds the next step until it's clear.
    fn news(&mut self, sure: bool) -> bool {
        self.pull(0.0);
        let until = self.v.now() + REST_OF_SENTENCE;
        loop {
            match self.queue.front() {
                None => return false,
                // an answer to nothing
                Some(Order::Yes | Order::No | Order::Resume) => { self.queue.pop_front(); }
                Some(Order::Partial { text, .. }) => {
                    if self.queue.len() > 1 || !confirm::starts_like_an_order(text) { self.queue.pop_front(); continue }
                    if !sure { return false }
                    let left = until - self.v.now();
                    if left <= 0.0 || !self.pull(left) { self.queue.clear(); return false }
                }
                Some(_) => return true,
            }
        }
    }

    /// Put a question to the person and wait. Only what comes in after it counts.
    fn permission(&mut self, question: String) -> Verdict {
        if self.refused.contains(&question) { self.over = Some("you said no to that".into()); return Verdict::No("the person said no".into()) }
        if self.news(true) { return Verdict::No("the person said something new".into()) }
        self.v.told(Told::Ask(question.clone()));
        self.state("asking");
        let mut until = self.v.now() + ASK_SECONDS;
        let verdict = loop {
            let answer = match self.queue.pop_front() {
                Some(Order::Yes) => Some(true),
                Some(Order::No) => Some(false),
                Some(Order::Heard(t)) => match confirm::answer(&t) {
                    Some(a) => Some(a),
                    None => { self.queue.push_front(Order::Heard(t)); break Verdict::No("the person said something else".into()) }
                },
                // they're talking: hear them out
                Some(Order::Partial { .. }) => { until = until.max(self.v.now() + REST_OF_SENTENCE); None }
                Some(Order::Resume) => None,
                Some(o @ (Order::Stop | Order::Pause | Order::End)) => { self.queue.push_front(o); break Verdict::No("the person said stop".into()) }
                None => {
                    let left = until - self.v.now();
                    if left <= 0.0 { self.over = Some("nobody answered".into()); break Verdict::No("nobody answered".into()) }
                    if let Err(e) = self.v.allowed() { break Verdict::No(e) }
                    self.pull(left.min(IDLE));
                    None
                }
            };
            match answer {
                Some(true) => break Verdict::Asked,
                Some(false) => { self.refused.push(question); break Verdict::No("the person said no".into()) }
                None => {}
            }
        };
        self.v.told(Told::Answered(matches!(verdict, Verdict::Asked)));
        verdict
    }
}

impl<V: Voice> World for Ears<'_, V> {
    fn look(&mut self) -> Result<Image, String> { self.v.look() }
    fn settle(&mut self) -> Result<(), String> { self.v.settle() }
    fn ask(&mut self, picture: &Image, ask: &Ask) -> Result<(), String> { self.v.ask(picture, ask) }
    fn line(&mut self) -> Result<Line, String> { self.v.line() }
    fn hush(&mut self) { self.v.hush(); }
    fn act(&mut self, actions: &[String]) -> Outcome {
        self.state("working");
        let o = self.v.act(actions);
        for a in actions {
            match a.split_once(' ') {
                Some(("type", text)) => self.typed += text,
                Some(("key", k)) if !k.to_lowercase().ends_with("return") && !k.to_lowercase().ends_with("enter") => {}
                Some(("move" | "scroll", _)) => {}
                _ => self.typed.clear(),
            }
        }
        o
    }
    fn app(&mut self) -> String { self.v.app() }
    fn allowed(&mut self) -> Result<(), String> { self.v.allowed() }
    fn say(&mut self, line: &str) { self.v.told(Told::Step(line.split_once("s  ").map_or(line, |l| l.1).to_string())); }
    fn picture(&self) -> (u32, bool) { self.v.picture() }
    fn tell(&mut self, text: &str) { self.v.told(Told::Say(text.to_string())); }
    fn interrupted(&mut self, sure: bool) -> bool {
        if let Some(g) = self.guess.clone() {
            if self.guessed_wrong(&g, sure) { return true }
            // not settled yet
            if self.guess.is_some() { return false }
        }
        self.over.is_some() || self.news(sure)
    }
    fn words(&self) -> bool { self.v.words() }
    fn dry(&self) -> bool { self.v.dry() }
    fn confirm(&mut self, c: &Command) -> Verdict {
        let always = matches!(c, Command::Run { name, .. } if self.v.asks(name));
        let (app, title) = (self.v.app(), self.v.title());
        match confirm::needs(self.mode, c, &Now { app: &app, title: &title, typed: &self.typed, always }) {
            Some(q) => self.permission(q),
            None => Verdict::Go,
        }
    }
    fn run(&mut self, name: &str, args: &[String]) -> Result<String, String> { self.state("working"); self.typed.clear(); self.v.run(name, args) }
}

struct Job { hands: Hands, spent: f64 }

/// The words after the past and the picture.
fn question(h: &Hands, zoomed: bool) -> String {
    let part = if zoomed { "This picture is a part of the screen, larger. X and Y count within it.\n" } else { "" };
    let what = match &h.claimed {
        Some(c) => format!("You said it's done ({c}). Check that in this new picture. If it is, answer done and what you did, in a few words. If not, go on.\n"),
        None if circling(&h.history) => "You are going round in circles. Look again, and find another way.\nWhat now?\n".into(),
        None => "What now?\n".into(),
    };
    format!("{part}{what}")
}

/// Listen, and do what's asked, until told to end or no longer allowed.
pub fn talk<V: Voice>(limits: &Limits, mode: Mode, ctx: &mut Context, v: &mut V) -> Outcome {
    let mut e = Ears { v, queue: VecDeque::new(), mode, typed: String::new(), guess: None, refused: vec![], over: None, state: "" };
    let (mut job, mut paused) = (None::<Job>, false);
    let ended = |code: i32, message: String| Outcome { code, message, ..Default::default() };
    loop {
        // a hand on the mouse is only news while something is being done
        if e.v.taken() && job.is_some() { paused = true; }
        if let Err(why) = e.v.allowed() {
            if e.v.taken() { continue }
            return ended(EXIT_REVOKED, why);
        }
        let busy = job.is_some() && !paused;
        e.state(if paused { "paused" } else if busy { "looking" } else { "listening" });
        if e.queue.is_empty() { e.pull(if busy { 0.0 } else { IDLE }); }
        while let Some(o) = e.queue.pop_front() {
            let o = match o {
                Order::Heard(t) => match confirm::order(&t) {
                    Some(confirm::Order::Stop) => Order::Stop,
                    Some(confirm::Order::Pause) if job.is_some() => Order::Pause,
                    Some(confirm::Order::GoOn) if paused => Order::Resume,
                    _ => Order::Heard(t),
                },
                o => o,
            };
            match o {
                Order::End => return ended(0, String::new()),
                Order::Stop => {
                    if job.take().is_some() { let now = e.v.now(); ctx.finish(now, "stopped, the person said so"); }
                    paused = false;
                    e.v.told(Told::Done("stopped".into()));
                }
                Order::Pause => paused = job.is_some(),
                Order::Resume => paused = false,
                Order::Yes | Order::No => {}
                Order::Heard(t) => {
                    ctx.heard(&t);
                    paused = false;
                    // a new wish is a new chance, for what was refused as well
                    e.refused.clear();
                    match &mut job { Some(j) => (j.hands.claimed, j.spent) = (None, 0.0), None => job = Some(Job { hands: Hands::default(), spent: 0.0 }) }
                }
                Order::Partial { text, pause } => {
                    // a pause: probably all of it, so start on it now and see
                    if pause && job.is_none() && e.queue.is_empty() && plain(&text).contains(' ') && !confirm::starts_like_an_order(&text) && confirm::order(&text).is_none() {
                        ctx.heard(&text);
                        e.guess = Some(text);
                        job = Some(Job { hands: Hands::default(), spent: 0.0 });
                    }
                }
            }
            if e.guess.is_some() { break }
        }
        if paused { continue }
        let Some(j) = &mut job else { continue };
        let begun = e.v.now();
        e.state("looking");
        let scene = e.v.scene();
        let (words, size) = (RefCell::new(&mut *ctx), Cell::new(0));
        let step = j.hands.step(&mut e, limits, &|h, zoomed| {
            let mut c = words.borrow_mut();
            let t = c.text(begun, &h.history, &scene, &question(h, zoomed));
            size.set(tokens(&t) + c.fixed);
            t
        });
        if e.guess.take().is_some() {
            // it was never settled that this was the sentence, so nothing happened
            ctx.forget();
            job = None;
            continue;
        }
        e.v.told(Told::Context(size.get()));
        let now = e.v.now();
        j.spent += now - begun;
        let step = match step {
            _ if e.over.is_some() => Err(e.over.take().unwrap_or_default()),
            Ok(After::End(EXIT_REVOKED, _)) | Err((EXIT_REVOKED, _)) => continue, // the top of the loop finds out why
            Ok(After::End(_, why)) | Err((_, why)) => Err(why),
            Ok(a) => Ok(a),
        };
        // an answer in words is all that was wanted, unless it also did something: then that gets the usual second look
        let step = match step { Ok(After::Look) if j.hands.only_spoke => Ok(After::Done(String::new())), s => s };
        let done = match step {
            Err(why) => { e.v.told(Told::Error(why.clone())); Some(format!("didn't work, {why}")) }
            Ok(After::Cut) => { j.hands.claimed = None; continue }
            Ok(After::Idle) if !j.hands.touched && j.hands.history.iter().all(|h| h.starts_with("note ")) => { e.v.told(Told::Ignored); ctx.forget(); job = None; continue }
            Ok(After::Idle) => { e.v.told(Told::Done(String::new())); Some("done".into()) }
            Ok(After::Done(t)) if !j.hands.touched || j.hands.claimed.is_some() => {
                e.v.told(Told::Done(t.clone()));
                let said = j.hands.history.iter().rev().find_map(|h| h.strip_prefix("said: "));
                Some(if t.is_empty() { said.map_or("done".into(), |s| format!("you said: {s}")) } else { t })
            }
            Ok(After::Done(t)) => { j.hands.claimed = Some(t); None }
            Ok(_) => { if !j.hands.zooming() { j.hands.claimed = None; } None }
        };
        if let Some(what) = done { ctx.finish(now, &what); job = None; continue }
        let why = if j.hands.looks >= limits.steps { "that took more steps than I may use" } else if j.spent > limits.seconds { "that took longer than I may" } else { "" };
        if !why.is_empty() { e.v.told(Told::Error(why.into())); ctx.finish(now, why); job = None; continue }
        if !j.hands.zooming() { let _ = e.settle(); }
    }
}

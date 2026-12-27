//! Conversations played with a made up clock: a look takes 0.3 s, a line 0.1 s, an action 0.1 s.
use std::collections::VecDeque;

use super::confirm::Mode;
use super::context::Context;
use super::talk::{talk, Order, Told, Voice};
use super::*;

struct Play { t: f64, orders: VecDeque<(f64, Order)>, answers: VecDeque<&'static str>, lines: VecDeque<String>, asked: Vec<String>, acted: Vec<String>, ran: Vec<String>, told: Vec<Told>, app: &'static str, title: &'static str, hand_at: f64, taken: bool, over_at: f64, ended: bool, dry: bool }

impl World for Play {
    fn look(&mut self) -> Result<Image, String> { self.t += 0.3; Ok(Image { width: 1000, height: 500, rgb: vec![(self.acted.len() * 40 % 250) as u8; 1000 * 500 * 3] }) }
    fn settle(&mut self) -> Result<(), String> { Ok(()) }
    fn ask(&mut self, _: &Image, ask: &Ask) -> Result<(), String> {
        self.asked.push(ask.text.clone());
        self.lines = self.answers.pop_front().ok_or("the model server is gone")?.lines().map(String::from).collect();
        Ok(())
    }
    fn line(&mut self) -> Result<Line, String> {
        self.t += 0.1;
        // "..." is a model that takes its time
        if self.lines.front().is_some_and(|l| l == "...") { self.lines.pop_front(); return Ok(Line::Nothing) }
        Ok(self.lines.pop_front().map_or(Line::Over, Line::Is))
    }
    fn hush(&mut self) { self.lines.clear(); }
    fn act(&mut self, actions: &[String]) -> Outcome { self.t += 0.1; self.acted.extend_from_slice(actions); Outcome::default() }
    fn app(&mut self) -> String { self.app.into() }
    fn allowed(&mut self) -> Result<(), String> {
        if self.hand_at <= self.t { self.hand_at = f64::MAX; self.taken = true; }
        if self.taken { return Err("yours".into()) }
        if self.t < self.over_at { Ok(()) } else { Err("the session is over".into()) }
    }
    fn say(&mut self, _: &str) {}
    fn picture(&self) -> (u32, bool) { (500, false) }
    fn dry(&self) -> bool { self.dry }
    fn run(&mut self, name: &str, args: &[String]) -> Result<String, String> { self.ran.push(format!("{name} {}", args.join(" "))); Ok(String::new()) }
}

impl Voice for Play {
    fn order(&mut self, seconds: f64) -> Option<Order> {
        match self.orders.front() {
            Some((at, _)) if *at <= self.t + seconds => { let (at, o) = self.orders.pop_front()?; self.t = self.t.max(at); Some(o) }
            Some(_) => { self.t += seconds; None }
            None => { self.t += seconds; (self.t > 100.0 && !std::mem::replace(&mut self.ended, true)).then_some(Order::End) }
        }
    }
    fn told(&mut self, what: Told) { self.told.push(what); }
    fn now(&mut self) -> f64 { self.t }
    fn title(&mut self) -> String { self.title.into() }
    fn taken(&mut self) -> bool { std::mem::take(&mut self.taken) }
    fn asks(&self, name: &str) -> bool { name == "lock" }
}

fn heard(t: f64, s: &str) -> (f64, Order) { (t, Order::Heard(s.into())) }
fn part(t: f64, s: &str, pause: bool) -> (f64, Order) { (t, Order::Partial { text: s.into(), pause }) }

fn play(orders: Vec<(f64, Order)>, answers: &[&'static str]) -> Play {
    Play { t: 0.0, orders: orders.into(), answers: answers.iter().copied().collect(), lines: VecDeque::new(), asked: vec![], acted: vec![], ran: vec![], told: vec![], app: "nemo", title: "Home", hand_at: f64::MAX, taken: false, over_at: f64::MAX, ended: false, dry: false }
}

fn go(p: &mut Play) -> Outcome { talk(&Limits { steps: 6, seconds: 60.0, careful: false, avoid: vec!["keepass".into()] }, Mode::Risky, &mut Context::new(6000, 1000, 5, 600.0), p) }
fn talked(orders: Vec<(f64, Order)>, answers: &[&'static str]) -> Play { let mut p = play(orders, answers); assert_eq!(go(&mut p).code, 0); p }
fn asks(p: &Play) -> usize { p.told.iter().filter(|t| matches!(t, Told::Ask(_))).count() }

#[test]
fn a_question_gets_words_and_no_click() {
    for answer in ["say It's 108.\ndone", "say It's 108."] {
        let p = talked(vec![heard(1.0, "What's twelve times nine?")], &[answer]);
        assert!(p.told.contains(&Told::Say("It's 108.".into())) && p.acted.is_empty() && p.asked.len() == 1, "{:?}", p.told);
    }
}

#[test]
fn a_task_is_done_checked_and_then_only_a_line() {
    let p = talked(vec![heard(1.0, "Open downloads"), heard(20.0, "What did you do?")], &["click Downloads @ 100,100\ndone opened Downloads", "done opened Downloads", "say I opened Downloads."]);
    assert_eq!(p.acted, ["click 100 50"]);
    assert!(p.asked[1].contains("You said it's done") && p.asked[2].contains("- \"Open downloads\": opened Downloads") && !p.asked[2].contains("click Downloads"));
}

#[test]
fn new_words_come_before_the_next_step() {
    let p = talked(vec![heard(1.0, "Open downloads"), heard(1.75, "No, documents")], &["click Downloads @ 1,1\nclick File @ 2,2\nclick Open @ 3,3", "click Documents @ 4,4", "done", "done"]);
    assert_eq!(p.acted, ["click 1 1", "click 4 2"], "{:?}", p.asked);
    assert!(p.asked[1].contains("- Open downloads\nAnd now, which counts most. Unless it's about what they said before, that is over:\n- No, documents"));
}

#[test]
fn stop_works_between_two_lines_and_while_the_model_is_still_thinking() {
    let p = talked(vec![heard(1.0, "Open downloads"), heard(1.75, "Stop!")], &["click Downloads @ 1,1\nclick File @ 2,2"]);
    assert_eq!((p.acted.len(), p.asked.len()), (1, 1));
    let p = talked(vec![heard(1.0, "Open downloads"), (1.5, Order::Stop)], &["...\n...\n...\n...\nclick Downloads @ 1,1"]);
    assert!(p.acted.is_empty() && p.told.contains(&Told::Done("stopped".into())));
}

#[test]
fn half_a_no_holds_the_next_step() {
    let p = talked(vec![heard(1.0, "Open downloads"), part(1.35, "No", false), heard(2.5, "No, documents")], &["click Downloads @ 1,1", "click Documents @ 4,4", "done", "done"]);
    assert_eq!(p.acted, ["click 4 2"]);
    // other unfinished words hold nothing up
    let p = talked(vec![heard(1.0, "Open downloads"), part(1.35, "And then", false)], &["click Downloads @ 1,1", "done", "done"]);
    assert_eq!(p.acted.len(), 1);
}

#[test]
fn an_answer_prepared_in_a_pause_counts_only_for_the_same_words() {
    let p = talked(vec![part(1.0, "open downloads", true), heard(1.6, "Open downloads.")], &["click Downloads @ 1,1", "done", "done"]);
    assert_eq!((p.acted.len(), p.asked.len()), (1, 3));
    let p = talked(vec![part(1.0, "open downloads", true), heard(1.6, "Open downloads and sort them.")], &["click Downloads @ 1,1\nsay hi", "click Sort @ 4,4", "done", "done"]);
    assert_eq!(p.acted, ["click 4 2"]);
    assert!(!p.told.contains(&Told::Say("hi".into())) && p.asked[1].contains("sort them") && !p.asked[1].contains("- open downloads\n"), "{:?}", p.asked);
    // and nothing at all when the sentence never ends
    assert!(talked(vec![part(1.0, "open downloads", true)], &["click Downloads @ 1,1"]).acted.is_empty());
}

#[test]
fn a_yes_counts_once_for_that_step() {
    let p = talked(vec![heard(1.0, "Delete both"), heard(3.0, "Yes.")], &["click Delete @ 1,1\nclick Delete all @ 9,9", "stuck no"]);
    assert_eq!((p.acted.len(), asks(&p)), (1, 2), "{:?}", p.told);
    assert!(p.told.contains(&Told::Error("nobody answered".into())));
}

#[test]
fn no_and_something_else_are_not_a_yes() {
    let p = talked(vec![heard(1.0, "Clean up"), (3.0, Order::No)], &["click Delete @ 1,1", "click Delete @ 1,1"]);
    assert!(p.acted.is_empty() && asks(&p) == 1 && p.told.contains(&Told::Error("you said no to that".into())), "{:?}", p.told);
    let p = talked(vec![heard(1.0, "Clean up"), heard(3.0, "Only the old ones")], &["click Delete @ 1,1", "idle"]);
    assert!(p.acted.is_empty() && p.asked[1].contains("- Only the old ones"));
}

#[test]
fn a_yes_from_before_the_question_or_from_the_model_does_nothing() {
    let p = talked(vec![heard(1.0, "Clean up"), (1.2, Order::Yes)], &["yes\nclick Delete @ 1,1", "click Delete @ 1,1\nyes"]);
    assert!(p.acted.is_empty(), "{:?}", p.told);
}

#[test]
fn typing_then_return_in_a_chat_asks() {
    let mut p = play(vec![heard(1.0, "Tell Sam I'm late"), (5.0, Order::Yes)], &["click Message @ 1,1\ntype I'm late\nkey Return", "done", "done"]);
    (p.app, p.title) = ("google-chrome", "Sam - WhatsApp");
    go(&mut p);
    assert_eq!((asks(&p), p.acted.last().map(String::as_str)), (1, Some("key Return")));
}

#[test]
fn a_named_action_runs_and_one_that_always_asks_asks() {
    let p = talked(vec![heard(1.0, "Go to workspace three")], &["run workspace 3", "done", "done"]);
    assert_eq!((p.ran, p.acted.len()), (vec!["workspace 3".to_string()], 0));
    assert!(talked(vec![heard(1.0, "Lock it")], &["run lock"]).ran.is_empty());
}

#[test]
fn a_hand_on_the_mouse_pauses_until_told_to_go_on() {
    let mut p = play(vec![heard(1.0, "Open downloads"), heard(30.0, "Go on")], &["click Downloads @ 1,1", "click Downloads @ 1,1", "done", "done"]);
    p.hand_at = 1.35;
    assert_eq!(go(&mut p).code, 0);
    assert!(p.told.contains(&Told::State("paused")) && p.acted.len() == 1 && p.t > 30.0, "{:?}", p.told);
}

#[test]
fn it_ends_when_it_is_no_longer_allowed() {
    let mut p = play(vec![heard(1.0, "Open downloads")], &["click Downloads @ 1,1"]);
    p.over_at = 1.3;
    assert_eq!((go(&mut p).code, p.acted.len()), (EXIT_REVOKED, 0));
}

#[test]
fn words_for_somebody_else_leave_no_trace() {
    let p = talked(vec![heard(1.0, "I told him so"), heard(5.0, "Open downloads")], &["think that is about someone else\nidle", "click Downloads @ 1,1", "done", "done"]);
    assert!(p.told.contains(&Told::Ignored) && !p.asked[1].contains("told him"));
}

#[test]
fn trouble_is_said_and_it_goes_on_listening() {
    let p = talked(vec![heard(1.0, "Print it"), heard(9.0, "What's two and two?")], &["stuck there is no printer", "say Four."]);
    assert!(p.told.contains(&Told::Error("the model is stuck: there is no printer".into())) && p.told.contains(&Told::Say("Four.".into())));
    let p = talked(vec![heard(1.0, "Print it")], &["wait"; 9]);
    assert!(p.asked.len() == 6 && p.told.iter().any(|t| matches!(t, Told::Error(e) if e.contains("more steps"))));
    let mut p = play(vec![heard(1.0, "Read this")], &["say x"]);
    p.app = "org.KeePassXC";
    go(&mut p);
    assert!(p.asked.is_empty());
}

#[test]
fn practising_says_what_it_would_do_and_does_nothing() {
    let mut p = play(vec![heard(1.0, "Open downloads and delete them")], &["run workspace 3\nclick Downloads @ 1,1\nclick Delete @ 2,2"]);
    p.dry = true;
    go(&mut p);
    let steps = p.told.iter().filter(|t| matches!(t, Told::Step(_))).count();
    assert_eq!((steps, p.acted.len(), p.ran.len(), asks(&p), p.asked.len()), (3, 0, 0, 0, 1));
}

#[test]
fn a_named_action_that_changes_nothing_to_see_still_worked() {
    let p = talked(vec![heard(1.0, "Make it floating")], &["run mode floating", "run mode floating", "run mode floating"]);
    assert_eq!((p.ran.len(), p.asked.len()), (1, 2), "{:?}", p.told);
    assert!(p.asked[1].contains("it worked") && !p.asked[1].contains("opened nothing") && !p.told.iter().any(|t| matches!(t, Told::Error(_))));
    // twice in one answer is meant that way
    assert_eq!(talked(vec![heard(1.0, "Two to the left")], &["run focus left\nrun focus left", "done", "done"]).ran.len(), 2);
}

#[test]
fn what_was_allowed_and_done_is_remembered_as_done() {
    let p = talked(vec![heard(1.0, "Send it"), heard(3.0, "Yes.")], &["click Send @ 1,1", "done", "done"]);
    assert_eq!((p.acted.len(), asks(&p)), (1, 1));
    assert!(p.asked[1].contains("they said yes and it's done"), "{}", p.asked[1]);
}

#[test]
fn a_no_heard_as_now_is_a_no() {
    let p = talked(vec![heard(1.0, "Send it"), heard(3.0, "Now")], &["click Send @ 1,1", "click Send @ 1,1"]);
    assert!(p.acted.is_empty() && asks(&p) == 1 && p.told.contains(&Told::Error("you said no to that".into())), "{:?}", p.told);
}

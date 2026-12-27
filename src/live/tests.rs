use super::*;
use std::collections::VecDeque;

/// Plays the model and the desktop. `answers`: what the model writes, one per look.
struct Fake { lines: VecDeque<String>, answers: VecDeque<&'static str>, acted: Vec<String>, asked: Vec<String>, sizes: Vec<(u32, u32)>, app: &'static str, looks: usize, moves_at: usize, sessions: usize, codes: VecDeque<i32> }

fn fake(answers: &[&'static str]) -> Fake {
    Fake { lines: VecDeque::new(), answers: answers.iter().copied().collect(), acted: vec![], asked: vec![], sizes: vec![], app: "editor", looks: 0, moves_at: 0, sessions: 99, codes: VecDeque::new() }
}

impl World for Fake {
    fn look(&mut self) -> Result<Image, String> {
        self.looks += 1;
        Ok(Image { width: 1000, height: 500, rgb: vec![if self.looks == self.moves_at { 200 } else { 10 }; 1000 * 500 * 3] })
    }
    fn settle(&mut self) -> Result<(), String> { Ok(()) }
    fn ask(&mut self, picture: &Image, ask: &Ask) -> Result<(), String> {
        self.asked.push(format!("{}{}", if ask.think { "(thinking) " } else { "" }, ask.text));
        self.sizes.push((picture.width, picture.height));
        self.lines = self.answers.pop_front().ok_or("no more answers")?.lines().map(String::from).collect();
        Ok(())
    }
    fn line(&mut self) -> Result<Line, String> { Ok(self.lines.pop_front().map_or(Line::Over, Line::Is)) }
    fn act(&mut self, actions: &[String]) -> Outcome {
        self.acted.extend_from_slice(actions);
        let code = self.codes.pop_front().unwrap_or(0);
        Outcome { code, message: if code == 0 { String::new() } else { "no such key".into() }, ..Default::default() }
    }
    fn app(&mut self) -> String { self.app.into() }
    fn allowed(&mut self) -> Result<(), String> { self.sessions = self.sessions.saturating_sub(1); if self.sessions > 0 { Ok(()) } else { Err("the session is over".into()) } }
    fn say(&mut self, _: &str) {}
    fn picture(&self) -> (u32, bool) { (500, false) }
}

fn limits() -> Limits { Limits { steps: 10, seconds: 60.0, careful: false, avoid: vec!["keepass".into()] } }

#[test]
fn a_task_runs_to_a_done_that_was_checked() {
    let mut f = fake(&["click Name @ 500,500\ntype Ty\nkey Return", "done saved", "done saved it"]);
    let o = run("save the name", &limits(), &mut f);
    assert_eq!((o.code, f.acted), (0, vec!["click 500 250".to_string(), "type Ty".into(), "key Return".into()]));
    assert_eq!(f.sizes[0], (500, 250));
    assert!(f.asked[1].contains("1. click Name @ 500,500\n2. type Ty"));
    assert!(f.asked[2].contains("You said it's done (saved)"));
}

#[test]
fn a_done_that_was_wrong_goes_on() {
    let mut f = fake(&["done", "click Ok @ 1,1", "done", "done"]);
    assert_eq!(run("t", &limits(), &mut f).code, 0);
    assert_eq!(f.acted, ["click 1 1"]);
}

#[test]
fn zoom_shows_a_part_once_and_counts_within_it() {
    let mut f = fake(&["zoom @ 1000,1000", "click x @ 0,0", "done", "done"]);
    run("t", &limits(), &mut f);
    assert_eq!(f.acted, ["click 600 300"]);
    assert_eq!(f.sizes, [(500, 250), (400, 200), (500, 250), (500, 250)]);
}

#[test]
fn a_target_that_moved_is_not_clicked() {
    let mut f = fake(&["click x @ 500,500", "done", "done"]);
    f.moves_at = 2;
    run("t", &limits(), &mut f);
    assert!(f.acted.is_empty() && f.asked[1].contains("held back"));
}

#[test]
fn it_stops_by_itself() {
    let stop = |f: &mut Fake, l: Limits| { let o = run("t", &l, f); (o.code, o.message) };
    assert!(stop(&mut fake(&["click a @ 1,1"; 9]), limits()).1.contains("3 times in a row"));
    assert!(stop(&mut fake(&["I think I should click"; 9]), limits()).1.contains("doesn't answer in commands"));
    assert!(stop(&mut fake(&["", "", "", ""]), limits()).1.contains("doesn't answer in commands"));
    assert!(stop(&mut fake(&["wait"; 9]), Limits { steps: 2, ..limits() }).1.contains("all its steps"));
    assert!(stop(&mut fake(&["stuck no printer"]), limits()).1.contains("no printer"));
    assert!(stop(&mut fake(&["wait"; 9]), Limits { seconds: -1.0, ..limits() }).1.contains("out of time"));
    let mut private = fake(&["click a @ 1,1"]);
    private.app = "org.KeePassXC";
    assert!(stop(&mut private, limits()).1.contains("doesn't look at that"));
    assert_eq!((private.looks, private.acted.len()), (0, 0));
}

#[test]
fn a_revoke_or_an_ended_session_stops_it_between_two_lines() {
    let mut f = fake(&["click a @ 1,1\nclick b @ 9,9"]);
    f.codes = [crate::gate::EXIT_REVOKED].into();
    assert_eq!(run("t", &limits(), &mut f).code, EXIT_REVOKED);
    assert_eq!(f.acted.len(), 1);
    let mut g = fake(&["click a @ 1,1\nclick b @ 9,9"]);
    g.sessions = 3; // one for the look, one for the first click, then it's gone
    assert_eq!(run("t", &limits(), &mut g).code, EXIT_REVOKED);
    assert_eq!(g.acted.len(), 1);
}

#[test]
fn careful_leaves_the_buttons_that_count_to_the_person() {
    let mut f = fake(&["click Send @ 5,5"]);
    assert!(run("t", &Limits { careful: true, ..limits() }, &mut f).message.contains("that one is yours"));
    assert!(f.acted.is_empty());
}

#[test]
fn a_step_that_fails_is_told_to_the_model() {
    let mut f = fake(&["key hyper+q", "done", "done"]);
    f.codes = [crate::gate::EXIT_USAGE].into();
    assert_eq!(run("t", &limits(), &mut f).code, 0);
    assert!(f.asked[1].contains("(failed: no such key)"));
}

#[test]
fn nothing_is_typed_into_whatever_happens_to_be_in_front() {
    let mut f = fake(&["type hello\nkey Return", "key Return", "stuck"]);
    run("t", &limits(), &mut f);
    assert!(f.acted.is_empty(), "{:?}", f.acted);
    assert!(f.asked[1].contains("not done: click the field"));
}

#[test]
fn typing_after_a_shortcut_needs_something_to_have_opened() {
    let mut nothing = fake(&["key super+space\ntype calc", "type calc", "stuck"]);
    run("t", &limits(), &mut nothing);
    assert_eq!(nothing.acted, ["key super+space"]);
    assert!(nothing.asked[1].contains("opened nothing"));
    let mut launcher = fake(&["key super+space", "type calc\nkey Return", "done", "done"]);
    launcher.moves_at = 2; // the second look is another picture
    run("t", &limits(), &mut launcher);
    assert_eq!(launcher.acted, ["key super+space", "type calc", "key Return"]);
}

#[test]
fn a_click_that_did_nothing_is_aimed_again_from_closer() {
    let mut f = fake(&["click Documents @ 20,300", "click Documents @ 20,300", "click Documents @ 50,700", "done", "done"]);
    assert_eq!(run("t", &limits(), &mut f).code, 0);
    assert_eq!(f.acted, ["click 20 150", "click 20 190"], "the second one counts within the enlarged part");
    assert!(f.asked[2].contains("a part of the screen, larger") && f.asked[2].contains("aim again"));
}

#[test]
fn the_same_click_is_fine_while_it_does_something() {
    let mut f = fake(&["click Next @ 500,500", "click Next @ 500,500", "done", "done"]);
    f.moves_at = 3; // look 1, the check before the click, then the second look
    run("t", &limits(), &mut f);
    assert!(!f.asked[2].contains("not done again"), "{:?}", f.asked);
}

#[test]
fn a_note_is_kept_and_is_not_a_step_or_a_mistake() {
    let mut f = fake(&["note the board:\nX O X\n. . O\nclick a @ 1,1", "done", "done"]);
    assert_eq!(run("t", &limits(), &mut f).code, 0);
    assert_eq!(f.acted, ["click 1 1"]);
    assert!(f.asked[1].contains("1. note the board: / X O X / . . O\n2. click a @ 1,1"), "{}", f.asked[1]);
}

#[test]
fn going_in_circles_lets_it_think_once_and_then_not_for_a_while() {
    let mut f = fake(&["click a @ 1,1", "click b @ 900,900", "click a @ 1,1", "click b @ 900,900", "click a @ 1,1", "click b @ 900,900", "click a @ 1,1", "done", "done"]);
    assert_eq!(run("t", &limits(), &mut f).code, 0);
    let when: Vec<usize> = f.asked.iter().enumerate().filter(|(_, a)| a.starts_with("(thinking)")).map(|(i, _)| i).collect();
    assert_eq!(when, [5]);
    assert!(f.asked[5].contains("round in circles") && !f.asked[1].contains("round in circles"));
    let mut g = fake(&["think", "done", "done"]);
    assert_eq!(run("t", &limits(), &mut g).code, 0);
    assert!(g.asked[1].starts_with("(thinking)"));
}

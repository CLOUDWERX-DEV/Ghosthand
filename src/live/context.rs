//! What the model is told next to the picture, kept small. Finished tasks shrink to a line and then go, old steps go, and nothing is sent twice.
//! It's put together from what really happened, so it costs no model time and can't make anything up.
use std::collections::VecDeque;

/// A step or a sentence is cut here.
const LINE: usize = 300;
/// The newest steps that stay, and the notes among them.
const STEPS: usize = 8;
const NOTES: usize = 3;
/// What was said for this task: the first and the newest.
const SAID: usize = 6;
/// No matter how long the rules are, there's room for this many tokens.
const LEAST: usize = 400;

pub struct Context {
    /// Tokens for everything but the picture.
    pub limit: usize,
    /// Tokens the rules take, which are always there.
    pub fixed: usize,
    /// Finished tasks to remember, and for how many seconds.
    pub keep: usize,
    pub seconds: f64,
    past: VecDeque<(f64, String)>,
    pub said: Vec<String>,
}

/// About how many tokens a text is. Good enough to keep a limit, on the safe side for plain words.
pub fn tokens(text: &str) -> usize { text.len().div_ceil(4) + text.lines().count() / 4 }

pub fn cut(text: &str, most: usize) -> String {
    let one = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if one.chars().count() <= most { return one }
    one.chars().take(most.saturating_sub(3)).collect::<String>().trim_end().to_string() + "..."
}

impl Context {
    pub fn new(limit: usize, fixed: usize, keep: usize, seconds: f64) -> Context { Context { limit, fixed, keep, seconds, past: VecDeque::new(), said: vec![] } }

    pub fn heard(&mut self, text: &str) { self.said.push(cut(text, LINE)); }

    /// The task is over: `what` came of it. What was said for it goes.
    pub fn finish(&mut self, now: f64, what: &str) {
        let asked = self.said.first().map_or(String::new(), |s| cut(s, 80));
        self.said.clear();
        self.past.push_back((now, if what.is_empty() { asked } else { format!("\"{asked}\": {}", cut(what, 140)) }));
        while self.past.len() > self.keep { self.past.pop_front(); }
    }

    /// The words weren't meant for it: as if they had never been said.
    pub fn forget(&mut self) { self.said.clear(); }

    /// The text for the next look. `scene` is what's open now, `end` the question.
    pub fn text(&mut self, now: f64, steps: &[String], scene: &str, end: &str) -> String {
        while self.past.front().is_some_and(|p| now - p.0 > self.seconds) { self.past.pop_front(); }
        let room = self.limit.saturating_sub(self.fixed).max(LEAST);
        // less and less of everything until it fits, the oldest first
        let tight = [(self.past.len(), STEPS, SAID, 1200), (2, STEPS, SAID, 800), (1, 5, 4, 500), (0, 4, 3, 300), (0, 2, 2, 0)];
        let mut text = String::new();
        for (past, steps_kept, said, scene_kept) in tight {
            text = self.put(past, steps, steps_kept, said, &scene.chars().take(scene_kept).collect::<String>(), end);
            if tokens(&text) <= room { return text }
        }
        // only a sentence longer than the whole limit gets here
        let most = room * 3;
        let from = text.char_indices().rev().nth(most).map_or(0, |c| c.0);
        text.split_off(from)
    }

    fn put(&self, past: usize, steps: &[String], kept: usize, said: usize, scene: &str, end: &str) -> String {
        let mut t = String::new();
        if past > 0 && !self.past.is_empty() {
            t += "Finished earlier, don't do these again:\n";
            for (_, p) in self.past.iter().skip(self.past.len().saturating_sub(past)) { t += &format!("- {p}\n"); }
        }
        t += "The person says:\n";
        let last = self.said.len().saturating_sub(1);
        for (i, s) in self.said.iter().enumerate() {
            if i > 0 && i == last { t += "And now, which counts most. Unless it's about what they said before, that is over:\n"; }
            if i == 0 || i + said > self.said.len() { t += &format!("- {s}\n"); }
        }
        let steps = recent(steps, kept);
        if !steps.is_empty() { t += "Done so far:\n"; t += &steps; }
        if !scene.trim().is_empty() { t += scene.trim_end(); t += "\n"; }
        t + end
    }
}

/// The newest steps, without notes that are old by now.
fn recent(steps: &[String], kept: usize) -> String {
    let (mut out, mut notes, mut left) = (vec![], 0, 0);
    for (i, s) in steps.iter().enumerate().rev() {
        let note = s.starts_with("note ");
        if note { notes += 1; }
        if out.len() >= kept || (note && notes > NOTES) { left += 1; continue }
        out.push(format!("{}. {}\n", i + 1, cut(s, LINE)));
    }
    if left > 0 { out.push(format!("({left} earlier steps left out)\n")); }
    out.reverse();
    out.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> Context { Context::new(6000, 1500, 5, 600.0) }

    #[test]
    fn a_finished_task_is_one_line_and_its_words_are_gone() {
        let mut c = ctx();
        c.heard("Open the calculator.");
        let steps = vec!["key super+space".to_string(), "type calculator".into(), "key Return".into()];
        assert!(c.text(0.0, &steps, "", "Next?").contains("2. type calculator"));
        c.finish(1.0, "opened Calculator");
        c.heard("What's twelve times nine?");
        let t = c.text(2.0, &[], "", "Next?");
        assert_eq!(t, "Finished earlier, don't do these again:\n- \"Open the calculator.\": opened Calculator\nThe person says:\n- What's twelve times nine?\nNext?");
    }

    #[test]
    fn old_tasks_go_by_number_and_by_time() {
        let mut c = ctx();
        for i in 0..7 { c.heard(&format!("task {i}")); c.finish(f64::from(i) * 60.0, "ok"); }
        let t = c.text(400.0, &[], "", "");
        assert!(!t.contains("task 1\"") && t.contains("task 2\"") && t.contains("task 6\""), "{t}");
        assert!(!c.text(5000.0, &[], "", "").contains("task"));
    }

    #[test]
    fn old_steps_and_old_notes_go() {
        let mut c = ctx();
        c.heard("x");
        let steps: Vec<String> = (0..20).map(|i| format!("click b{i} @ 1,1")).collect();
        let t = c.text(0.0, &steps, "", "");
        assert!(t.contains("(12 earlier steps left out)") && t.contains("13. click b12") && !t.contains("b11 "), "{t}");
        let notes: Vec<String> = (0..6).map(|i| format!("note n{i}")).collect();
        let t = c.text(0.0, &notes, "", "");
        assert!(t.contains("n3") && !t.contains("n2"), "{t}");
    }

    #[test]
    fn an_hour_of_work_stays_under_the_limit() {
        let mut c = Context::new(2500, 1500, 5, 600.0);
        let scene = "Open windows: something with a long title\n".repeat(60);
        for i in 0..240 {
            c.heard(&format!("Please do number {i}, and take care: {}", "word ".repeat(i % 90)));
            let steps: Vec<String> = (0..i % 30).map(|s| format!("click the button called {s} @ 500,500 {}", "x".repeat(i))).collect();
            let t = c.text(f64::from(i as u32) * 15.0, &steps, &scene, "What now?\n");
            assert!(tokens(&t) + c.fixed <= c.limit, "{} at {i}", tokens(&t));
            assert!(t.ends_with("What now?\n") && t.contains(&format!("number {i},")), "{i}: {t}");
            c.finish(f64::from(i as u32) * 15.0, &"done with it ".repeat(20));
        }
    }

    #[test]
    fn a_sentence_that_is_cut_stays_whole_letters() {
        assert_eq!(cut("öööööö", 5), "öö...");
        assert_eq!(cut(" a \n b ", 9), "a b");
    }

    #[test]
    fn words_that_were_not_for_it_leave_nothing() {
        let mut c = ctx();
        c.heard("so I told him no");
        c.forget();
        c.heard("Open Files");
        assert!(!c.text(0.0, &[], "", "").contains("told him"));
    }
}

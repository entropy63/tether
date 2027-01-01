//! What Claude did last, for the page on the PC. In memory only.
//!
//! It is the one place where the person sees what a Claude did that was talked into
//! something. So no flood of calls may push the rest out: each kind has its own places,
//! and the same again and again is one line with a count.

use std::collections::VecDeque;

use serde::Serialize;

/// How many lines the page shows of all kinds together, and how many are kept of each.
pub const MAX_LINES: usize = 20;
/// So long, what matters is shown also when 20 others came after it.
const SHOWN_MS: u64 = 60 * 60 * 1000;
/// The same again counts as one line if it comes within this.
const FLOOD_MS: u64 = 60 * 1000;

/// Characters without a picture of their own. Some turn the text around, so that "gpj.exe"
/// reads as "exe.jpg", or start a new line; the others hide in a word.
pub(crate) fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'
            | '\u{1160}'
            | '\u{17b4}'
            | '\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}'
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// With the timer.
    Power,
    Clipboard,
    SentFile,
    RefusedFile,
    Rest,
}

/// The mark of lines that are alike: the tool, and what it did to the muting beside.
pub type Like = (&'static str, Option<bool>);

/// One line of "Claude set the volume to 30, 14:02": a whole sentence and its time.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Line {
    pub words: String,
    /// Milliseconds since 1970.
    pub at: u64,
}

struct Kept {
    kind: Kind,
    /// Lines with the same one are alike, though the words differ a little.
    like: Option<Like>,
    /// Of the last one, and when it was.
    words: String,
    at: u64,
    times: u32,
    /// All of them had these words.
    same: bool,
}

impl Kept {
    fn line(&self) -> Line {
        let Self { words, times, .. } = self;
        let words = match (times, self.same) {
            (1, _) => words.clone(),
            (_, true) => format!("{words}, {times} times"),
            (_, false) => format!("{words}, the last of {times} like it"),
        };
        Line { words, at: self.at }
    }
}

/// The newest first.
#[derive(Default)]
pub struct Lines(VecDeque<Kept>);

impl Lines {
    /// `like`: this one may stand for others with the same mark that came just before.
    pub fn add(&mut self, kind: Kind, like: Option<Like>, words: String, now: u64) {
        let words: String = words.chars().filter(|c| !c.is_control() && !unseen(*c)).collect();
        let mut new = Kept { kind, like, words, at: now, times: 1, same: true };
        let before = self.0.iter().position(|k| {
            k.kind == kind
                && now.abs_diff(k.at) < FLOOD_MS
                && (k.words == new.words || (like.is_some() && k.like == like))
        });
        if let Some(old) = before.and_then(|at| self.0.remove(at)) {
            new.times = old.times.saturating_add(1);
            new.same = old.same && old.words == new.words;
        }
        self.0.push_front(new);
        let mut of_this = 0;
        self.0.retain(|k| {
            of_this += usize::from(k.kind == kind);
            k.kind != kind || of_this <= MAX_LINES
        });
    }

    /// The last ones of all, and under them what is not older than an hour and matters.
    pub fn shown(&self, now: u64) -> Vec<Line> {
        let matters = |k: &Kept| {
            matches!(k.kind, Kind::Power | Kind::Clipboard | Kind::SentFile) && now.abs_diff(k.at) < SHOWN_MS
        };
        self.0.iter().enumerate().filter(|(i, k)| *i < MAX_LINES || matters(k)).map(|(_, k)| k.line()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000_000;
    const MINUTE: u64 = 60_000;

    fn words(lines: &Lines, now: u64) -> Vec<String> {
        lines.shown(now).into_iter().map(|l| l.words).collect()
    }

    /// As fast as Claude is let.
    fn flood(lines: &mut Lines, kind: Kind, name: &str, from: u64, times: u64) -> u64 {
        for i in 0..times {
            lines.add(kind, None, format!("{name} {i}"), from + i * 200);
        }
        from + times * 200
    }

    #[test]
    fn a_flood_of_one_kind_pushes_out_no_other() {
        let all = [Kind::Power, Kind::Clipboard, Kind::SentFile, Kind::RefusedFile, Kind::Rest];
        for flooding in all {
            let mut lines = Lines::default();
            for kind in all {
                lines.add(kind, None, format!("{kind:?}"), NOW);
            }
            let now = flood(&mut lines, flooding, "flood", NOW + 1, 200);
            let shown = words(&lines, now);
            assert_eq!(shown[0], "flood 199");
            assert_eq!(shown[MAX_LINES - 1], "flood 180", "the last 20 of all");
            for kind in [Kind::Power, Kind::Clipboard, Kind::SentFile] {
                assert_eq!(shown.contains(&format!("{kind:?}")), kind != flooding, "{kind:?} after {flooding:?}");
            }
            assert_eq!(
                shown.len(),
                MAX_LINES + 3 - usize::from(matches!(flooding, Kind::Power | Kind::Clipboard | Kind::SentFile))
            );
        }
    }

    #[test]
    fn floods_of_every_kind_at_once_leave_twenty_of_each() {
        let mut lines = Lines::default();
        let mut now = NOW;
        for kind in [Kind::Power, Kind::SentFile, Kind::Clipboard, Kind::RefusedFile, Kind::Rest] {
            now = flood(&mut lines, kind, &format!("{kind:?}"), now, 50);
        }
        let shown = words(&lines, now);
        let of = |kind: &str| shown.iter().filter(|w| w.starts_with(kind)).count();
        assert_eq!((of("Power"), of("SentFile"), of("Clipboard")), (20, 20, 20));
        assert_eq!((of("RefusedFile"), of("Rest")), (0, 20), "refused ones are not shown under the last 20");
        assert_eq!(lines.0.len(), 5 * MAX_LINES, "and no more than that is kept");
    }

    #[test]
    fn nothing_in_a_line_turns_it_around_breaks_it_or_hides_in_it() {
        let mut lines = Lines::default();
        let odd =
            "\u{2028}\u{2029}\u{61c}\u{200b}\u{200c}\u{200d}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\
                   \u{2060}\u{2066}\u{2067}\u{2068}\u{2069}\u{feff}\u{ad}\u{180e}\n\r\t\u{85}\u{7f}";
        lines.add(Kind::Rest, None, format!("Claude opened {odd}exe.{odd}jpg \u{643}\u{644}\u{645}\u{629}"), NOW);
        assert_eq!(words(&lines, NOW), ["Claude opened exe.jpg \u{643}\u{644}\u{645}\u{629}"]);
    }

    #[test]
    fn what_is_under_the_last_twenty_goes_after_an_hour() {
        let mut lines = Lines::default();
        lines.add(Kind::SentFile, None, "sent".into(), NOW);
        assert_eq!(words(&lines, NOW + 600 * MINUTE), ["sent"], "among the last 20 it stays");
        flood(&mut lines, Kind::Rest, "rest", NOW + MINUTE, 20);
        assert_eq!(words(&lines, NOW + 60 * MINUTE - 1).last().unwrap(), "sent");
        assert_eq!(words(&lines, NOW + 60 * MINUTE).last().unwrap(), "rest 0");
    }

    #[test]
    fn the_same_again_and_again_is_one_line_with_a_count() {
        let mut lines = Lines::default();
        let look = "Claude looked through the clipboard history";
        for i in 0..14 {
            lines.add(Kind::Clipboard, None, look.into(), NOW + i * 30_000);
            lines.add(Kind::Clipboard, None, "Claude read a copied text".into(), NOW + i * 30_000 + 1);
            lines.add(Kind::Rest, None, "Claude pressed play or pause".into(), NOW + i * 30_000 + 2);
        }
        let last = NOW + 13 * 30_000;
        let shown = lines.shown(last + 5);
        assert_eq!(shown.len(), 3);
        assert_eq!(shown[2], Line { words: format!("{look}, 14 times"), at: last });
        assert_eq!(shown[1].words, "Claude read a copied text, 14 times");
        // Later it is another time, and has a line of its own.
        lines.add(Kind::Clipboard, None, look.into(), last + MINUTE);
        assert_eq!(words(&lines, last + MINUTE)[0], look);
        assert_eq!(lines.shown(last + MINUTE).len(), 4);
    }

    #[test]
    fn those_that_are_alike_are_one_line_and_the_others_keep_their_names() {
        let mut lines = Lines::default();
        for i in 1..=14 {
            lines.add(Kind::Rest, Some(("set_volume", None)), format!("Claude set the volume to {i}"), NOW + i);
            lines.add(
                Kind::RefusedFile,
                Some(("file", None)),
                format!("Claude asked to send {i}.txt; it was not sent"),
                NOW + i,
            );
        }
        lines.add(Kind::SentFile, None, "Claude sent a.txt to the phone".into(), NOW + 20);
        lines.add(Kind::SentFile, None, "Claude sent b.txt to the phone".into(), NOW + 21);
        lines.add(Kind::Rest, None, "Claude opened Paint".into(), NOW + 22);
        lines.add(Kind::Rest, None, "Claude opened Notes".into(), NOW + 23);
        assert_eq!(
            words(&lines, NOW + 30),
            [
                "Claude opened Notes",
                "Claude opened Paint",
                "Claude sent b.txt to the phone",
                "Claude sent a.txt to the phone",
                "Claude asked to send 14.txt; it was not sent, the last of 14 like it",
                "Claude set the volume to 14, the last of 14 like it",
            ]
        );
    }
}

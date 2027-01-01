//! What the second process does when the video cannot be decoded, or shows nothing. Times come in,
//! and no video is needed to test it.

use std::time::{Duration, Instant};

use tether_frames::Words;

/// Without a picture after so many of the video the decoder does not understand it.
const FRUITLESS: u32 = 15;
/// A second fault in this time is none that a new decoder mends.
const AGAIN: Duration = Duration::from_secs(10);
/// A camera that gives only black for so long is covered or blocked.
const BLACK: Duration = Duration::from_secs(2);
/// So often it is looked whether it is black.
const LOOK: Duration = Duration::from_millis(250);
/// Between two requests for a picture that stands on its own.
const ASK: Duration = Duration::from_secs(1);

/// What to do with a picture of the video.
#[derive(Debug, PartialEq)]
pub enum Do {
    Decode,
    /// It leans on one that never came.
    Skip,
    /// So does this one, and it is time to ask for one that stands on its own.
    Ask,
}

pub struct Care {
    /// On the graphics card, as long as that goes well.
    pub on_card: bool,
    /// What is said when Tether says nothing.
    pub own: Option<Words>,
    /// Only a picture that stands on its own is of use, and it was asked for then.
    wants_key: Option<Instant>,
    /// Pictures of the video since the last one that came out.
    fruitless: u32,
    fault: Option<Instant>,
    black: Option<Instant>,
    looked: Option<Instant>,
}

impl Care {
    /// Tether has asked for the first picture already.
    pub fn new(now: Instant) -> Self {
        Self { on_card: true, own: None, wants_key: Some(now), fruitless: 0, fault: None, black: None, looked: None }
    }

    pub fn comes(&mut self, key: bool, now: Instant) -> Do {
        if key {
            self.wants_key = None;
        }
        match &mut self.wants_key {
            None => {
                self.fruitless += 1;
                Do::Decode
            }
            Some(asked) if now >= *asked + ASK => {
                *asked = now;
                Do::Ask
            }
            Some(_) => Do::Skip,
        }
    }

    /// None came out. That happens now and then; `true`: it has gone on for too long.
    pub fn nothing(&self) -> bool {
        self.fruitless >= FRUITLESS
    }

    /// The decoder is given up and one is asked for that stands on its own. A new one may mend it. If
    /// not, one without the card; and if that does not either, it is said.
    pub fn fails(&mut self, now: Instant) {
        if self.fault.replace(now).is_some_and(|last| now < last + AGAIN) {
            if self.on_card {
                self.on_card = false;
            } else {
                self.own = Some(Words::Broken);
            }
        }
        self.fruitless = 0;
        self.wants_key = Some(now);
    }

    /// One came out.
    pub fn shows(&mut self, now: Instant, is_black: impl FnOnce() -> bool) {
        self.fruitless = 0;
        self.own = self.own.filter(|own| *own != Words::Broken);
        if self.looked.is_some_and(|last| now < last + LOOK) {
            return;
        }
        self.looked = Some(now);
        if !is_black() {
            self.black = None;
            self.own = None;
        } else if now >= *self.black.get_or_insert(now) + BLACK {
            self.own = Some(Words::Black);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_begins_with_a_picture_that_stands_on_its_own() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut care = Care::new(t);
        assert_eq!((care.comes(false, at(10)), care.comes(false, at(999))), (Do::Skip, Do::Skip));
        assert_eq!((care.comes(false, at(1000)), care.comes(false, at(1033))), (Do::Ask, Do::Skip));
        assert_eq!((care.comes(true, at(1100)), care.comes(false, at(1133))), (Do::Decode, Do::Decode));
    }

    #[test]
    fn a_fault_is_mended_before_it_is_said() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let mut care = Care::new(t);
        for i in 0..14 {
            care.comes(i == 0, at(i * 33));
            assert!(!care.nothing());
        }
        care.comes(false, at(500));
        assert!(care.nothing());
        care.fails(at(500));
        assert!(care.on_card && care.own.is_none() && !care.nothing());
        assert_eq!(care.comes(false, at(533)), Do::Skip);
        care.comes(true, at(600));
        care.fails(at(600));
        assert!(!care.on_card && care.own.is_none());
        care.fails(at(700));
        assert_eq!(care.own, Some(Words::Broken));
        // It goes again.
        care.shows(at(800), || false);
        assert_eq!(care.own, None);
        // A single one long after is none of that row.
        care.fails(at(60_000));
        assert_eq!(care.own, None);
    }

    #[test]
    fn black_for_a_while_is_said() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        let (mut care, mut looked) = (Care::new(t), 0);
        for i in 0..=60 {
            care.shows(at(i * 33), || {
                looked += 1;
                true
            });
        }
        assert!(looked <= 9 && care.own.is_none(), "{looked}");
        care.shows(at(2_100), || true);
        assert_eq!(care.own, Some(Words::Black));
        care.shows(at(2_400), || false);
        assert_eq!(care.own, None);
    }
}

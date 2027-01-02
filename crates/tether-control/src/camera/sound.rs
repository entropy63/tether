//! The sound of a recording: where it comes from, why there is none, and where each piece of it belongs.
//! No microphone and no clock here: frames of AAC and times come in.

use std::time::Instant;

use super::mp4::{Sample, SECOND};

/// Samples in a second, one channel.
pub const RATE: u64 = 48_000;
/// Samples in one frame of AAC.
pub const FRAME: u64 = 1024;
/// A frame in which nobody says anything, for where there is no sound: the shortest that AAC knows.
pub const SILENCE: [u8; 4] = [0, 0, 0, 7];
/// So far from its place a frame may be before something is done about it: 2 ms.
const OFF: i64 = 96;
/// Sound that is later than this behind the pictures does not come any more. Silence is put there.
const LATE: u64 = RATE;
/// So long after it was taken a picture is here, by the shortest way: the phone's camera, its encoder, the
/// network. In microseconds. Only for the PC's microphone, whose sound has no such way. To be measured.
pub const PICTURE_LATE: i64 = 100_000;
/// The encoder of a phone: what it gives at a time is heard so many samples later. To be measured.
pub const PHONE_LATE: i64 = 2048;

/// Where the sound of a recording comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Source {
    #[default]
    Phone,
    Pc,
    None,
}

impl Source {
    const ALL: [(&str, Source); 3] = [("phone", Source::Phone), ("pc", Source::Pc), ("none", Source::None)];

    /// As the pages and the settings call it.
    pub fn name(self) -> &'static str {
        Self::ALL.iter().find(|(_, source)| *source == self).map_or("", |(name, _)| name)
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.iter().find(|(known, _)| *known == name).map(|(_, source)| *source)
    }
}

/// Why there is no sound. As text it is the sentence for the page. The pictures are recorded all the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoSound {
    OldPhone,
    /// Its switch is off, or Android does not allow it.
    PhoneOff,
    /// A call has it, or it was taken back.
    PhoneTaken,
    PcNone,
    /// Windows does not let programs have it.
    PcOff,
    /// Another program has it for itself.
    PcTaken,
    PcFailed,
}

impl std::fmt::Display for NoSound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NoSound::OldPhone => "Update Tether on the phone to record its sound.",
            NoSound::PhoneOff => "Turn on \"Microphone for recordings\" in Tether on the phone.",
            NoSound::PhoneTaken => "The phone's microphone gives no sound now. It may be in use by a call.",
            NoSound::PcNone => "This PC has no microphone that is connected.",
            NoSound::PcOff => "Windows does not allow the microphone. Turn it on in Windows' privacy settings.",
            NoSound::PcTaken => "Another program has this PC's microphone for itself.",
            NoSound::PcFailed => "This PC's microphone gives no sound now.",
        })
    }
}

/// One frame of AAC from the PC's microphone.
#[derive(Clone, Debug)]
pub struct Heard {
    /// When the first sample that a decoder gives for it was heard.
    pub at: Instant,
    /// Of what [`Microphone::shift`] asked for, so much was put in before that sample.
    pub shifted: i64,
    pub data: Vec<u8>,
}

/// Called from the microphone's thread. An error: there is none until the next frame.
pub type Hears = Box<dyn Fn(Result<Heard, NoSound>) + Send>;

/// The PC's microphone, which listens until this is dropped.
pub trait Microphone: Send {
    /// So many samples of silence are to be put in, in all since the beginning; if that is less than before,
    /// some are taken out. A little at a time, and where it is quiet: the PC's two clocks do not go alike.
    fn shift(&self, samples: i64);
}

/// The sound of one file.
#[derive(Default)]
pub(super) struct Voice {
    held: Vec<Sample>,
    /// Where the next frame is expected.
    end: u64,
}

fn whole(data: Vec<u8>, time: u64) -> Sample {
    Sample { time, key: true, data }
}

impl Voice {
    /// A frame that belongs at `at`, which may be before the file. `even`: its times are as steady as those of
    /// the file, but for what [`Microphone::shift`] puts right. What is given is how far off it is.
    pub fn takes(&mut self, at: i64, data: Vec<u8>, even: bool) -> i64 {
        let frame = FRAME as i64;
        let most = if even { frame } else { frame / 2 };
        let off = |voice: &Self| at - voice.end as i64;
        if off(self) < -most {
            // It is there twice.
            return off(self);
        }
        // A file begins with its sound: what is not there from the first moment has silence before it.
        let first = self.end == 0;
        if off(self) > most || (first && off(self) > OFF) {
            (0..((off(self) + frame / 2) / frame).max(1)).for_each(|_| self.silence());
        }
        let off = off(self);
        // One that stands in the file already cannot be made shorter.
        let moves = (first || !even) && (off > OFF || (off < -OFF && !self.held.is_empty()));
        let time = if moves { at.max(0) as u64 } else { self.end };
        self.held.push(whole(data, time));
        self.end = time + FRAME;
        off
    }

    fn silence(&mut self) {
        self.held.push(whole(SILENCE.into(), self.end));
        self.end += FRAME;
    }

    /// What belongs beside the pictures up to `until`, and where it ends. In [`SECOND`]s.
    pub fn until(&mut self, until: u64) -> (Vec<Sample>, u64) {
        let until = until * RATE / SECOND;
        while self.end + FRAME + LATE <= until {
            self.silence();
        }
        let many = self.held.partition_point(|frame| frame.time < until);
        let rest = self.held.split_off(many);
        let end = rest.first().map_or(self.end, |next| next.time);
        (std::mem::replace(&mut self.held, rest), end)
    }

    /// The sound of the next file, which begins at `from` of this one.
    pub fn next(&mut self, from: u64) -> Self {
        let from = (from * RATE / SECOND) as i64;
        let mut next = Self::default();
        for frame in self.held.drain(..) {
            next.takes(frame.time as i64 - from, frame.data, false);
        }
        next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(frames: &[i64], even: bool) -> (Voice, Vec<(u64, usize)>) {
        let mut voice = Voice::default();
        for at in frames {
            voice.takes(*at, vec![9; 300], even);
        }
        let there = voice.held.iter().map(|f| (f.time, f.data.len())).collect();
        (voice, there)
    }

    #[test]
    fn a_frame_lies_where_it_was_heard() {
        // Before the film, and nearly.
        assert_eq!(voice(&[-5000, -600, -400], false).1, [(0, 300)]);
        // A little off is nothing; more is put right at once, in both directions.
        assert_eq!(voice(&[0, 1100, 2150, 3000], false).1, [(0, 300), (1024, 300), (2150, 300), (3000, 300)]);
        // For the PC's microphone that is done in the sound itself.
        assert_eq!(voice(&[0, 1100, 2150, 3000], true).1, [(0, 300), (1024, 300), (2048, 300), (3072, 300)]);
        // A gap, and one that is there twice.
        let silence = |from: u64| (0..3).map(move |n| (from + n * 1024, 4));
        let with_gap: Vec<_> = [(0, 300)].into_iter().chain(silence(1024)).chain([(4200, 300), (5224, 300)]).collect();
        assert_eq!(voice(&[0, 4200, 4250, 5230], false).1, with_gap);
    }

    #[test]
    fn each_file_gets_its_own_sound() {
        let (mut voice, _) = voice(&[0, 1024, 2048, 3072, 4096], false);
        // 2.5 frames.
        let (first, end) = voice.until(4800);
        assert_eq!((first.len(), first[2].time, end), (3, 2048, 3072));
        let next = voice.next(4800);
        let held: Vec<_> = next.held.iter().map(|f| (f.time, f.data.len())).collect();
        assert_eq!(held, [(0, 4), (512, 300), (1536, 300)]);
        // None comes any more: silence, but for the last second, in which it may still come.
        let mut next = next;
        assert_eq!(next.until(2 * SECOND).0.len(), 3 + 44);
        assert!(next.end > RATE - 1024 && next.end <= RATE);
    }
}

//! What a PC app can be shown in words instead of a picture.

/// Everything Tether can say in the picture. The people in a call can read it too.
/// The camera part has one line of its own, see [`own_words`](crate::own_words).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Words {
    Starting,
    NotReachable,
    Tap,
    Off,
    InUse,
    Reconnecting,
    NotSetUp,
    OffHere,
    TooHot,
    Failed,
    Black,
    Broken,
}

impl Words {
    /// In the order of the enum: a word's place here is its byte.
    pub const ALL: [Words; 12] = [
        Words::Starting,
        Words::NotReachable,
        Words::Tap,
        Words::Off,
        Words::InUse,
        Words::Reconnecting,
        Words::NotSetUp,
        Words::OffHere,
        Words::TooHot,
        Words::Failed,
        Words::Black,
        Words::Broken,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Words::Starting => "Starting the phone's camera...",
            Words::NotReachable => "Phone not reachable",
            Words::Tap => "Tap the notice on your phone",
            Words::Off => "Camera is off on the phone",
            Words::InUse => "The phone's camera is in use",
            Words::Reconnecting => "Reconnecting...",
            Words::NotSetUp => "Turn on \"PC camera\" in Tether on your phone",
            Words::OffHere => "The camera is off in Tether on this PC",
            Words::TooHot => "The phone is too hot. The camera comes back when it is cooler",
            Words::Failed => "The camera did not start. Open Tether on your phone",
            Words::Black => "Check the camera switch on the phone",
            Words::Broken => "This PC cannot show the video",
        }
    }

    /// From 1: 0 stands for "no words".
    pub fn byte(self) -> u8 {
        self as u8 + 1
    }

    pub fn from_byte(byte: u8) -> Option<Words> {
        Words::ALL.get(usize::from(byte.checked_sub(1)?)).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_go_over_as_one_byte() {
        for (i, words) in Words::ALL.into_iter().enumerate() {
            assert_eq!(words.byte(), i as u8 + 1);
            assert_eq!(Words::from_byte(words.byte()), Some(words));
            assert!(!words.text().is_empty());
        }
        assert_eq!((Words::from_byte(0), Words::from_byte(Words::ALL.len() as u8 + 1)), (None, None));
    }
}

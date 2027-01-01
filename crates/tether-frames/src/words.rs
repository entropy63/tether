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

    /// For a phone. A new line where the picture has one.
    fn text(self) -> &'static str {
        match self {
            Words::Starting => "Connecting to your phone",
            Words::NotReachable => "Phone not reachable",
            Words::Tap => "Tap the notice on your phone",
            Words::Off => "Camera is off on your phone",
            Words::InUse => "Your phone's camera is in use",
            Words::Reconnecting => "Reconnecting...",
            Words::NotSetUp => "Turn on PC camera\nin Tether on your phone",
            Words::OffHere => "Camera is off in Tether on this PC",
            Words::TooHot => "Your phone is too hot.\nThe camera comes back when it is cooler",
            Words::Failed => "The camera did not start.\nOpen Tether on your phone",
            Words::Black => "Check the camera switch on your phone",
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

/// Those words about the device that is the camera.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Say {
    pub words: Words,
    pub tablet: bool,
}

impl Say {
    pub fn text(self) -> String {
        let text = self.words.text();
        if self.tablet {
            text.replace("phone", "tablet").replace("Phone", "Tablet")
        } else {
            text.into()
        }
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
            let (phone, tablet) = (Say { words, tablet: false }.text(), Say { words, tablet: true }.text());
            assert!(!phone.is_empty() && !tablet.to_lowercase().contains("phone"), "{tablet}");
        }
        let say = Say { words: Words::NotReachable, tablet: true };
        assert_eq!(say.text(), "Tablet not reachable");
        assert_eq!((Words::from_byte(0), Words::from_byte(Words::ALL.len() as u8 + 1)), (None, None));
    }
}

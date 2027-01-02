//! What goes between Tether and its second process, besides the phone's own packets: see
//! [`super::parent`] and [`super::child`].

use std::io::{self, Read};

use tether_frames::{Ask, Say, Words, HELLO};
use tether_link::camera::{Packet, MAX_PICTURE};

// Bodies of these kinds go in. The phone's packets count from 1, and get more with time.
const SAY: u8 = 100;
const START: u8 = 101;
const PEEK: u8 = 102;
const WATCH: u8 = 103;
// And these come out: the kind, 4 bytes of length, the body.
pub const KEY_PLEASE: u8 = b'k';
/// A JPEG of what the app gets.
pub const PREVIEW: u8 = b'j';
/// Two bytes, little-endian: how many lines the video has, as soon as it has others.
pub const LINES: u8 = b'l';

/// What Tether tells the second process.
#[derive(Debug, PartialEq)]
pub enum Order {
    /// Once, and first: the pipe to the app, as a handle of the second process, and what it asks.
    Start {
        pipe: u64,
        ask: Ask,
    },
    /// In its place: nobody but the pages is to see the video.
    Watch(Ask),
    Say(Option<Say>),
    /// A [`PREVIEW`] of each picture for the next second, and of the words that stand there if none was
    /// made of them yet. `again`: also if it was.
    Peek {
        again: bool,
    },
    Packet(Packet),
}

impl Order {
    pub fn to_bytes(&self) -> Vec<u8> {
        let (kind, body) = match self {
            Order::Packet(packet) => return packet.to_bytes(),
            Order::Say(say) => {
                let (words, tablet) = say.map_or((0, 0), |say| (say.words.byte(), u8::from(say.tablet)));
                (SAY, vec![words, tablet])
            }
            Order::Peek { again } => (PEEK, vec![u8::from(*again)]),
            Order::Watch(ask) => (WATCH, ask.to_bytes().to_vec()),
            Order::Start { pipe, ask } => (START, [&pipe.to_le_bytes()[..], &ask.to_bytes()].concat()),
        };
        let mut out = (body.len() as u32).to_be_bytes().to_vec();
        out.push(kind);
        out.extend(body);
        out
    }

    /// The next one. `None`: the input has ended between two of them.
    pub fn read(from: &mut impl Read) -> io::Result<Option<Order>> {
        let mut head = [0; 5];
        if from.read(&mut head[..1])? == 0 {
            return Ok(None);
        }
        from.read_exact(&mut head[1..])?;
        let (length, kind) = (u32::from_be_bytes([head[0], head[1], head[2], head[3]]) as usize, head[4]);
        let odd = || io::Error::from(io::ErrorKind::InvalidData);
        let fits = match kind {
            SAY => length == 2,
            START => length == 8 + HELLO,
            PEEK => length == 1,
            WATCH => length == HELLO,
            _ => length <= MAX_PICTURE,
        };
        if !fits {
            return Err(odd());
        }
        let mut body = vec![0; length];
        from.read_exact(&mut body)?;
        let order = match (kind, &body[..]) {
            (SAY, &[0, 0]) => Some(Order::Say(None)),
            (SAY, &[words, tablet @ 0..=1]) => {
                Words::from_byte(words).map(|words| Order::Say(Some(Say { words, tablet: tablet == 1 })))
            }
            (PEEK, &[again @ 0..=1]) => Some(Order::Peek { again: again == 1 }),
            (WATCH, body) => body.try_into().ok().and_then(Ask::from_bytes).map(Order::Watch),
            (START, body) => {
                let (pipe, ask) = body.split_at(8);
                let pipe = pipe.try_into().map(u64::from_le_bytes).ok();
                let ask = ask.try_into().ok().and_then(Ask::from_bytes);
                pipe.zip(ask).map(|(pipe, ask)| Order::Start { pipe, ask })
            }
            (kind, body) => Packet::from_parts(kind, body).map(Order::Packet),
        };
        order.map(Some).ok_or_else(odd)
    }
}

#[cfg(test)]
mod tests {
    use tether_frames::{Size, FPS};

    use super::*;

    #[test]
    fn orders_come_over_and_odd_ones_do_not() {
        let all = [
            Order::Start { pipe: 0x1234, ask: Ask { size: Size::P2160, fps: FPS } },
            Order::Watch(Ask { size: Size::P360, fps: 60 }),
            Order::Say(None),
            Order::Peek { again: true },
            Order::Say(Some(Say { words: Words::Broken, tablet: true })),
            Order::Packet(Packet::Look { turn: 3, front: true, warm: 0 }),
            Order::Packet(Packet::Picture { key: true, data: vec![1; 1000] }),
        ];
        let bytes: Vec<u8> = all.iter().flat_map(Order::to_bytes).collect();
        let mut from = &bytes[..];
        for order in &all {
            assert_eq!(Order::read(&mut from).unwrap().as_ref(), Some(order));
        }
        assert_eq!(Order::read(&mut from).unwrap(), None);
        for odd in [
            vec![0, 0, 0, 2, SAY, 99, 0],
            vec![0, 0, 0, 2, SAY, 1, 2],
            vec![0, 0, 0, 1, SAY, 1],
            vec![0, 0, 0, 20, START, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
            vec![0, 0, 0, 1, PEEK, 2],
            vec![0, 0, 0, 1, WATCH, 2],
            vec![0, 0, 0, 1, 9, 1],
            vec![1, 0, 0, 0, 2],
            vec![0, 0],
        ] {
            assert!(Order::read(&mut &odd[..]).is_err(), "{odd:?}");
        }
    }
}

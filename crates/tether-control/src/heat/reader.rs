//! The reader's part: it takes one message, and answers with one byte.

use super::{celsius, Cpu, End, Line};

/// All that can be asked.
pub const READ: &[u8] = b"read";
/// The answer when there is no temperature now. Every other byte is degrees.
pub const NONE: u8 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverNo {
    /// Another program is reading just now.
    Busy,
    /// It has to be opened again.
    Broken,
}

/// The driver, opened, with the module in it. There is nothing to choose: it reads one
/// register, [`super::ADDRESS`], and nothing else.
pub trait Driver {
    fn read(&mut self) -> Result<u64, DriverNo>;
}

/// Opens the driver with the first reading, and keeps it until something is wrong with it.
pub struct Thermometer<D, O> {
    cpu: Option<Cpu>,
    open: O,
    driver: Option<D>,
}

impl<D: Driver, O: FnMut() -> Option<D>> Thermometer<D, O> {
    pub fn new(cpu: Option<Cpu>, open: O) -> Self {
        Self { cpu: cpu.filter(Cpu::is_zen), open, driver: None }
    }

    /// `None`: not on this processor, no driver, another program has it, or nonsense.
    pub fn read(&mut self) -> Option<u8> {
        let cpu = self.cpu.as_ref()?;
        if self.driver.is_none() {
            self.driver = (self.open)();
        }
        match self.driver.as_mut()?.read() {
            Ok(raw) => celsius(raw, &cpu.name),
            Err(DriverNo::Busy) => None,
            Err(DriverNo::Broken) => {
                self.driver = None;
                None
            }
        }
    }
}

/// Answer until no more is asked. Anything but [`READ`] ends it.
pub fn attend(line: &mut impl Line, mut read: impl FnMut() -> Option<u8>) -> End {
    let mut room = [0u8; READ.len()];
    loop {
        let Some(length) = line.next(&mut room) else { return End::Closed };
        if room.get(..length) != Some(READ) {
            return End::BadMessage;
        }
        if !line.answer(read().unwrap_or(NONE)) {
            return End::Closed;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const WARM: u64 = (70 * 8) << 21;

    fn zen() -> Option<Cpu> {
        Some(Cpu { vendor: "AuthenticAMD".into(), family: 0x19, name: String::new() })
    }

    /// Asks these, and notes the answers. Deaf after so many.
    struct Asks(Vec<Vec<u8>>, Vec<u8>, usize);

    impl Line for Asks {
        fn next(&mut self, room: &mut [u8]) -> Option<usize> {
            let message = (!self.0.is_empty()).then(|| self.0.remove(0))?;
            room.get_mut(..message.len())?.copy_from_slice(&message);
            Some(message.len())
        }
        fn answer(&mut self, byte: u8) -> bool {
            self.1.push(byte);
            self.1.len() < self.2
        }
    }

    #[test]
    fn it_answers_read_with_degrees_or_none() {
        let mut asks = Asks(vec![READ.into(); 3], vec![], 9);
        let mut values = vec![Some(70), None, Some(71)].into_iter();
        assert_eq!(attend(&mut asks, || values.next().unwrap()), End::Closed);
        assert_eq!(asks.1, [70, NONE, 71]);
        // Nobody hears it: then it reads no more.
        let (mut asks, reads) = (Asks(vec![READ.into(); 3], vec![], 1), Cell::new(0));
        attend(&mut asks, || {
            reads.set(reads.get() + 1);
            None
        });
        assert_eq!(reads.get(), 1);
    }

    #[test]
    fn whatever_else_is_said_ends_it_and_nothing_is_read() {
        for bad in [&b""[..], b"rea", b"Read", b"READ", b"\0\0\0\0", b"read\0", b"read 0x59804", b"write", &[0; 40]] {
            let mut asks = Asks(vec![bad.into(), READ.into()], vec![], 9);
            let end = attend(&mut asks, || panic!("read for {bad:?}"));
            assert!(end == if bad.len() > READ.len() { End::Closed } else { End::BadMessage }, "{bad:?}");
            assert!(asks.1.is_empty());
        }
    }

    struct Fake<'a>(&'a RefCell<Vec<Result<u64, DriverNo>>>);

    impl Driver for Fake<'_> {
        fn read(&mut self) -> Result<u64, DriverNo> {
            self.0.borrow_mut().remove(0)
        }
    }

    #[test]
    fn the_driver_is_opened_once_and_again_only_after_it_broke() {
        let says = RefCell::new(vec![Ok(WARM), Err(DriverNo::Busy), Ok(0), Ok(WARM), Err(DriverNo::Broken), Ok(WARM)]);
        let opened = Cell::new(0);
        let mut heat = Thermometer::new(zen(), || {
            opened.set(opened.get() + 1);
            Some(Fake(&says))
        });
        assert_eq!(opened.get(), 0, "not before it is asked");
        let read = [0; 4].map(|_| heat.read());
        assert_eq!((read, opened.get()), ([Some(70), None, None, Some(70)], 1));
        assert_eq!((heat.read(), heat.read(), opened.get()), (None, Some(70), 2));
    }

    #[test]
    fn without_the_driver_or_on_another_processor_there_is_none() {
        let tries = Cell::new(0);
        let mut heat = Thermometer::new(zen(), || {
            tries.set(tries.get() + 1);
            None::<Fake>
        });
        assert_eq!((heat.read(), heat.read(), tries.get()), (None, None, 2));
        for cpu in [None, Some(Cpu { vendor: "GenuineIntel".into(), family: 6, name: String::new() })] {
            let mut heat = Thermometer::new(cpu, || -> Option<Fake> { panic!("the driver is left alone") });
            assert_eq!(heat.read(), None);
        }
    }
}

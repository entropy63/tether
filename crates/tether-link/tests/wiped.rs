//! A password leaves nothing behind in memory that is given back. Alone in its file: it looks at
//! all memory that this process frees.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use tether_link::downloads::{DownloadsAsk, Password};
use tether_link::frame;
use tether_link::types::{Envelope, Request};

const SECRET: &str = "Open sesame, 4711 times";

static LOOKS: AtomicBool = AtomicBool::new(false);
static LEFT: AtomicUsize = AtomicUsize::new(0);

/// Counts the blocks that are freed with the secret still in them. Growing a block is a new one
/// and a freed one here.
struct Watch;

// SAFETY: all of it is done by the system's own, and a block is read while it is still ours.
unsafe impl GlobalAlloc for Watch {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // Zeroed, so that there is no old content in it to be found again.
        System.alloc_zeroed(layout)
    }
    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if LOOKS.load(Ordering::SeqCst) {
            let bytes = std::slice::from_raw_parts(block, layout.size());
            if bytes.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()) {
                LEFT.fetch_add(1, Ordering::SeqCst);
            }
        }
        System.dealloc(block, layout);
    }
}

#[global_allocator]
static WATCH: Watch = Watch;

/// How many blocks with the secret were freed meanwhile.
fn left(work: impl FnOnce()) -> usize {
    LEFT.store(0, Ordering::SeqCst);
    LOOKS.store(true, Ordering::SeqCst);
    work();
    LOOKS.store(false, Ordering::SeqCst);
    LEFT.load(Ordering::SeqCst)
}

#[test]
fn a_password_is_wiped_wherever_the_message_was() {
    assert_eq!(left(|| drop(SECRET.to_string())), 1, "it would be seen");
    // Every length, so that the message also grows right behind the password.
    let mut wire = [0u8; 2048];
    for more in 0..600 {
        let found = left(|| {
            let mut text = String::with_capacity(SECRET.len() + more);
            text.push_str(SECRET);
            text.extend(std::iter::repeat_n('x', more));
            let ask = DownloadsAsk::Unpack { id: "id-1".into(), delete: true, password: Some(Password::new(text)) };
            frame::write(&mut &mut wire[..], &Envelope { seq: 7, body: Request::Downloads { ask } }).unwrap();
        });
        assert_eq!(found, 0, "sent with {more} more");
        let found = left(|| {
            let came: Envelope<Request> = frame::read(&mut &wire[..]).unwrap();
            let Request::Downloads { ask: DownloadsAsk::Unpack { password: Some(password), .. } } = came.body else {
                panic!("something else came")
            };
            assert_eq!(password.text().len(), SECRET.len() + more);
        });
        assert_eq!(found, 0, "received with {more} more");
    }
}

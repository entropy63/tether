//! "Match phone": the monitor has the phone's shape while the phone shows it in full; and "PC
//! resolution": it has a size that Windows lists while the phone shows it at all. The rules are
//! in [`tether_control::shape`]; here are the switch, and the second Tether process that changes
//! the monitor and puts it back.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use tauri::{AppHandle, Manager};
use tether_control::shape::{Lease, Shaper, Wish};
use tether_link::screen::{ScreenAsk, ScreenSizes, ShapeNow};
use tether_link::CommandError;

/// Starts the program as the second process.
pub const FLAG: &str = "--hold-shape";
/// Run by the uninstaller: the monitor back, and what Tether added to the driver's list out.
pub const LEAVE_FLAG: &str = "--forget-shapes";
/// In the folder of everything that is for this PC only.
const NOTE: &str = "phone-shape.json";

/// Tablets that stand may have their shape too. `false`, should monitors not show desktops that
/// narrow: then they are not told of it, and get the picture as it is.
pub const UPRIGHT: bool = true;

/// The switch, as saved. Off until the person turns it on.
static ALLOWED: AtomicBool = AtomicBool::new(false);

pub fn allowed() -> bool {
    ALLOWED.load(Ordering::SeqCst)
}

/// Turned off, a monitor that has a phone's shape gets its own back at once.
pub fn set_allowed(app: &AppHandle, on: bool) {
    ALLOWED.store(on, Ordering::SeqCst);
    if !on {
        back(app);
    }
}

/// Whether phones may ask for their shape; `None` when no monitor here can take one.
pub fn option(app: &AppHandle) -> Option<bool> {
    app.try_state::<Shaper>().filter(|s| s.possible()).map(|_| allowed())
}

/// Whether phones may ask for another size, which needs nothing special of the PC. Asks
/// Windows nothing.
pub fn size_option(app: &AppHandle) -> Option<bool> {
    app.try_state::<Shaper>().map(|_| allowed())
}

/// The sizes one of the screens can be given.
pub fn sizes(app: &AppHandle, screen: Option<u32>) -> Option<ScreenSizes> {
    app.try_state::<Shaper>().map(|shaper| shaper.sizes(corner(screen)))
}

/// What Windows did not put back, in words for the person here.
pub fn leftover(app: &AppHandle) -> Option<String> {
    app.try_state::<Shaper>()?.leftover().map(|left| left.sentence())
}

/// The screen that has the size a phone set, if there are more than one.
pub fn set_on(app: &AppHandle) -> Option<String> {
    app.try_state::<Shaper>()?.set_on()
}

/// They leave it as it is.
pub fn leave_it(app: &AppHandle) {
    if let Some(shaper) = app.try_state::<Shaper>() {
        shaper.leave_it();
    }
}

/// A monitor that is not there now gets its scale and HDR when it is.
pub fn waits(app: &AppHandle) -> bool {
    app.try_state::<Shaper>().is_some_and(|s| s.waits())
}

/// The screens have changed, by whoever's doing.
pub fn look_again(app: &AppHandle) {
    if let Some(shaper) = app.try_state::<Shaper>() {
        shaper.look_again();
    }
}

/// Called once at start-up: a monitor left in a phone's shape goes back now.
pub fn start(app: &AppHandle, local: &Path, on: bool) {
    ALLOWED.store(on, Ordering::SeqCst);
    #[cfg(windows)]
    {
        use std::sync::Arc;

        let launch = || {
            let mut command = std::process::Command::new(std::env::current_exe()?);
            command.arg(FLAG);
            Ok(command)
        };
        let for_bar = app.clone();
        let told = move |how| crate::screen::shape_is(&for_bar, how);
        let (screens, file) = (Arc::new(tether_control::screens::Screens), local.join(NOTE));
        app.manage(Shaper::new(screens, launch, told, file, Default::default()));
        crate::screen::listen(app);
    }
    #[cfg(not(windows))]
    let _ = (app, local);
}

/// Where that screen, or the main one, is on the desktop: its upper left corner.
fn corner(screen: Option<u32>) -> (i32, i32) {
    #[cfg(windows)]
    return tether_win::screen::corner(screen);
    #[cfg(not(windows))]
    {
        let _ = screen;
        (0, 0)
    }
}

/// The shape or the size for this viewing, before anything of the screen is looked at.
pub fn take(app: &AppHandle, ask: &ScreenAsk) -> (Option<ShapeNow>, Option<Lease>) {
    let wish = ask.shape.map(Wish::Phone).or(ask.size.map(Wish::Size)).filter(|_| allowed());
    let (Some(wish), Some(shaper)) = (wish, app.try_state::<Shaper>()) else {
        return (None, None);
    };
    let (now, lease) = shaper.ask(corner(ask.screen), wish, ask.over);
    // It can take seconds, and the switch may have been turned off meanwhile.
    if !allowed() {
        shaper.back();
        return (None, None);
    }
    (Some(now), lease)
}

/// Whether a game owns the screen now. Asks Windows only.
pub fn is_owned(app: &AppHandle) -> bool {
    app.try_state::<Shaper>().is_some_and(|s| s.is_owned())
}

/// The viewing that has given the screen at that corner another shape or size.
pub fn viewing(app: &AppHandle, at: (i32, i32)) -> Option<u64> {
    app.try_state::<Shaper>()?.viewing(at)
}

/// A phone sets this display scale for it. False: it is over.
pub fn scaled(app: &AppHandle, at: (i32, i32), percent: u16) -> bool {
    app.try_state::<Shaper>().is_some_and(|s| s.scaled(at, percent))
}

/// This display scale comes back when it is over. False: it is.
pub fn unkept(app: &AppHandle, at: (i32, i32), percent: u16) -> bool {
    app.try_state::<Shaper>().is_some_and(|s| s.unkept(at, percent))
}

/// A scale nobody kept goes back on a screen that has its own size.
pub fn beside(app: &AppHandle, at: (i32, i32), percent: u16, set: &dyn Fn() -> bool) -> bool {
    match app.try_state::<Shaper>() {
        Some(shaper) => shaper.beside(at, percent, set),
        None => set(),
    }
}

/// The phone's answer to the trial.
pub fn keep(app: &AppHandle, keep: bool) -> Result<(), CommandError> {
    let shaper = app.try_state::<Shaper>().ok_or(CommandError::Unavailable)?;
    if shaper.keep(keep) {
        Ok(())
    } else {
        Err(CommandError::Invalid)
    }
}

pub fn back(app: &AppHandle) {
    if let Some(shaper) = app.try_state::<Shaper>() {
        shaper.back();
    }
}

/// The PC is about to sleep, restart or shut down, and Tether was asked for that.
pub fn before_power(app: &AppHandle) {
    if let Some(shaper) = app.try_state::<Shaper>() {
        shaper.before_power();
    }
}

/// Tether is being closed.
pub fn close(app: &AppHandle) {
    if let Some(shaper) = app.try_state::<Shaper>() {
        shaper.close();
    }
}

/// What [`LEAVE_FLAG`] is for. Asks nothing, and is over within five seconds.
#[cfg(windows)]
pub fn leave(folder: &str) {
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        tether_control::screens::leave_all(&Path::new(&local).join(folder).join(NOTE));
    }
}

/// Whether there is anything for "Forget phone shapes".
pub fn has_sizes(app: &AppHandle) -> bool {
    app.try_state::<Shaper>().is_some_and(|s| s.has_sizes())
}

/// False: some of the sizes are still there.
pub fn forget(app: &AppHandle) -> bool {
    app.try_state::<Shaper>().is_none_or(|s| s.forget())
}

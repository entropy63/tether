//! The real PC. Every call here changes or reads this machine, so none of the
//! changing ones is run by any test.

mod adapters;
mod adlx;
pub mod admin;
mod art;
mod audio;
mod black;
pub mod camera_setup;
mod clock;
mod com;
mod display;
mod elevate;
pub mod film;
pub mod firewall;
mod gopeed;
pub mod heat;
mod input;
mod mixer;
pub mod own_window;
mod pad;
mod pipe;
mod policy;
mod power;
mod scale;
pub mod setup;
pub mod shape;
mod shell;
mod signal_window;
mod song;
mod start_menu;
mod stats;

pub use adlx::{report as sizes_report, Driver};
pub use stats::report as stats_report;

use std::sync::Arc;

use tether_link::types::{AudioOutput, Blocked, Key, Mic, Modifier, MouseButton, PadNo, Stats};
use tether_link::{CommandError, Projection};

use crate::admin::{Act, AdminInput};
use crate::gopeed::Gopeed;
use crate::heat::CpuHeat;
use crate::machine::{AppShell, Contact, Machine, Scale, SoundSession};
use crate::net::Adapter;
use crate::pad::{Pad, PadDriver};
use crate::song::SongSource;

pub use adapters::public_network;
pub use art::small_photo;
pub use clock::local_time;
pub use input::run_as_administrator;

/// Every call asks Windows afresh, from whatever thread it is on.
#[derive(Default)]
pub struct SystemMachine {
    /// The mouse, the keyboard and the touch screen go through this. They are the phones'
    /// alone: nothing but [`crate::input`] uses them.
    pub admin: AdminInput,
    /// Nothing until its switch is on.
    pub heat: CpuHeat,
    /// There only while a phone has the screens black.
    black: black::Curtain,
}

impl SystemMachine {
    fn act(&self, act: Act) -> Result<(), CommandError> {
        self.admin.act(act, input::act)
    }
}

/// Log which step Windows refused, by its code only.
fn refused(what: &str, e: windows::core::Error) -> CommandError {
    log::warn!("control: {what} failed, windows code {:#x}", e.code().0);
    CommandError::Failed
}

impl Machine for SystemMachine {
    fn gopeed(&self) -> Option<Arc<dyn Gopeed>> {
        gopeed::OnThisPc::new().map(|g| Arc::new(g) as Arc<dyn Gopeed>)
    }
    fn pc_name(&self) -> String {
        power::computer_name()
    }
    fn adapters(&self) -> Vec<Adapter> {
        adapters::list().into_iter().map(|a| a.adapter).collect()
    }
    fn sleep(&self) -> Result<(), CommandError> {
        power::sleep()
    }
    fn restart(&self) -> Result<(), CommandError> {
        power::shut_down(true)
    }
    fn shut_down(&self) -> Result<(), CommandError> {
        power::shut_down(false)
    }
    fn lock(&self) -> Result<(), CommandError> {
        power::lock()
    }
    fn black(&self) -> Option<bool> {
        Some(self.black.on())
    }
    fn set_black(&self, on: bool) -> Result<(), CommandError> {
        self.black.set(on)
    }
    fn volume(&self) -> Option<(u8, bool)> {
        audio::volume()
    }
    fn set_volume(&self, percent: u8) -> Result<(), CommandError> {
        audio::set_volume(percent)
    }
    fn set_muted(&self, muted: bool) -> Result<(), CommandError> {
        audio::set_muted(muted)
    }
    fn play_pause(&self) -> Result<(), CommandError> {
        audio::media_key(audio::MediaKey::PlayPause)
    }
    fn next_track(&self) -> Result<(), CommandError> {
        audio::media_key(audio::MediaKey::Next)
    }
    fn outputs(&self) -> Vec<AudioOutput> {
        audio::outputs()
    }
    fn set_output(&self, id: &str) -> Result<(), CommandError> {
        policy::set_default(id).map_err(|e| refused("changing the sound output", e))
    }
    fn mic(&self) -> Option<Mic> {
        audio::mic()
    }
    fn set_mic_volume(&self, percent: u8) -> Result<(), CommandError> {
        audio::set_mic_volume(percent)
    }
    fn set_mic_muted(&self, muted: bool) -> Result<(), CommandError> {
        audio::set_mic_muted(muted)
    }
    fn projection(&self) -> Option<Projection> {
        display::current()
    }
    fn set_projection(&self, mode: Projection) -> Result<(), CommandError> {
        display::set(mode)
    }
    fn has_signalrgb(&self) -> bool {
        shell::has_signalrgb()
    }
    fn open_lights_link(&self, link: &str) -> Result<(), CommandError> {
        shell::open_lights_link(link)
    }
    fn has_input(&self) -> bool {
        true
    }
    fn pad_driver(&self) -> PadDriver {
        pad::driver()
    }
    fn plug_pad(&self) -> Result<Box<dyn Pad>, PadNo> {
        pad::plug()
    }
    fn input_blocked(&self, at_pointer: bool) -> Option<Blocked> {
        input::blocked(at_pointer, self.admin.on())
    }
    fn admin_windows(&self) -> bool {
        self.admin.on()
    }
    fn buttons_swapped(&self) -> bool {
        input::swapped()
    }
    fn mouse_button(&self, button: MouseButton, down: bool) -> Result<(), CommandError> {
        self.act(Act::Button { button, down })
    }
    fn modifier(&self, modifier: Modifier, down: bool) -> Result<(), CommandError> {
        self.act(Act::Modifier { modifier, down })
    }
    fn scales(&self) -> Vec<Scale> {
        scale::all()
    }
    fn screen_key(&self, x: i32, y: i32) -> Option<String> {
        shape::key_at(x, y)
    }
    fn set_scale(&self, x: i32, y: i32, percent: u16) -> Result<(), CommandError> {
        scale::set(x, y, percent)
    }
    fn touch(&self, contacts: &[Contact]) -> Result<(), CommandError> {
        self.act(Act::Touch(contacts.to_vec()))
    }
    fn mask_tap(&self) -> Result<(), CommandError> {
        self.act(Act::MaskTap)
    }
    fn mouse_click(&self, button: MouseButton) -> Result<(), CommandError> {
        self.act(Act::Click(button))
    }
    fn mouse_move(&self, dx: i32, dy: i32) -> Result<(), CommandError> {
        self.act(Act::Move { dx, dy })
    }
    fn mouse_wheel(&self, dy: i32) -> Result<(), CommandError> {
        self.act(Act::Wheel(dy))
    }
    fn key(&self, key: Key) -> Result<(), CommandError> {
        self.act(Act::Key(key))
    }
    fn type_text(&self, text: &str) -> Result<(), CommandError> {
        self.act(Act::Text(text.into()))
    }
    fn has_stats(&self) -> bool {
        true
    }
    fn stats(&self) -> Stats {
        stats::read()
    }
    fn cpu_celsius(&self) -> Option<i16> {
        self.heat.look()
    }
    fn has_song(&self) -> bool {
        true
    }
    fn song_source(&self) -> Option<Box<dyn SongSource>> {
        Some(Box::new(song::Players::new()?))
    }
    fn previous_track(&self) -> Result<(), CommandError> {
        audio::media_key(audio::MediaKey::Previous)
    }
    fn has_mixer(&self) -> bool {
        true
    }
    fn has_apps(&self) -> bool {
        true
    }
    fn app_shell(&self) -> Option<Box<dyn AppShell>> {
        Some(Box::new(start_menu::StartMenu::new()))
    }
    fn sound_sessions(&self) -> Vec<SoundSession> {
        mixer::sessions()
    }
    fn set_sound_sessions(&self, app: &str, volume: Option<u8>, muted: Option<bool>) -> Result<(), CommandError> {
        mixer::set(app, volume, muted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::admin::Link;
    use std::sync::{Arc, Mutex};
    use tether_link::types::TouchPhase;

    /// Takes everything down, and nothing is pressed for real.
    #[derive(Clone, Default)]
    struct Down(Arc<Mutex<Vec<Act>>>);

    impl Link for Down {
        fn ask(&mut self, message: &[u8]) -> Option<u8> {
            self.0.lock().unwrap().push(Act::read(message)?);
            Some(1)
        }
    }

    #[test]
    fn with_the_helper_there_nothing_of_the_input_is_done_here() {
        let (pc, down) = (SystemMachine::default(), Down::default());
        assert!(!pc.admin_windows());
        pc.admin.set(Some(Box::new(down.clone())));
        // From here on all of it goes to `down`; without this, nothing below may run.
        assert!(pc.admin_windows());
        let finger = Contact { slot: 0, phase: TouchPhase::Down, x: 1, y: 2 };
        pc.mouse_button(MouseButton::Left, false).unwrap();
        pc.mouse_click(MouseButton::Middle).unwrap();
        pc.mouse_move(0, 0).unwrap();
        pc.mouse_wheel(0).unwrap();
        pc.key(Key::A).unwrap();
        pc.modifier(Modifier::Shift, false).unwrap();
        pc.mask_tap().unwrap();
        pc.type_text("x").unwrap();
        pc.touch(&[finger]).unwrap();
        let all = [
            Act::Button { button: MouseButton::Left, down: false },
            Act::Click(MouseButton::Middle),
            Act::Move { dx: 0, dy: 0 },
            Act::Wheel(0),
            Act::Key(Key::A),
            Act::Modifier { modifier: Modifier::Shift, down: false },
            Act::MaskTap,
            Act::Text("x".into()),
            Act::Touch(vec![finger]),
        ];
        assert!(*down.0.lock().unwrap() == all);
    }
}

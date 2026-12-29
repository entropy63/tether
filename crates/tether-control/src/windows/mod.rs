//! The real PC. Every call here changes or reads this machine, so none of the
//! changing ones is run by any test.

mod adapters;
mod adlx;
mod audio;
mod com;
mod display;
pub mod firewall;
mod input;
mod mixer;
pub mod own_window;
mod pad;
mod policy;
mod power;
mod scale;
pub mod shape;
mod shell;
mod signal_window;
mod start_menu;
mod stats;

pub use adlx::{report as sizes_report, Driver};
pub use stats::report as stats_report;

use tether_link::types::{AudioOutput, Blocked, Key, Mic, Modifier, MouseButton, PadNo, Stats};
use tether_link::{CommandError, Projection};

use crate::machine::{AppShell, Contact, Machine, Scale, SoundSession};
use crate::net::Adapter;
use crate::pad::{Pad, PadDriver};

pub use adapters::public_network;
pub use input::run_as_administrator;

/// Holds nothing: every call asks Windows afresh, from whatever thread it is on.
#[derive(Default)]
pub struct SystemMachine;

/// Log which step Windows refused, by its code only.
fn refused(what: &str, e: windows::core::Error) -> CommandError {
    log::warn!("control: {what} failed, windows code {:#x}", e.code().0);
    CommandError::Failed
}

impl Machine for SystemMachine {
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
        input::blocked(at_pointer)
    }
    fn buttons_swapped(&self) -> bool {
        input::swapped()
    }
    fn mouse_button(&self, button: MouseButton, down: bool) -> Result<(), CommandError> {
        input::button(button, down)
    }
    fn modifier(&self, modifier: Modifier, down: bool) -> Result<(), CommandError> {
        input::modifier(modifier, down)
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
        input::touch(contacts)
    }
    fn mask_tap(&self) -> Result<(), CommandError> {
        input::mask_tap()
    }
    fn mouse_click(&self, button: MouseButton) -> Result<(), CommandError> {
        input::click(button)
    }
    fn mouse_move(&self, dx: i32, dy: i32) -> Result<(), CommandError> {
        input::move_by(dx, dy)
    }
    fn mouse_wheel(&self, dy: i32) -> Result<(), CommandError> {
        input::wheel(dy)
    }
    fn key(&self, key: Key) -> Result<(), CommandError> {
        input::key(key)
    }
    fn type_text(&self, text: &str) -> Result<(), CommandError> {
        input::type_text(text)
    }
    fn has_stats(&self) -> bool {
        true
    }
    fn stats(&self) -> Stats {
        stats::read()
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

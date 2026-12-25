//! TV mode as the person set it up, and what switching it off puts back.

mod common;

use std::time::Duration;

use common::*;
use tether_control::lights::OFF_LINK;
use tether_link::types::{TvLights, TvNote, TvScreen};
use tether_link::{Command, CommandError, Projection};

const RED_ON: &str = "signalrgb://effect/apply/Solid%20Color?color=%23F6000F&-silentlaunch-";

fn settings(screen: TvScreen, lights: TvLights, sound: Option<&str>) -> Command {
    Command::SetTvSettings { screen, lights, sound: sound.map(String::from) }
}
fn tv(on: bool) -> Command {
    Command::SetTvMode { on }
}
fn set(rig: &mut Rig, command: Command) {
    rig.session.run(command).unwrap();
}
/// What was done since the last look.
fn took(rig: &Rig) -> Vec<String> {
    std::mem::take(&mut rig.pc.pc().done)
}

#[test]
fn the_defaults_do_what_tv_mode_did_before() {
    let mut rig = rig();
    let state = rig.session.state().unwrap();
    let settings = state.tv_settings.unwrap();
    assert_eq!((settings.screen, settings.lights, settings.sound), (TvScreen::SecondOnly, TvLights::Off, None));
    set(&mut rig, tv(true));
    assert_eq!(took(&rig), ["screens SecondOnly", OFF_LINK]);
    assert_eq!(rig.session.state().unwrap().tv_mode, Some(true));
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), ["screens Extend", RED_ON]);
    let state = rig.session.state().unwrap();
    assert_eq!((state.tv_mode, state.tv_note), (Some(false), None));
}

#[test]
fn each_screen_choice() {
    let mut rig = rig();
    for (screen, done) in [(TvScreen::Duplicate, "screens Duplicate"), (TvScreen::Extend, "screens Extend")] {
        rig.pc.pc().projection = Some(Projection::PcOnly);
        set(&mut rig, settings(screen, TvLights::Keep, None));
        set(&mut rig, tv(true));
        assert_eq!(rig.session.state().unwrap().tv_mode, Some(true), "{done}");
        set(&mut rig, tv(false));
        assert_eq!(took(&rig), [done, "screens PcOnly"]);
    }
}

#[test]
fn keeping_the_screen_needs_no_second_screen() {
    let mut rig = rig();
    rig.pc.pc().projection = None;
    assert_eq!(rig.refused(tv(true)), CommandError::Unavailable);
    set(&mut rig, settings(TvScreen::Keep, TvLights::Off, None));
    assert_eq!(rig.session.state().unwrap().tv_mode, Some(false));
    set(&mut rig, tv(true));
    assert_eq!(rig.session.state().unwrap().tv_mode, Some(true));
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), [OFF_LINK, RED_ON]);
}

#[test]
fn keeping_the_lights_touches_none_and_the_chosen_color_is_the_pcs() {
    let mut rig = rig();
    set(&mut rig, settings(TvScreen::SecondOnly, TvLights::Keep, None));
    set(&mut rig, tv(true));
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), ["screens SecondOnly", "screens Extend"]);

    rig.controller.set_tv_color("Solid Color", "#112233").unwrap();
    set(&mut rig, settings(TvScreen::SecondOnly, TvLights::Color, None));
    set(&mut rig, tv(true));
    set(&mut rig, tv(false));
    let tv_color = "signalrgb://effect/apply/Solid%20Color?color=%23112233&-silentlaunch-";
    assert_eq!(took(&rig), ["screens SecondOnly", tv_color, "screens Extend", RED_ON]);
}

#[test]
fn lights_that_were_off_stay_off_afterwards() {
    let mut rig = rig();
    set(&mut rig, Command::SetLights { on: false });
    set(&mut rig, tv(true));
    took(&rig);
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), ["screens Extend"]);
    assert_eq!(rig.session.state().unwrap().lights, Some(false));
}

#[test]
fn lights_switched_by_hand_in_between_are_left_alone() {
    let mut rig = rig();
    set(&mut rig, tv(true));
    set(&mut rig, Command::SetLights { on: true });
    set(&mut rig, Command::SetLights { on: false });
    took(&rig);
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), ["screens Extend"]);
}

#[test]
fn the_chosen_output_is_used_and_the_earlier_one_comes_back() {
    let mut rig = rig();
    rig.pc.pc().tv = true;
    set(&mut rig, settings(TvScreen::Keep, TvLights::Keep, Some("tv")));
    set(&mut rig, tv(true));
    assert_eq!(took(&rig), ["output tv"]);
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), ["output speakers"]);
}

#[test]
fn an_output_that_appears_late_is_waited_for() {
    let mut rig = rig();
    rig.pc.pc().tv = true;
    set(&mut rig, settings(TvScreen::Keep, TvLights::Keep, Some("tv")));
    rig.pc.pc().tv = false;
    // Away, it keeps its name and can still be chosen.
    let sound = rig.session.state().unwrap().tv_settings.unwrap().sound.unwrap();
    assert_eq!(sound.name, "TV");
    set(&mut rig, settings(TvScreen::Keep, TvLights::Keep, Some("tv")));
    set(&mut rig, tv(true));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(took(&rig), Vec::<String>::new());
    rig.pc.pc().tv = true;
    wait_until(|| rig.pc.pc().output == "tv");
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), ["output tv", "output speakers"]);
}

#[test]
fn a_missing_output_leaves_the_sound_alone_and_says_so() {
    let mut rig = rig();
    rig.pc.pc().tv = true;
    set(&mut rig, settings(TvScreen::Keep, TvLights::Keep, Some("tv")));
    rig.pc.pc().tv = false;
    set(&mut rig, tv(true));
    wait_until(|| rig.controller.tv_note() == Some(TvNote::SoundMissing));
    assert_eq!(rig.session.state().unwrap().tv_note, Some(TvNote::SoundMissing));
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), Vec::<String>::new());
    assert_eq!(rig.session.state().unwrap().tv_note, None);
}

#[test]
fn switching_off_ends_the_wait_for_the_output() {
    let mut rig = rig();
    rig.pc.pc().tv = true;
    set(&mut rig, settings(TvScreen::Keep, TvLights::Keep, Some("tv")));
    rig.pc.pc().tv = false;
    set(&mut rig, tv(true));
    set(&mut rig, tv(false));
    rig.pc.pc().tv = true;
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(took(&rig), Vec::<String>::new());
}

#[test]
fn an_output_picked_by_hand_in_between_stays() {
    let mut rig = rig();
    rig.pc.pc().tv = true;
    set(&mut rig, settings(TvScreen::Keep, TvLights::Keep, Some("tv")));
    set(&mut rig, tv(true));
    took(&rig);
    // In Windows, not through Tether.
    rig.pc.pc().output = "headphones";
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), Vec::<String>::new());
}

#[test]
fn a_screen_changed_by_hand_is_kept_but_the_sound_still_comes_back() {
    let mut rig = rig();
    rig.pc.pc().tv = true;
    set(&mut rig, settings(TvScreen::SecondOnly, TvLights::Keep, Some("tv")));
    set(&mut rig, tv(true));
    took(&rig);
    rig.pc.pc().projection = Some(Projection::Duplicate);
    assert_eq!(rig.session.state().unwrap().tv_mode, Some(true));
    set(&mut rig, tv(false));
    assert_eq!(took(&rig), ["output speakers"]);
}

#[test]
fn settings_are_checked_and_kept_across_a_restart() {
    let mut rig = rig();
    assert_eq!(rig.refused(settings(TvScreen::Keep, TvLights::Keep, Some("nowhere"))), CommandError::Invalid);
    set(&mut rig, settings(TvScreen::Extend, TvLights::Keep, Some("headphones")));
    let again = controller(&rig.pc, &rig.app, &rig.now, &rig.state_file);
    let kept = again.tv_settings();
    assert_eq!((kept.screen, kept.lights), (TvScreen::Extend, TvLights::Keep));
    assert_eq!(kept.sound.unwrap().id, "headphones");
}

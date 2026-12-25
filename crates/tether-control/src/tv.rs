//! TV mode: the screen, the lights and the sound as the person set them up. Switching
//! it off puts back only what switching it on changed, and only where that is still
//! as TV mode left it.

use tether_link::types::{TvLights, TvNote, TvSettings, TvSound};

use super::*;

impl<M: Machine> Controller<M> {
    /// The sound outputs TV mode can be given.
    pub fn sound_outputs(&self) -> Vec<tether_link::types::AudioOutput> {
        self.inner.machine.outputs()
    }

    pub fn tv_settings(&self) -> TvSettings {
        lock(&self.inner.saved).tv_settings.clone()
    }

    /// Takes effect the next time TV mode is switched on. `sound` is an output
    /// Windows lists now, or the one already chosen.
    pub fn set_tv_settings(&self, screen: TvScreen, lights: TvLights, sound: Option<&str>) -> Result<(), CommandError> {
        let mut saved = lock(&self.inner.saved);
        self.tv_choose(&mut saved, screen, lights, sound)
    }

    pub(super) fn tv_choose(
        &self,
        saved: &mut Saved,
        screen: TvScreen,
        lights: TvLights,
        sound: Option<&str>,
    ) -> Result<(), CommandError> {
        let sound = match sound {
            None => None,
            Some(id) => Some(
                self.inner
                    .machine
                    .outputs()
                    .into_iter()
                    .find(|o| o.id == id)
                    .map(|o| TvSound { id: o.id, name: o.name })
                    .or_else(|| saved.tv_settings.sound.clone().filter(|s| s.id == id))
                    .ok_or(CommandError::Invalid)?,
            ),
        };
        let mut next = saved.clone();
        next.tv_settings = TvSettings { screen, lights, sound };
        self.inner.file.save(&next).map_err(|_| CommandError::Failed)?;
        *saved = next;
        Ok(())
    }

    /// The lights TV mode uses for [`TvLights::Color`].
    pub fn tv_color(&self) -> LightsSetting {
        lock(&self.inner.saved).tv_color.clone().unwrap_or_default()
    }

    /// Typed on this PC only: nothing from a phone goes into a link.
    pub fn set_tv_color(&self, effect: &str, color: &str) -> Result<(), String> {
        let setting = LightsSetting::new(effect, color)?;
        let mut saved = lock(&self.inner.saved);
        let mut next = saved.clone();
        next.tv_color = Some(setting);
        self.inner.file.save(&next).map_err(|_| "Could not save the setting. Is the disk full?".to_string())?;
        *saved = next;
        Ok(())
    }

    pub fn tv_note(&self) -> Option<TvNote> {
        lock(&self.inner.saved).tv_note
    }

    pub(super) fn tv_mode(&self, saved: &mut Saved, on: bool) -> Result<(), CommandError> {
        if on {
            self.tv_on(saved)
        } else {
            self.tv_off(saved)
        }
    }

    fn tv_on(&self, saved: &mut Saved) -> Result<(), CommandError> {
        let machine = &self.inner.machine;
        let settings = saved.tv_settings.clone();
        if !saved.tv_mode {
            saved.forget_tv();
        }
        // First, because a screen that does not switch leaves everything as it was.
        let target = match settings.screen {
            TvScreen::SecondOnly => Some(Projection::SecondOnly),
            TvScreen::Duplicate => Some(Projection::Duplicate),
            TvScreen::Extend => Some(Projection::Extend),
            TvScreen::Keep => None,
        };
        if let Some(target) = target {
            let now = machine.projection().ok_or(CommandError::Unavailable)?;
            if !(saved.tv_screen_set == Some(target) && now == target) {
                machine.set_projection(target)?;
                if saved.tv_screen_set.is_none() {
                    saved.before_tv = Some(now);
                }
                saved.tv_screen_set = Some(target);
            }
        }
        saved.tv_mode = true;
        self.keep(saved);

        // The screen is the main thing: a light or a sound that does not answer
        // does not undo it.
        if machine.has_signalrgb() && settings.lights != TvLights::Keep {
            let color = settings.lights == TvLights::Color;
            let link =
                if color { saved.tv_color.clone().unwrap_or_default().on_link() } else { lights::OFF_LINK.to_string() };
            if saved.tv_lights_set.is_none() {
                saved.before_lights = saved.lights_on;
            }
            if machine.open_lights_link(&link).is_ok() {
                saved.lights_on = Some(color);
                saved.tv_lights_set = Some(color);
                self.keep(saved);
            } else {
                log::warn!("control: TV mode could not change the lights");
            }
        }
        saved.tv_note = None;
        saved.tv_generation += 1;
        if let Some(sound) = settings.sound {
            if !self.tv_sound(saved, &sound.id) {
                self.tv_wait_for(sound.id, saved.tv_generation);
            }
        }
        Ok(())
    }

    /// Switch to the output if it is there. `false`: it is not (yet).
    fn tv_sound(&self, saved: &mut Saved, id: &str) -> bool {
        let machine = &self.inner.machine;
        let outputs = machine.outputs();
        if !outputs.iter().any(|o| o.id == id) {
            return false;
        }
        let current = outputs.into_iter().find(|o| o.current).map(|o| o.id);
        // Already there, by Windows or by hand: then there is nothing to put back.
        if current.as_deref() == Some(id) {
            return true;
        }
        if machine.set_output(id).is_ok() {
            saved.tv_sound_set = Some(id.to_string());
            saved.before_sound = current;
            self.keep(saved);
        } else {
            log::warn!("control: TV mode could not change the sound output");
        }
        true
    }

    /// A TV's sound output appears a moment after its screen does.
    fn tv_wait_for(&self, id: String, generation: u64) {
        let controller = Controller { inner: self.inner.clone() };
        let started = std::thread::Builder::new().name("control-tv".into()).spawn(move || {
            let options = &controller.inner.options;
            let until = Instant::now() + options.tv_sound_wait;
            loop {
                std::thread::sleep(options.tv_sound_step);
                let mut saved = lock(&controller.inner.saved);
                if !saved.tv_mode || saved.tv_generation != generation {
                    return;
                }
                if controller.tv_sound(&mut saved, &id) {
                    return;
                }
                if Instant::now() >= until {
                    log::info!("control: the sound output for TV mode did not appear");
                    saved.tv_note = Some(TvNote::SoundMissing);
                    return;
                }
            }
        });
        if started.is_err() {
            log::warn!("control: could not wait for the TV's sound output");
        }
    }

    fn tv_off(&self, saved: &mut Saved) -> Result<(), CommandError> {
        if !saved.tv_mode {
            return Ok(());
        }
        let machine = &self.inner.machine;
        saved.tv_generation += 1;
        saved.tv_note = None;
        // The sound first: the TV's output goes away with its screen.
        if let (Some(set), Some(before)) = (saved.tv_sound_set.take(), saved.before_sound.take()) {
            let outputs = machine.outputs();
            let untouched = outputs.iter().any(|o| o.current && o.id == set);
            if untouched && outputs.iter().any(|o| o.id == before) && machine.set_output(&before).is_err() {
                log::warn!("control: the earlier sound output did not come back");
            }
        }
        if let Some(set) = saved.tv_screen_set {
            if machine.projection().is_none_or(|now| now == set) {
                if let Err(e) = machine.set_projection(saved.before_tv.unwrap_or(Projection::Extend)) {
                    // With the second screen gone there is nothing to switch back.
                    if machine.projection().is_some() {
                        self.keep(saved);
                        return Err(e);
                    }
                }
            }
        }
        if let Some(set) = saved.tv_lights_set {
            // Lights Tether never set are taken to have been on. Off before and off
            // in TV mode: nothing to do.
            let before = saved.before_lights.unwrap_or(true);
            if machine.has_signalrgb() && (before || set) && self.lights(saved, before).is_err() {
                log::warn!("control: TV mode could not put the lights back");
            }
        }
        saved.tv_mode = false;
        saved.forget_tv();
        self.keep(saved);
        Ok(())
    }

    /// The screens are no longer as TV mode left them (Win+P, or a command): the
    /// person's choice stands. With nothing else to put back, TV mode is over.
    pub(super) fn tv_screen_changed(&self, saved: &mut Saved, now: Projection) {
        if !saved.tv_mode || saved.tv_screen_set.is_none_or(|set| set == now) {
            return;
        }
        saved.tv_screen_set = None;
        saved.before_tv = None;
        if saved.tv_sound_set.is_none() {
            saved.tv_mode = false;
            saved.tv_note = None;
            saved.forget_tv();
        }
        self.keep(saved);
    }
}

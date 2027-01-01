//! The little the controller remembers across restarts, in its own small file.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tether_link::types::{TvNote, TvSettings};
use tether_link::{Fingerprint, Projection};

use crate::lights::LightsSetting;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Saved {
    pub tv_mode: bool,
    /// The projection TV mode goes back to.
    pub before_tv: Option<Projection>,
    /// What TV mode does when switched on.
    pub tv_settings: TvSettings,
    /// The lights TV mode uses when it is to show a color.
    pub tv_color: Option<LightsSetting>,
    /// What TV mode changed and to what, so that only that is put back.
    pub tv_screen_set: Option<Projection>,
    pub tv_lights_set: Option<bool>,
    pub before_lights: Option<bool>,
    pub tv_sound_set: Option<String>,
    pub before_sound: Option<String>,
    #[serde(skip)]
    pub tv_note: Option<TvNote>,
    /// Counts TV mode's switches, so that an old wait for the sound gives up.
    #[serde(skip)]
    pub tv_generation: u64,
    /// The lights as Tether last set them; `None` if it never did.
    pub lights_on: Option<bool>,
    /// The person's choice for "lights on"; `None` keeps the default.
    pub lights: Option<LightsSetting>,
    /// Phones that have reported their media sound, so the controls stay shown
    /// while they are away.
    pub phone_sound: Vec<Fingerprint>,
}

impl Saved {
    pub fn lights_setting(&self) -> LightsSetting {
        self.lights.clone().unwrap_or_default()
    }

    /// Nothing is left to put back.
    pub fn forget_tv(&mut self) {
        self.before_tv = None;
        self.tv_screen_set = None;
        self.tv_lights_set = None;
        self.before_lights = None;
        self.tv_sound_set = None;
        self.before_sound = None;
    }
}

pub struct SavedFile {
    path: PathBuf,
}

impl SavedFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// A missing or damaged file starts afresh. A hand-edited lights setting that
    /// breaks the rules is dropped.
    pub fn load(&self) -> Saved {
        let mut saved: Saved =
            fs::read(&self.path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        let checked = |l: LightsSetting| LightsSetting::new(&l.effect, &l.color).ok();
        saved.lights = saved.lights.and_then(checked);
        saved.tv_color = saved.tv_color.and_then(checked);
        // TV mode switched on by an earlier version: it changed the screen and the lights.
        if saved.tv_mode && saved.tv_screen_set.is_none() && saved.before_tv.is_some() {
            saved.tv_screen_set = Some(Projection::SecondOnly);
            saved.tv_lights_set = Some(false);
        }
        saved
    }

    pub fn save(&self, saved: &Saved) -> std::io::Result<()> {
        write_whole(&self.path, saved)
    }
}

/// Either the old file or the whole new one is there, whatever happens meanwhile.
pub fn write_whole(path: &Path, saved: &impl Serialize) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let json = serde_json::to_vec_pretty(saved).map_err(std::io::Error::other)?;
    {
        let mut file = File::create(&tmp)?;
        file.write_all(&json)?;
        file.sync_all()?;
    }
    fs::rename(&tmp, path)
}

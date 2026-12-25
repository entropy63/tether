//! The little the controller remembers across restarts, in its own small file.

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tether_link::{Fingerprint, Projection};

use crate::lights::LightsSetting;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct Saved {
    pub tv_mode: bool,
    /// The projection TV mode goes back to.
    pub before_tv: Option<Projection>,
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
        saved.lights = saved.lights.and_then(|l| LightsSetting::new(&l.effect, &l.color).ok());
        saved
    }

    pub fn save(&self, saved: &Saved) -> std::io::Result<()> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("tmp");
        let json = serde_json::to_vec_pretty(saved).map_err(std::io::Error::other)?;
        {
            let mut file = File::create(&tmp)?;
            file.write_all(&json)?;
            file.sync_all()?;
        }
        fs::rename(&tmp, &self.path)
    }
}

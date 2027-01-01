//! A name and values from outside, checked against the list.

use serde_json::{Map, Value as Json};

use crate::list::{find, Action, Field, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Power {
    Lock,
    Sleep,
    Restart,
    ShutDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimerThen {
    Sleep,
    ShutDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKey {
    PlayPause,
    Next,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneKey {
    PlayPause,
    Next,
    Previous,
}

/// One action with its values. All of them are within the limits of the list.
#[derive(Clone, PartialEq, Eq)]
pub enum Call {
    PcStatus,
    SetVolume { percent: Option<u8>, muted: Option<bool> },
    SetMic { percent: Option<u8>, muted: Option<bool> },
    SetOutput { id: String },
    SetAppVolume { id: String, percent: Option<u8>, muted: Option<bool> },
    Media(MediaKey),
    ListApps { name: Option<String> },
    OpenApp { id: String },
    SetDisplayScale { percent: Option<u16>, screen: Option<String>, keep: bool },
    SetTvMode { on: bool },
    SetLights { on: bool },
    PhoneStatus,
    RingPhone,
    StopRinging,
    PhoneMedia { key: Option<PhoneKey>, percent: Option<u8>, muted: Option<bool> },
    SendFile { path: String },
    Power(Power),
    SetTimer { minutes: u32, then: TimerThen },
    CancelTimer,
    SearchClipboard { text: Option<String>, most: u32 },
    ReadClipboardItem { id: String },
}

/// Never prints a path, or what is looked for in the clipboard history.
impl std::fmt::Debug for Call {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Call {}", self.id())
    }
}

/// Why a call is not one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// There is no such action.
    Unknown,
    /// A value is missing, too many, or outside its limits: what is wrong, in words.
    Value(String),
}

/// The values of one call after the check.
struct Checked<'a>(&'a Map<String, Json>);

impl Checked<'_> {
    fn text(&self, name: &str) -> Option<String> {
        self.0.get(name).and_then(Json::as_str).map(str::to_owned)
    }
    fn number(&self, name: &str) -> Option<u32> {
        self.0.get(name).and_then(Json::as_u64).and_then(|n| u32::try_from(n).ok())
    }
    fn percent(&self) -> Option<u8> {
        self.number("percent").and_then(|n| u8::try_from(n).ok())
    }
    fn flag(&self, name: &str) -> Option<bool> {
        self.0.get(name).and_then(Json::as_bool)
    }
    fn is(&self, name: &str, word: &str) -> bool {
        self.0.get(name).and_then(Json::as_str) == Some(word)
    }
}

fn fits(field: &Field, value: &Json) -> Result<(), String> {
    let name = field.name;
    match field.value {
        Value::Number { from, to } => {
            let fine = value.as_u64().is_some_and(|n| (u64::from(from)..=u64::from(to)).contains(&n));
            fine.then_some(()).ok_or_else(|| format!("{name} has to be a whole number from {from} to {to}."))
        }
        Value::Flag => value.is_boolean().then_some(()).ok_or_else(|| format!("{name} has to be true or false.")),
        Value::Word(words) => {
            let fine = value.as_str().is_some_and(|v| words.contains(&v));
            fine.then_some(()).ok_or_else(|| format!("{name} has to be one of: {}.", words.join(", ")))
        }
        Value::Text { most } => {
            let text = value.as_str().ok_or_else(|| format!("{name} has to be a text."))?;
            if text.is_empty() {
                Err(format!("{name} is empty."))
            } else if text.chars().count() > most {
                Err(format!("{name} is too long: at most {most} characters."))
            } else if text.chars().any(char::is_control) {
                Err(format!("{name} has a character in it that cannot be used."))
            } else {
                Ok(())
            }
        }
    }
}

fn check<'a>(action: &Action, values: &'a Map<String, Json>) -> Result<Checked<'a>, String> {
    // The name that is wrong is not repeated: it comes from outside.
    if values.keys().any(|k| !action.fields.iter().any(|f| f.name == k)) {
        return Err(match action.fields {
            [] => format!("{} takes no values.", action.id),
            fields => {
                let names: Vec<&str> = fields.iter().map(|f| f.name).collect();
                format!("{} takes only: {}.", action.id, names.join(", "))
            }
        });
    }
    for field in action.fields {
        match values.get(field.name) {
            Some(value) => fits(field, value)?,
            None if field.needed => return Err(format!("{} is missing.", field.name)),
            None => {}
        }
    }
    Ok(Checked(values))
}

impl Call {
    pub fn read(id: &str, values: &Map<String, Json>) -> Result<Call, Refused> {
        let action = find(id).ok_or(Refused::Unknown)?;
        let v = check(action, values).map_err(Refused::Value)?;
        let lost = || Refused::Value("A value is missing.".into());
        // Every value may be left out, but not all of them.
        let one_of = |names: &str, there: bool| {
            there.then_some(()).ok_or_else(|| Refused::Value(format!("Give at least one of: {names}.")))
        };
        let (percent, muted) = (v.percent(), v.flag("muted"));
        let loud = percent.is_some() || muted.is_some();
        Ok(match action.id {
            "pc_status" => Call::PcStatus,
            "set_volume" => {
                one_of("percent, muted", loud)?;
                Call::SetVolume { percent, muted }
            }
            "set_mic" => {
                one_of("percent, muted", loud)?;
                Call::SetMic { percent, muted }
            }
            "set_output" => Call::SetOutput { id: v.text("id").ok_or_else(lost)? },
            "set_app_volume" => {
                one_of("percent, muted", loud)?;
                Call::SetAppVolume { id: v.text("id").ok_or_else(lost)?, percent, muted }
            }
            "media" => Call::Media(if v.is("key", "next") { MediaKey::Next } else { MediaKey::PlayPause }),
            "list_apps" => Call::ListApps { name: v.text("name") },
            "open_app" => Call::OpenApp { id: v.text("id").ok_or_else(lost)? },
            "set_display_scale" => {
                let percent = v.number("percent").and_then(|n| u16::try_from(n).ok());
                let keep = v.flag("keep") == Some(true);
                one_of("percent, keep", percent.is_some() || keep)?;
                Call::SetDisplayScale { percent, screen: v.text("screen"), keep }
            }
            "set_tv_mode" => Call::SetTvMode { on: v.flag("on").ok_or_else(lost)? },
            "set_lights" => Call::SetLights { on: v.flag("on").ok_or_else(lost)? },
            "phone_status" => Call::PhoneStatus,
            "ring_phone" => Call::RingPhone,
            "stop_ringing" => Call::StopRinging,
            "phone_media" => {
                let key = v.text("key").map(|k| match k.as_str() {
                    "next" => PhoneKey::Next,
                    "previous" => PhoneKey::Previous,
                    _ => PhoneKey::PlayPause,
                });
                one_of("key, percent, muted", key.is_some() || loud)?;
                Call::PhoneMedia { key, percent, muted }
            }
            "send_file_to_phone" => Call::SendFile { path: v.text("path").ok_or_else(lost)? },
            "power" => Call::Power(match v.text("do").ok_or_else(lost)?.as_str() {
                "lock" => Power::Lock,
                "sleep" => Power::Sleep,
                "restart" => Power::Restart,
                "shut_down" => Power::ShutDown,
                _ => return Err(lost()),
            }),
            "set_timer" => Call::SetTimer {
                minutes: v.number("minutes").ok_or_else(lost)?,
                then: if v.is("then", "shut_down") { TimerThen::ShutDown } else { TimerThen::Sleep },
            },
            "cancel_timer" => Call::CancelTimer,
            "search_clipboard" => Call::SearchClipboard {
                text: v.text("text"),
                most: v.number("most").unwrap_or(crate::MAX_CLIPBOARD_ENTRIES),
            },
            "read_clipboard_item" => Call::ReadClipboardItem { id: v.text("id").ok_or_else(lost)? },
            _ => return Err(Refused::Unknown),
        })
    }

    /// The name of its action in the list.
    pub fn id(&self) -> &'static str {
        match self {
            Call::PcStatus => "pc_status",
            Call::SetVolume { .. } => "set_volume",
            Call::SetMic { .. } => "set_mic",
            Call::SetOutput { .. } => "set_output",
            Call::SetAppVolume { .. } => "set_app_volume",
            Call::Media(_) => "media",
            Call::ListApps { .. } => "list_apps",
            Call::OpenApp { .. } => "open_app",
            Call::SetDisplayScale { .. } => "set_display_scale",
            Call::SetTvMode { .. } => "set_tv_mode",
            Call::SetLights { .. } => "set_lights",
            Call::PhoneStatus => "phone_status",
            Call::RingPhone => "ring_phone",
            Call::StopRinging => "stop_ringing",
            Call::PhoneMedia { .. } => "phone_media",
            Call::SendFile { .. } => "send_file_to_phone",
            Call::Power(_) => "power",
            Call::SetTimer { .. } => "set_timer",
            Call::CancelTimer => "cancel_timer",
            Call::SearchClipboard { .. } => "search_clipboard",
            Call::ReadClipboardItem { .. } => "read_clipboard_item",
        }
    }
}

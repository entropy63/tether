//! What to write to Explorer's `DisabledHotkeys` to take Win+V over and to give it
//! back. Free of Windows calls, so that it is tested on any OS.
//!
//! The value is a list of letters, one for each Win+letter that Explorer leaves alone.

/// What Tether remembers about its own change.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    /// Tether added a V to a value that was already there.
    Added,
    /// The value did not exist: Tether made it.
    Created,
}

impl Marker {
    pub fn to_u32(self) -> u32 {
        match self {
            Marker::Added => 1,
            Marker::Created => 2,
        }
    }

    pub fn from_u32(v: u32) -> Option<Self> {
        match v {
            1 => Some(Marker::Added),
            2 => Some(Marker::Created),
            _ => None,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Value {
    Keep,
    Set(String),
    Delete,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Change {
    pub value: Value,
    /// What to remember afterwards.
    pub marker: Option<Marker>,
}

pub fn enable(old: Option<&str>, marker: Option<Marker>) -> Change {
    let letters = old.unwrap_or_default();
    if letters.contains(['V', 'v']) {
        // Already off: ours from before, or the person's own.
        return Change { value: Value::Keep, marker };
    }
    let marker = if old.is_some() { Marker::Added } else { Marker::Created };
    Change { value: Value::Set(format!("{letters}V")), marker: Some(marker) }
}

pub fn disable(old: Option<&str>, marker: Option<Marker>) -> Change {
    let keep = Change { value: Value::Keep, marker: None };
    let (Some(old), Some(marker)) = (old, marker) else { return keep };
    let Some(at) = old.rfind('V') else { return keep };
    let mut rest = old.to_string();
    rest.remove(at);
    let value = if rest.is_empty() && marker == Marker::Created { Value::Delete } else { Value::Set(rest) };
    Change { value, marker: None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(old: Option<&str>, change: &Change) -> Option<String> {
        match &change.value {
            Value::Keep => old.map(str::to_string),
            Value::Set(s) => Some(s.clone()),
            Value::Delete => None,
        }
    }

    #[test]
    fn on_then_off_restores_every_start() {
        for start in [None, Some(""), Some("E"), Some("XE"), Some("V"), Some("v"), Some("EVX")] {
            let on = enable(start, None);
            let value = apply(start, &on);
            assert!(value.as_deref().is_some_and(|v| v.contains(['V', 'v'])), "{start:?}");
            // Turning it on twice changes nothing more.
            let again = enable(value.as_deref(), on.marker);
            assert_eq!(again, Change { value: Value::Keep, marker: on.marker });
            let off = disable(value.as_deref(), on.marker);
            assert_eq!(apply(value.as_deref(), &off).as_deref(), start, "{start:?}");
            assert_eq!(off.marker, None);
        }
    }

    #[test]
    fn a_v_the_person_set_stays() {
        assert_eq!(enable(Some("V"), None), Change { value: Value::Keep, marker: None });
        assert_eq!(disable(Some("V"), None), Change { value: Value::Keep, marker: None });
        assert_eq!(disable(None, None), Change { value: Value::Keep, marker: None });
    }

    #[test]
    fn letters_added_later_by_others_stay() {
        let off = disable(Some("VR"), Some(Marker::Created));
        assert_eq!(off.value, Value::Set("R".into()));
        assert_eq!(disable(Some("QVR"), Some(Marker::Added)).value, Value::Set("QR".into()));
    }

    #[test]
    fn nothing_to_undo_when_the_v_is_gone() {
        assert_eq!(disable(Some("E"), Some(Marker::Added)), Change { value: Value::Keep, marker: None });
        assert_eq!(disable(None, Some(Marker::Created)), Change { value: Value::Keep, marker: None });
    }

    #[test]
    fn marker_numbers_round_trip() {
        for m in [Marker::Added, Marker::Created] {
            assert_eq!(Marker::from_u32(m.to_u32()), Some(m));
        }
        assert_eq!(Marker::from_u32(0), None);
    }
}

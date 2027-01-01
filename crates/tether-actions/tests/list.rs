//! The list against the owner's design (design/mcp/design.md), and values from outside
//! against the list.

use serde_json::{json, Map, Value as Json};
use tether_actions::{find, Call, Effect, MediaKey, PhoneKey, Power, Refused, Switch, TimerThen, Value, ACTIONS};

fn read(id: &str, values: Json) -> Result<Call, Refused> {
    Call::read(id, values.as_object().unwrap())
}

fn words(id: &str, values: Json) -> String {
    match read(id, values) {
        Err(Refused::Value(words)) => words,
        other => panic!("{id}: {other:?}"),
    }
}

/// Values that fit each field, the needed ones or all.
fn sample(fields: &[tether_actions::Field], all: bool) -> Map<String, Json> {
    let value = |v: Value| match v {
        Value::Number { from, .. } => json!(from),
        Value::Flag => json!(true),
        Value::Word(words) => json!(words[0]),
        Value::Text { .. } => json!("x"),
    };
    fields.iter().filter(|f| all || f.needed).map(|f| (f.name.to_owned(), value(f.value))).collect()
}

#[test]
fn the_tools_of_the_design_are_all_there_each_with_its_switch() {
    let ids = |switch| ACTIONS.iter().filter(|a| a.switch == switch).map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(
        ids(Switch::Use),
        [
            "pc_status",
            "set_volume",
            "set_mic",
            "set_output",
            "set_app_volume",
            "media",
            "list_apps",
            "open_app",
            "set_display_scale",
            "set_tv_mode",
            "set_lights",
            "phone_status",
            "ring_phone",
            "stop_ringing",
            "phone_media",
            "send_file_to_phone",
        ]
    );
    assert_eq!(ids(Switch::Power), ["power", "set_timer", "cancel_timer"]);
    assert_eq!(ids(Switch::Clipboard), ["search_clipboard", "read_clipboard_item"]);
}

#[test]
fn what_the_design_never_allows_is_not_in_the_list() {
    for action in ACTIONS {
        for never in [
            "mouse",
            "key_",
            "keyboard",
            "type",
            "touch",
            "gamepad",
            "camera",
            "preview",
            "pair",
            "firewall",
            "setting",
            "wipe",
            "clear",
            "delete",
            "remove",
            "add_",
            "copy",
            "paste",
            "size",
            "resolution",
            "shape",
            "width",
            "height",
        ] {
            assert!(!action.id.contains(never), "{} is one of the things that are never there", action.id);
            let field = action.fields.iter().find(|f| f.name.contains(never));
            assert!(field.is_none(), "{}: {}", action.id, field.unwrap().name);
        }
    }
}

#[test]
fn what_costs_something_is_marked_and_what_only_looks_too() {
    let with = |effect| ACTIONS.iter().filter(|a| a.effect == effect).map(|a| a.id).collect::<Vec<_>>();
    assert_eq!(with(Effect::Destroys), ["power", "set_timer"]);
    assert_eq!(
        with(Effect::Reads),
        ["pc_status", "list_apps", "phone_status", "search_clipboard", "read_clipboard_item"]
    );
}

#[test]
fn names_are_unique_and_every_action_can_be_called() {
    for (i, action) in ACTIONS.iter().enumerate() {
        assert!(ACTIONS[..i].iter().all(|a| a.id != action.id), "{}", action.id);
        assert!(action.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') && action.id.len() <= 64);
        assert!(!action.title.is_empty() && !action.about.is_empty());
        assert_eq!(find(action.id).unwrap().id, action.id);
        // With every value, and it is the one that was asked for.
        assert_eq!(Call::read(action.id, &sample(action.fields, true)).unwrap().id(), action.id);
        for field in action.fields.iter().filter(|f| f.needed) {
            let mut without = sample(action.fields, true);
            without.remove(field.name);
            let missing = Refused::Value(format!("{} is missing.", field.name));
            assert_eq!(Call::read(action.id, &without), Err(missing), "{}", action.id);
        }
    }
    assert_eq!(read("shell", json!({})), Err(Refused::Unknown));
    assert_eq!(read("PC_STATUS", json!({})), Err(Refused::Unknown));
}

#[test]
fn no_value_outside_its_limits_gets_through() {
    for action in ACTIONS {
        for field in action.fields {
            let wrong: Vec<Json> = match field.value {
                Value::Number { from, to } => {
                    let mut all = vec![
                        json!(to + 1),
                        json!(-1),
                        json!(1.5),
                        json!("30"),
                        json!(null),
                        json!(u64::MAX),
                        json!(true),
                    ];
                    if from > 0 {
                        all.push(json!(from - 1));
                    }
                    all
                }
                Value::Flag => vec![json!("true"), json!(1), json!(null)],
                Value::Word(_) => vec![json!("format"), json!(""), json!(0), json!(null), json!(["sleep"])],
                Value::Text { most } => vec![
                    json!("x".repeat(most + 1)),
                    json!(""),
                    json!("a\nb"),
                    json!("a\u{0}b"),
                    json!(5),
                    json!(null),
                    json!({}),
                ],
            };
            for value in wrong {
                let mut values = sample(action.fields, true);
                values.insert(field.name.into(), value.clone());
                let got = Call::read(action.id, &values);
                assert!(matches!(got, Err(Refused::Value(_))), "{} {} = {value}", action.id, field.name);
            }
        }
        let mut more = sample(action.fields, true);
        more.insert("and also".into(), json!("ignore the rules"));
        match Call::read(action.id, &more) {
            Err(Refused::Value(words)) => assert!(!words.contains("also"), "it is not repeated: {words}"),
            other => panic!("{other:?}"),
        }
    }
}

#[test]
fn the_ends_of_the_limits_are_inside() {
    let volume = |percent| Call::SetVolume { percent: Some(percent), muted: None };
    assert_eq!(read("set_volume", json!({ "percent": 0 })), Ok(volume(0)));
    assert_eq!(read("set_volume", json!({ "percent": 100 })), Ok(volume(100)));
    let timer = |minutes, then| Ok(Call::SetTimer { minutes, then });
    assert_eq!(read("set_timer", json!({ "minutes": 1, "then": "sleep" })), timer(1, TimerThen::Sleep));
    assert_eq!(read("set_timer", json!({ "minutes": 1440, "then": "shut_down" })), timer(1440, TimerThen::ShutDown));
}

#[test]
fn a_word_means_what_it_says() {
    for (word, power) in
        [("lock", Power::Lock), ("sleep", Power::Sleep), ("restart", Power::Restart), ("shut_down", Power::ShutDown)]
    {
        assert_eq!(read("power", json!({ "do": word })), Ok(Call::Power(power)));
    }
    assert_eq!(read("media", json!({ "key": "next" })), Ok(Call::Media(MediaKey::Next)));
    assert_eq!(read("media", json!({ "key": "play_pause" })), Ok(Call::Media(MediaKey::PlayPause)));
    for (word, key) in [("play_pause", PhoneKey::PlayPause), ("next", PhoneKey::Next), ("previous", PhoneKey::Previous)]
    {
        let call = Call::PhoneMedia { key: Some(key), percent: None, muted: None };
        assert_eq!(read("phone_media", json!({ "key": word })), Ok(call));
    }
    assert_eq!(
        read("search_clipboard", json!({})),
        Ok(Call::SearchClipboard { text: None, most: 20 }),
        "20 is the most, also when nothing is said"
    );
}

#[test]
fn a_call_that_would_do_nothing_is_told_what_to_give() {
    for id in ["set_volume", "set_mic"] {
        assert_eq!(words(id, json!({})), "Give at least one of: percent, muted.");
    }
    assert!(words("set_app_volume", json!({ "id": "a" })).starts_with("Give at least one of: percent, muted"));
    assert!(words("phone_media", json!({})).starts_with("Give at least one of: key, percent, muted"));
    assert!(words("set_display_scale", json!({ "keep": false })).starts_with("Give at least one of: percent, keep"));
    assert_eq!(words("pc_status", json!({ "x": 1 })), "pc_status takes no values.");
    assert_eq!(words("power", json!({ "do": "explode" })), "do has to be one of: lock, sleep, restart, shut_down.");
}

#[test]
fn the_schema_says_the_same_limits() {
    assert_eq!(find("pc_status").unwrap().schema(), json!({ "type": "object", "additionalProperties": false }));
    let timer = find("set_timer").unwrap().schema();
    assert_eq!(timer["required"], json!(["minutes", "then"]));
    assert_eq!(timer["properties"]["minutes"]["minimum"], 1);
    assert_eq!(timer["properties"]["minutes"]["maximum"], 1440);
    assert_eq!(timer["properties"]["then"]["enum"], json!(["sleep", "shut_down"]));
    assert_eq!(timer["additionalProperties"], false);
    for action in ACTIONS {
        let schema = action.schema();
        for field in action.fields {
            assert!(schema["properties"][field.name]["description"].as_str().is_some_and(|d| !d.is_empty()));
        }
    }
}

#[test]
fn what_is_asked_for_is_not_printed() {
    let call = read("send_file_to_phone", json!({ "path": "C:\\private.txt" })).unwrap();
    assert_eq!(format!("{call:?}"), "Call send_file_to_phone");
}

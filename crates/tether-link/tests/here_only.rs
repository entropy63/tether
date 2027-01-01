//! Tests and pretend PCs listen on this machine only. One that listens on the network makes Windows
//! ask the person about its firewall, as administrator, again in every folder it is built in.

use std::path::{Path, PathBuf};

/// What listens wider. Written in two parts, or this file would find itself.
const WIDE: [&str; 5] = [
    concat!("ServerOptions::", "default()"),
    concat!("loopback_only: ", "false"),
    concat!("0.0.", "0.0"),
    concat!("Addr::UNSPEC", "IFIED"),
    concat!("[::]", ":"),
];

fn sources(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, found);
        } else if path.extension().is_some_and(|e| e == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn nothing_for_testing_listens_on_the_network() {
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    let crates = std::fs::read_dir(top.join("crates")).unwrap().map(|e| e.unwrap().path());
    for part in crates.chain([top.join("app"), top.join("ci/paste-test")]) {
        for kind in ["tests", "examples"] {
            sources(&part.join(kind), &mut found);
        }
    }
    assert!(found.len() > 20, "only {} files found", found.len());
    for file in found {
        let text = std::fs::read_to_string(&file).unwrap();
        for wide in WIDE {
            let times = text.matches(wide).count();
            if file.ends_with("fake-pc.rs") && wide == WIDE[0] {
                // Only when it is asked for by name.
                let asked = format!("if std::env::args().any(|a| a == NETWORK) {{\n        {wide}\n");
                assert!(times == 1 && text.replace('\r', "").contains(&asked), "the pretend PC listens on the network");
            } else {
                assert_eq!(times, 0, "{} has {wide}", file.display());
            }
        }
    }
}

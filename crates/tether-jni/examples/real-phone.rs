//! The phone app's own code (the library the Android app loads), driven from a script
//! against the installed PC app. What is not here is the Kotlin layer and Android.
//!
//! `qr <screenshot.png>`: read the pairing code off the screen.
//! `pair <dir> <code>`: pair, as scanning does.
//! `call <dir> <request>...`: the app's clipboard calls; `$H` is the connection.
//! `text <dir> <text>`, `picture <dir> <png>`, `file <dir> <path>`: a copy on the phone.
//! `upload <dir> <id> <pieces>`, `download <dir> <id> <folder> <pieces>`: move a file,
//! stopping after so many pieces (0: to the end).

use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use tether_jni::{api, clip};

fn identity(dir: &Path) -> Vec<u8> {
    let path = dir.join("identity.bin");
    std::fs::read(&path).unwrap_or_else(|_| {
        let made = api::new_identity();
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(&path, &made).unwrap();
        made
    })
}

fn open_history(dir: &Path) {
    let history = dir.join("history");
    let state = dir.join("replica.json");
    let answer = clip::open(history.to_str().unwrap(), &[7; 32], state.to_str().unwrap());
    assert!(answer.contains("\"ok\""), "history: {answer}");
}

/// The connection's handle, or the app's error printed.
fn connect(dir: &Path) -> Option<i64> {
    let record = std::fs::read_to_string(dir.join("pc.json")).expect("not paired");
    let answer: Value = serde_json::from_str(&api::open(&identity(dir), &record)).unwrap();
    let Some(handle) = answer["ok"]["handle"].as_i64() else {
        println!("{answer}");
        return None;
    };
    std::fs::write(dir.join("pc.json"), answer["ok"]["record"].to_string()).unwrap();
    Some(handle)
}

fn call(request: Value) -> Value {
    let answer = clip::call(&request.to_string());
    println!("{answer}");
    serde_json::from_str(&answer).unwrap()
}

/// Send what is new and take what is new, then show the list.
fn sync(handle: i64) {
    call(json!({ "op": "sync", "handle": handle }));
    call(json!({ "op": "list", "tab": "history", "query": "", "offset": 0, "limit": 50 }));
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["qr", file] => {
            let mut decoder = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(file).unwrap()));
            decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
            let mut reader = decoder.read_info().unwrap();
            let mut data = vec![0; reader.output_buffer_size().unwrap()];
            let info = reader.next_frame(&mut data).unwrap();
            let step = info.color_type.samples();
            let (w, h) = (info.width as usize, info.height as usize);
            let mut image = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| data[(y * w + x) * step]);
            for grid in image.detect_grids() {
                if let Ok((_, code)) = grid.decode() {
                    println!("{code}");
                    return;
                }
            }
            std::process::exit(1);
        }
        ["pair", dir, code] => {
            let dir = PathBuf::from(dir);
            let answer: Value = serde_json::from_str(&api::pair(&identity(&dir), code, "Test phone")).unwrap();
            if answer["ok"].is_object() {
                std::fs::write(dir.join("pc.json"), answer["ok"].to_string()).unwrap();
                println!("paired");
            } else {
                println!("{answer}");
            }
        }
        ["call", dir, requests @ ..] => {
            let dir = PathBuf::from(dir);
            open_history(&dir);
            let handle = if requests.iter().any(|r| r.contains("$H")) {
                let Some(handle) = connect(&dir) else { return };
                handle
            } else {
                0
            };
            for request in requests {
                let request = request.replace("\"$H\"", &handle.to_string());
                call(serde_json::from_str(&request).expect("request"));
            }
        }
        // A copy is kept whether or not the PC can be reached, as in the app.
        ["text", dir, text] => {
            let dir = PathBuf::from(dir);
            open_history(&dir);
            call(json!({ "op": "add_text", "text": text, "private": false }));
            if let Some(handle) = connect(&dir) {
                sync(handle);
            }
        }
        ["picture", dir, file] => {
            let dir = PathBuf::from(dir);
            open_history(&dir);
            let data = std::fs::read(file).unwrap();
            println!("{}", clip::add_image(data.clone(), data, false, 0));
            if let Some(handle) = connect(&dir) {
                sync(handle);
            }
        }
        ["file", dir, path] => {
            let dir = PathBuf::from(dir);
            open_history(&dir);
            let bytes = std::fs::metadata(path).unwrap().len();
            call(json!({ "op": "add_files", "paths": [path], "bytes": bytes, "private": false }));
            if let Some(handle) = connect(&dir) {
                sync(handle);
            }
        }
        ["sync", dir] => {
            let dir = PathBuf::from(dir);
            open_history(&dir);
            if let Some(handle) = connect(&dir) {
                sync(handle);
            }
        }
        // The touchpad and keyboard. The events come from a file: no quoting to get wrong.
        ["input", dir, file] => {
            if let Some(handle) = connect(Path::new(dir)) {
                println!("{}", api::input(handle, &std::fs::read_to_string(file).unwrap()));
            }
        }
        ["stats", dir] => {
            if let Some(handle) = connect(Path::new(dir)) {
                println!("{}", api::stats(handle));
            }
        }
        // Wait to be rung, as the app's background connection does.
        ["wait", dir, secs] => {
            if let Some(handle) = connect(Path::new(dir)) {
                println!("{}", api::wait(handle, secs.parse().unwrap(), 0));
            }
        }
        ["picture-out", dir, id, out] => {
            open_history(Path::new(dir));
            std::fs::write(out, clip::image(id)).unwrap();
        }
        [op @ ("upload" | "download"), dir, id, rest @ ..] => {
            let dir = PathBuf::from(dir);
            open_history(&dir);
            let Some(handle) = connect(&dir) else { return };
            let pieces: usize = rest.last().unwrap().parse().unwrap();
            let request = match *op {
                "upload" => json!({ "op": "upload", "handle": handle, "id": id }),
                _ => json!({ "op": "download", "handle": handle, "id": id, "folder": rest[0] }),
            };
            let mut done = 0;
            loop {
                let answer = clip::call(&request.to_string());
                done += 1;
                let going = answer.contains("\"going\"");
                if !going || done == pieces {
                    println!("{answer} after {done} pieces");
                    break;
                }
            }
        }
        _ => {
            eprintln!("usage: qr | pair | call | text | picture | file | sync | picture-out | upload | download");
            std::process::exit(2);
        }
    }
}

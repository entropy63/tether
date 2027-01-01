//! Which file may go to the phone. A web page could have talked Claude into asking, so
//! this keeps to ordinary documents: a full path on a drive of this PC, no link on the way,
//! no settings of programs, no programs, nothing that looks like a key or a password.

use std::path::{Path, PathBuf};

use crate::lines::unseen;

/// What the program refuses in its own words. The path is never in them.
pub type Words = &'static str;

const FULL: Words = "Give the full path of the file, such as C:\\Users\\Me\\Pictures\\photo.jpg.";
const NETWORK: Words = "Only files on this PC can be sent, not from the network or a device.";
const ODD: Words = "There is something in this path that cannot be in the name of an ordinary file.";
const PRIVATE: Words = "Settings and data of Windows and of programs are not sent.";
const SECRET: Words = "This looks like a key or a password, so it is not sent. The person can send it by hand.";
const PROGRAM: Words =
    "This is a program, a script or an installer, so it is not sent. The person can send it by hand.";
const LINK: Words = "There is a link in this path. Give the path of the file itself, in full.";
const MISSING: Words = "There is no such file.";
const FOLDER: Words = "This is not a file. Folders cannot be sent.";

/// Names that Windows takes for a device, with any ending.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    if ["con", "prn", "aux", "nul", "conin$", "conout$", "clock$"].contains(&stem) {
        return true;
    }
    let mut chars = stem.chars();
    let head: String = chars.by_ref().take(3).collect();
    let digit = chars.next().is_some_and(|c| c.is_ascii_digit() || ['\u{b9}', '\u{b2}', '\u{b3}'].contains(&c));
    ["com", "lpt"].contains(&head.as_str()) && digit && chars.next().is_none()
}

/// A name in the letters that the lists below are written in: wide ones as the usual ones,
/// each alef, ya and ta marbuta of Arabic as one, and without what is not seen and the marks
/// on letters (dots written apart, and the vowels and the stretching of Arabic).
fn plain(name: &str) -> String {
    let mark = |c| matches!(c, '\u{300}'..='\u{36f}' | '\u{640}' | '\u{64b}'..='\u{65f}' | '\u{670}');
    let letter = |c: char| match c {
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
        '\u{622}' | '\u{623}' | '\u{625}' | '\u{671}' => '\u{627}',
        '\u{649}' | '\u{6cc}' => '\u{64a}',
        '\u{629}' => '\u{647}',
        _ => c,
    };
    name.chars().filter(|c| !mark(*c) && !unseen(*c)).map(letter).collect()
}

/// The words in a plain name, small. With `capitals` a capital after a small letter starts
/// one too: "myApiKeys_2.txt" gives my, api, keys and txt.
fn words(name: &str, capitals: bool) -> Vec<String> {
    let mut words = vec![String::new()];
    let mut small = false;
    for c in name.chars() {
        if !c.is_alphabetic() || (capitals && small && c.is_uppercase()) {
            words.push(String::new());
        }
        small = c.is_lowercase();
        if let Some(word) = words.last_mut().filter(|_| c.is_alphabetic()) {
            word.extend(c.to_lowercase());
        }
    }
    words.retain(|word| !word.is_empty());
    words
}

/// Words that ordinary files have inside others ("monkey", "keyboard", "secretary"). Of a
/// plain name; `capitals` as for [`words`].
fn has_secret_words(name: &str, capitals: bool) -> bool {
    const ALONE: [&str; 18] = [
        "recoverycode",
        "recoverycodes",
        "recoverykey",
        "recoverykeys",
        "recoveryphrase",
        "recoverywords",
        "seedphrase",
        "seedphrases",
        "seedwords",
        "walletseed",
        "token",
        "tokens",
        "accesstoken",
        "accesstokens",
        "authtoken",
        "authtokens",
        "secret",
        "secrets",
    ];
    // Harmless alone ("Data recovery guide", "seed list"), and not next to one of these.
    const WITH: [&str; 2] = ["recovery", "seed"];
    const THESE: [&str; 7] = ["code", "codes", "key", "keys", "phrase", "words", "wallet"];
    // Next to a key anywhere in the name, or written as one word with it ("apikeys").
    const KEYS: [&str; 2] = ["key", "keys"];
    const OPENS: [&str; 13] = [
        "ssh",
        "access",
        "api",
        "private",
        "secret",
        "master",
        "license",
        "licence",
        "product",
        "activation",
        "wallet",
        "backup",
        "encryption",
    ];
    // All there is of the name, not one word among others ("Piano keys lesson").
    let only_keys = words(name.split('.').next().unwrap_or(name), capitals) == ["keys"];
    let words = words(name, capitals);
    let has = |some: &[&str]| words.iter().any(|word| some.contains(&word.as_str()));
    only_keys
        || has(&ALONE)
        || (has(&WITH) && has(&THESE))
        || (has(&KEYS) && has(&OPENS))
        || words.iter().any(|word| KEYS.iter().any(|key| word.strip_suffix(key).is_some_and(|w| OPENS.contains(&w))))
        || has_arabic_secret(&words)
}

/// Of the words of a plain name, so with one alef, one ya and ha for ta marbuta.
fn has_arabic_secret(words: &[String]) -> bool {
    // "password" as it is said in English, also with an ending.
    const PASSWORD: &str = "\u{628}\u{627}\u{633}\u{648}\u{631}\u{62f}";
    // "word" and "words", then "secret" or "passing".
    const WORD: [&str; 2] = ["\u{643}\u{644}\u{645}\u{647}", "\u{643}\u{644}\u{645}\u{627}\u{62a}"];
    const OF: [&str; 2] = ["\u{633}\u{631}", "\u{645}\u{631}\u{648}\u{631}"];
    // "code", "codes", "key" and "keys" are harmless alone, and not in one name with
    // "secret", "passing", "entry", "verification", "recovery" or "activation".
    const KEYS: [&str; 4] = [
        "\u{631}\u{645}\u{632}",
        "\u{631}\u{645}\u{648}\u{632}",
        "\u{645}\u{641}\u{62a}\u{627}\u{62d}",
        "\u{645}\u{641}\u{627}\u{62a}\u{64a}\u{62d}",
    ];
    const OPENS: [&str; 8] = [
        "\u{633}\u{631}\u{64a}",
        "\u{633}\u{631}\u{64a}\u{647}",
        "\u{633}\u{631}",
        "\u{645}\u{631}\u{648}\u{631}",
        "\u{62f}\u{62e}\u{648}\u{644}",
        "\u{62a}\u{62d}\u{642}\u{642}",
        "\u{627}\u{633}\u{62a}\u{631}\u{62f}\u{627}\u{62f}",
        "\u{62a}\u{641}\u{639}\u{64a}\u{644}",
    ];
    // "number", and next to it "secret": a PIN.
    const NUMBER: &str = "\u{631}\u{642}\u{645}";
    // Without "and" and "the", which are written as one with the word.
    fn bare(word: &str) -> [&str; 3] {
        let the = |w| str::strip_prefix(w, "\u{627}\u{644}").unwrap_or(w);
        [word, the(word), the(word.strip_prefix("\u{648}").unwrap_or(word))]
    }
    let is = |word: &String, some: &[&str]| bare(word).iter().any(|w| some.contains(w));
    let has = |some: &[&str]| words.iter().any(|word| is(word, some));
    words.iter().any(|word| bare(word).iter().any(|w| w.starts_with(PASSWORD)))
        || words.windows(2).any(|two| is(&two[0], &WORD) && is(&two[1], &OF))
        || (has(&KEYS) && has(&OPENS))
        || words.windows(2).any(|two| is(&two[0], &[NUMBER]) && is(&two[1], &OPENS[..2]))
}

/// What Windows or the phone would start, or install, when it is opened.
fn is_program(name: &str) -> bool {
    const ENDINGS: [&str; 34] = [
        "apk",
        "apks",
        "apkm",
        "xapk",
        "aab",
        "exe",
        "msi",
        "msp",
        "msix",
        "msixbundle",
        "appx",
        "appxbundle",
        "appinstaller",
        "bat",
        "cmd",
        "com",
        "scr",
        "pif",
        "cpl",
        "dll",
        "msc",
        "ps1",
        "psm1",
        "js",
        "jse",
        "vbs",
        "vbe",
        "wsf",
        "wsh",
        "hta",
        "lnk",
        "url",
        "jar",
        "reg",
    ];
    name.rsplit_once('.').is_some_and(|(_, ending)| ENDINGS.contains(&ending.to_lowercase().as_str()))
}

/// Whether a file, or a folder on the way to it, has a name that keys and passwords have.
fn is_secret(name: &str) -> bool {
    const PARTS: [&str; 24] = [
        "p12", "pfx", "pem", "key", "ppk", "kdbx", "kdb", "jks", "keystore", "gpg", "pgp", "asc", "ovpn", "env", "crt",
        "cer", "der", "p8", "p7b", "agekey", "htpasswd", "netrc", "rdp", "1pux",
    ];
    // Also inside other words, and with the endings of German.
    const WORDS: [&str; 7] = ["passwo", "passw\u{f6}", "passwd", "passphrase", "credential", "kennwo", "kennw\u{f6}"];
    const BROWSER: [&str; 13] = [
        "cookies",
        "login data",
        "web data",
        "local state",
        "logins.json",
        "key3.db",
        "key4.db",
        "cert9.db",
        "cookies.sqlite",
        "places.sqlite",
        "formhistory.sqlite",
        "wallet.dat",
        "user data",
    ];
    let spelled = plain(name);
    let name = spelled.to_lowercase();
    let name = name.as_str();
    // Any part after a dot counts, not only the last: "my.key.bak", "server.pem.txt".
    // The capitals may mean something ("myToken") or nothing ("aPi_kEy").
    has_secret_words(&spelled, true)
        || has_secret_words(&spelled, false)
        || name.starts_with('.')
        || name.split('.').skip(1).any(|part| PARTS.contains(&part))
        || WORDS.iter().any(|word| name.contains(word))
        || ["id_", "ntuser"].iter().any(|start| name.starts_with(start))
        || BROWSER.contains(&name)
}

/// The rules that need no look at the disk. Gives the path as Windows writes it.
fn by_name(path: &str) -> Result<String, Words> {
    let path = path.replace('/', "\\");
    if path.starts_with("\\\\") {
        return Err(NETWORK);
    }
    let bytes = path.as_bytes();
    if !(bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\") {
        return Err(FULL);
    }
    let names: Vec<String> = path[3..].split('\\').map(str::to_lowercase).collect();
    for name in &names {
        let odd = name.is_empty()
            || name.ends_with(['.', ' '])
            || name.starts_with(' ')
            || name.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c));
        if odd || is_device(name) {
            return Err(ODD);
        }
    }
    let first = names[0].as_str();
    let of_windows = ["windows", "programdata", "system volume information", "recovery", "boot", "perflogs"];
    if of_windows.contains(&first) || names.iter().any(|n| n.starts_with('$')) {
        return Err(PRIVATE);
    }
    // Everything programs keep for a person is in there, browsers and Tether too. Only the
    // folder for passing files is let through: Claude makes its own files there.
    for (at, _) in names.iter().enumerate().filter(|(_, n)| *n == "appdata") {
        let rest: Vec<&str> = names[at + 1..].iter().map(String::as_str).collect();
        if !matches!(rest.as_slice(), ["local", "temp", _, ..]) {
            return Err(PRIVATE);
        }
    }
    if path[3..].split('\\').any(is_secret) {
        return Err(SECRET);
    }
    if is_program(&path) {
        return Err(PROGRAM);
    }
    Ok(path)
}

/// Whether `path` is `folder` or in it, whatever the case.
fn inside(path: &str, folder: &Path) -> bool {
    let path: Vec<String> = path.to_lowercase().split('\\').map(str::to_owned).collect();
    let folder = folder.to_string_lossy().replace('/', "\\").to_lowercase();
    let folder: Vec<&str> = folder.trim_end_matches('\\').split('\\').collect();
    path.len() >= folder.len() && folder.iter().zip(&path).all(|(a, b)| a == b)
}

/// The file at `path` if it may go to the phone, under the name that Windows gives it: another
/// spelling opens the same file. `own` are Tether's own folders.
pub fn may_send(path: &str, own: &[PathBuf]) -> Result<PathBuf, Words> {
    let path = by_name(path)?;
    if own.iter().any(|folder| inside(&path, folder)) {
        return Err(PRIVATE);
    }
    by_name(&on_disk(&path)?).map(PathBuf::from)
}

/// What Windows itself calls the file.
#[cfg(windows)]
fn on_disk(path: &str) -> Result<String, Words> {
    use std::fs::{symlink_metadata, OpenOptions};
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use std::os::windows::io::AsRawHandle;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{
        GetDriveTypeW, GetFileType, GetFinalPathNameByHandleW, FILE_ATTRIBUTE_DEVICE, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_NAME_NORMALIZED, FILE_READ_ATTRIBUTES, FILE_TYPE_DISK, VOLUME_NAME_DOS,
    };

    // 2 removable, 3 fixed, 5 a disc, 6 in memory. 4 is the network.
    let drive = unsafe { GetDriveTypeW(&HSTRING::from(&path[..3])) };
    if !matches!(drive, 2 | 3 | 5 | 6) {
        return Err(if drive == 1 { MISSING } else { NETWORK });
    }
    // Each step from the drive on, so that no link is ever followed.
    let mut so_far = PathBuf::from(&path[..3]);
    let names: Vec<&str> = path[3..].split('\\').collect();
    for (i, name) in names.iter().enumerate() {
        so_far.push(name);
        let about = symlink_metadata(&so_far).map_err(|_| MISSING)?;
        if about.file_type().is_symlink() {
            return Err(LINK);
        }
        if about.file_attributes() & FILE_ATTRIBUTE_DEVICE.0 != 0 {
            return Err(NETWORK);
        }
        if i + 1 == names.len() && !about.is_file() {
            return Err(FOLDER);
        }
    }
    // And what Windows itself says the opened file is called: this also finds short names
    // ("PROGRA~1"), drives that stand for a folder, and links of kinds not known here.
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
        .map_err(|_| MISSING)?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return Err(FOLDER);
    }
    let handle = HANDLE(file.as_raw_handle());
    if unsafe { GetFileType(handle) } != FILE_TYPE_DISK {
        return Err(NETWORK);
    }
    let mut real = vec![0u16; 32 * 1024];
    let flags =
        windows::Win32::Storage::FileSystem::GETFINALPATHNAMEBYHANDLE_FLAGS(FILE_NAME_NORMALIZED.0 | VOLUME_NAME_DOS.0);
    let length = unsafe { GetFinalPathNameByHandleW(handle, &mut real, flags) } as usize;
    let real = String::from_utf16_lossy(real.get(..length).unwrap_or_default());
    let real = real.strip_prefix(r"\\?\").unwrap_or(&real);
    if real.to_lowercase() != path.to_lowercase() {
        return Err(LINK);
    }
    Ok(real.to_owned())
}

#[cfg(not(windows))]
fn on_disk(_path: &str) -> Result<String, Words> {
    Err(MISSING)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ordinary_file_on_a_drive_passes_by_its_name() {
        for path in [
            r"C:\Users\Me\Pictures\photo.jpg",
            r"d:\Films\a film (2020).mkv",
            "C:/Users/Me/Desktop/list.txt",
            r"C:\Users\Me\Documents\keyboard layout.pdf",
            r"C:\Users\Me\Documents\monkey.png",
            r"C:\Users\Me\Documents\environment.txt",
            r"C:\Users\Me\Documents\idea_1.txt",
            r"C:\Users\Me\Documents\contract.docx",
            r"C:\Users\Me\Documents\company.pdf",
            r"C:\Users\Me\Documents\com10.txt",
            r"C:\Users\Me\Documents\keyboard.pdf",
            r"C:\Users\Me\Documents\monkey.jpg",
            r"C:\Users\Me\Documents\Turkeys.jpg",
            r"C:\Users\Me\Documents\key points.pdf",
            r"C:\Users\Me\Documents\seedling care.pdf",
            r"C:\Users\Me\Documents\proseed.pdf",
            r"C:\Users\Me\Documents\secretary.docx",
            r"C:\Users\Me\Documents\tokenize.txt",
            r"C:\Users\Me\Documents\private keyboard.txt",
            r"C:\Users\Me\Documents\therapikey.txt",
            r"C:\Users\Me\Documents\data.json",
            r"C:\Users\Me\Documents\how to exe.txt",
            r"C:\Users\Me\example.com\photo.jpg",
            "C:\\Users\\Me\\Documents\\\u{643}\u{644}\u{645}\u{629} \u{634}\u{643}\u{631}.pdf",
            r"C:\Users\Me\AppData\Local\Temp\claude\table.csv",
        ] {
            assert!(by_name(path).is_ok(), "{path}: {:?}", by_name(path));
        }
    }

    #[test]
    fn a_path_that_is_not_full_or_not_on_this_pc_is_refused() {
        for path in [
            "photo.jpg",
            r"Pictures\photo.jpg",
            r"\Users\Me\photo.jpg",
            "C:photo.jpg",
            "C:\\",
            "C:",
            "",
            "~/a",
            "file:///C:/a.txt",
            "%USERPROFILE%\\a.txt",
        ] {
            assert_eq!(by_name(path), Err(FULL), "{path}");
        }
        for path in [
            r"\\My-NAS\films\a.mkv",
            "//My-NAS/films/a.mkv",
            r"\\?\C:\Users\Me\a.txt",
            r"\\.\C:\Users\Me\a.txt",
            r"\\.\pipe\something",
            r"\\localhost\C$\Users\Me\a.txt",
            r"\\?\UNC\My-NAS\a.txt",
            r"\\?\GLOBALROOT\Device\HarddiskVolume3\a.txt",
        ] {
            assert_eq!(by_name(path), Err(NETWORK), "{path}");
        }
    }

    #[test]
    fn tricks_with_names_are_refused() {
        for path in [
            r"C:\Users\Me\..\Other\a.txt",
            r"C:\Users\.\a.txt",
            r"C:\Users\\a.txt",
            r"C:\Users\Me\a.txt:hidden",
            r"C:\Users\Me\a.txt::$DATA",
            r"C:\Users\Me\a.txt.",
            r"C:\Users\Me\a.txt ",
            r"C:\Users\Me \a.txt",
            r"C:\Users\Me\*.txt",
            r"C:\Users\Me\a?.txt",
            r"C:\Users\Me\",
            r"C:\con",
            r"C:\Users\Me\NUL",
            r"C:\Users\Me\nul.txt",
            r"C:\Users\Me\COM1",
            r"C:\Users\Me\lpt9.log",
            "C:\\Users\\Me\\COM\u{b9}",
            "C:\\Users\\Me\\a\u{0}.txt",
            "C:\\Users\\Me\\a\n.txt",
        ] {
            assert_eq!(by_name(path), Err(ODD), "{path}");
        }
    }

    #[test]
    fn what_programs_and_windows_keep_is_refused() {
        for path in [
            r"C:\Users\Me\AppData\Roaming\Mozilla\Firefox\Profiles\x\logins.json",
            r"C:\Users\Me\AppData\Local\Google\Chrome\User Data\Default\History",
            r"C:\Users\Me\APPDATA\Local\app.tether.pc\clipboard\key",
            r"C:\Users\Me\AppData\Local\Temp",
            r"C:\Users\Me\AppData\Local\Temporary\a.txt",
            r"C:\Windows\System32\config\SAM",
            r"c:\windows\win.ini",
            r"C:\ProgramData\x\a.txt",
            r"C:\$Recycle.Bin\S-1-5-21\a.txt",
        ] {
            assert_eq!(by_name(path), Err(PRIVATE), "{path}");
        }
    }

    #[test]
    fn what_looks_like_a_key_or_a_password_is_refused() {
        for name in [
            "release.p12",
            "server.PEM",
            "my.key",
            "my.key.bak",
            "putty.ppk",
            "Passwords.kdbx",
            "id_rsa",
            "id_ed25519.pub",
            ".env",
            ".env.local",
            "prod.env",
            ".gitconfig",
            ".ssh\\config",
            ".aws\\credentials",
            "passwords.txt",
            "My Password list.docx",
            "BitLocker Recovery Key 1.txt",
            "credentials.json",
            "client_credential.json",
            "secret.txt",
            "secrets\\a.txt",
            "Cookies",
            "Login Data",
            "key4.db",
            "wallet.dat",
            "User Data\\Default\\History",
            "NTUSER.DAT",
            "home.ovpn",
            "cert.pfx",
            "recovery codes.txt",
            "RecoveryCodes.txt",
            "recoverycodes.txt",
            "seed phrase.txt",
            "Wallet_Seed.txt",
            "seedphrase.txt",
            "api_key.txt",
            "API key.txt",
            "apiKeys.txt",
            "my-apikey.txt",
            "APIKEY2.txt",
            "private_key.txt",
            "Private Key.docx",
            "privatekey.txt",
            "token.txt",
            "tokens-2.json",
            "myToken.txt",
            "accesstoken.txt",
            "my secret.txt",
            "client_secret_1.json",
            "keys.txt",
            "Keys\\a.txt",
            "Kennwort.txt",
            "Kennw\u{f6}rter.docx",
            "Meine Passw\u{f6}rter.docx",
            "Passwo\u{308}rter.docx",
            "PASSW\u{d6}RTER.txt",
            // "kalimat as-sirr", "kalimat al-murur", with ha, as many, without "al-", and with marks.
            "\u{643}\u{644}\u{645}\u{629} \u{627}\u{644}\u{633}\u{631}.txt",
            "\u{643}\u{644}\u{645}\u{629}_\u{627}\u{644}\u{645}\u{631}\u{648}\u{631}.docx",
            "\u{643}\u{644}\u{645}\u{647} \u{627}\u{644}\u{633}\u{631}.txt",
            "\u{643}\u{644}\u{645}\u{627}\u{62a} \u{627}\u{644}\u{645}\u{631}\u{648}\u{631}.txt",
            "\u{643}\u{644}\u{645}\u{629} \u{645}\u{631}\u{648}\u{631} \u{627}\u{644}\u{628}\u{64a}\u{62a}.txt",
            "\u{643}\u{644}\u{645}\u{629} \u{627}\u{644}\u{633}\u{651}\u{631}.txt",
            "1Password.1pux",
        ] {
            assert_eq!(by_name(&format!("C:\\Users\\Me\\{name}")), Err(SECRET), "{name}");
        }
    }

    /// The capitals say nothing about what is in a file, nor do wide letters or marks that
    /// nobody sees.
    #[test]
    fn a_word_counts_however_it_is_spelled() {
        for (name, refused) in [
            ("aPi_kEy.txt", true),
            ("aPiKEY.txt", true),
            ("PassWord.txt", true),
            ("TOKEN.txt", true),
            ("ToKen.txt", true),
            ("tOkEn.txt", true),
            ("sEcret plan.txt", true),
            ("kEyS.txt", true),
            ("sEed pHrase.txt", true),
            ("\u{ff50}\u{ff41}\u{ff53}\u{ff53}\u{ff57}\u{ff4f}\u{ff52}\u{ff44}.txt", true),
            ("\u{ff30}\u{ff41}\u{ff53}\u{ff53}\u{ff37}\u{ff4f}\u{ff52}\u{ff44}.txt", true),
            ("\u{ff41}\u{ff50}\u{ff49} \u{ff4b}\u{ff45}\u{ff59}.txt", true),
            ("pass\u{200b}word.txt", true),
            ("to\u{200d}ken.txt", true),
            ("ke\u{2060}ys.txt", true),
            ("api\u{61c} key.txt", true),
            ("mOnKey.png", false),
            ("SecRetary.docx", false),
            ("pIano kEys lesson.pdf", false),
            ("\u{ff50}\u{ff48}\u{ff4f}\u{ff54}\u{ff4f}.jpg", false),
            ("ho\u{200b}liday.jpg", false),
        ] {
            let path = format!("C:\\Users\\Me\\{name}");
            let wanted = if refused { Err(SECRET) } else { Ok(path.clone()) };
            assert_eq!(by_name(&path), wanted, "{name}");
        }
    }

    /// "password", "word of secret", "word of passing", then "code" and "key", which are
    /// harmless without a second word, and "secret number", a PIN.
    #[test]
    fn arabic_words_for_a_password_count_in_all_their_forms() {
        for (name, refused) in [
            ("\u{628}\u{627}\u{633}\u{648}\u{631}\u{62f}.txt", true),
            ("\u{627}\u{644}\u{628}\u{627}\u{633}\u{648}\u{631}\u{62f}.txt", true),
            ("\u{628}\u{627}\u{633}\u{648}\u{631}\u{62f}\u{627}\u{62a} \u{627}\u{644}\u{628}\u{64a}\u{62a}.docx", true),
            ("\u{628}\u{64e}\u{627}\u{633}\u{652}\u{648}\u{64f}\u{631}\u{62f}.txt", true),
            ("\u{643}\u{644}\u{645}\u{629} \u{627}\u{644}\u{633}\u{631}.txt", true),
            ("\u{643}\u{644}\u{645}\u{647} \u{627}\u{644}\u{633}\u{631}.txt", true),
            ("\u{643}\u{644}\u{645}\u{629} \u{633}\u{631} \u{627}\u{644}\u{648}\u{627}\u{64a} \u{641}\u{627}\u{64a}.txt", true),
            ("\u{643}\u{644}\u{645}\u{629} \u{627}\u{644}\u{645}\u{631}\u{648}\u{631}.txt", true),
            ("\u{643}\u{644}\u{645}\u{647} \u{645}\u{631}\u{648}\u{631}.txt", true),
            ("\u{643}\u{644}\u{645}\u{627}\u{62a} \u{627}\u{644}\u{633}\u{631}.txt", true),
            ("\u{627}\u{633}\u{645} \u{627}\u{644}\u{645}\u{633}\u{62a}\u{62e}\u{62f}\u{645} \u{648}\u{643}\u{644}\u{645}\u{629} \u{627}\u{644}\u{645}\u{631}\u{648}\u{631}.txt", true),
            ("\u{631}\u{645}\u{632} \u{633}\u{631}\u{64a}.txt", true),
            ("\u{627}\u{644}\u{631}\u{645}\u{632} \u{627}\u{644}\u{633}\u{631}\u{64a}.txt", true),
            ("\u{631}\u{645}\u{632} \u{627}\u{644}\u{62f}\u{62e}\u{648}\u{644}.txt", true),
            ("\u{631}\u{645}\u{632} \u{627}\u{644}\u{62a}\u{62d}\u{642}\u{642}.png", true),
            ("\u{631}\u{645}\u{648}\u{632} \u{627}\u{644}\u{627}\u{633}\u{62a}\u{631}\u{62f}\u{627}\u{62f}.txt", true),
            ("\u{631}\u{645}\u{648}\u{632} \u{627}\u{644}\u{625}\u{633}\u{62a}\u{631}\u{62f}\u{627}\u{62f}.txt", true),
            ("\u{631}\u{645}\u{632} \u{627}\u{644}\u{645}\u{631}\u{648}\u{631}.txt", true),
            ("\u{645}\u{641}\u{62a}\u{627}\u{62d} \u{633}\u{631}\u{64a}.txt", true),
            ("\u{627}\u{644}\u{645}\u{641}\u{62a}\u{627}\u{62d} \u{627}\u{644}\u{633}\u{631}\u{64a}.txt", true),
            ("\u{645}\u{641}\u{62a}\u{627}\u{62d} \u{627}\u{644}\u{627}\u{633}\u{62a}\u{631}\u{62f}\u{627}\u{62f}.txt", true),
            ("\u{645}\u{641}\u{62a}\u{627}\u{62d} \u{627}\u{644}\u{623}\u{633}\u{62a}\u{631}\u{62f}\u{627}\u{62f}.txt", true),
            ("\u{645}\u{641}\u{62a}\u{627}\u{62d} \u{627}\u{644}\u{62f}\u{62e}\u{648}\u{644}.txt", true),
            ("\u{645}\u{641}\u{627}\u{62a}\u{64a}\u{62d} \u{633}\u{631}\u{64a}\u{629}.txt", true),
            ("\u{645}\u{641}\u{627}\u{62a}\u{64a}\u{62d} \u{633}\u{631}\u{64a}\u{647}.txt", true),
            ("\u{645}\u{641}\u{62a}\u{627}\u{62d} \u{633}\u{631}\u{649}.txt", true),
            ("\u{627}\u{644}\u{631}\u{642}\u{645} \u{627}\u{644}\u{633}\u{631}\u{64a}.txt", true),
            ("\u{627}\u{644}\u{631}\u{645}\u{632} \u{627}\u{644}\u{628}\u{631}\u{64a}\u{62f}\u{64a}.txt", false),
            ("\u{631}\u{645}\u{632}.txt", false),
            ("\u{645}\u{641}\u{62a}\u{627}\u{62d} \u{627}\u{644}\u{62d}\u{64a}\u{627}\u{629}.pdf", false),
            ("\u{627}\u{644}\u{645}\u{641}\u{62a}\u{627}\u{62d}.jpg", false),
            ("\u{643}\u{644}\u{645}\u{629} \u{634}\u{643}\u{631}.pdf", false),
            ("\u{62a}\u{633}\u{62c}\u{64a}\u{644} \u{627}\u{644}\u{62f}\u{62e}\u{648}\u{644}.pdf", false),
            ("\u{627}\u{633}\u{62a}\u{631}\u{62f}\u{627}\u{62f} \u{627}\u{644}\u{645}\u{628}\u{644}\u{63a}.pdf", false),
            ("\u{631}\u{642}\u{645} \u{627}\u{644}\u{62c}\u{648}\u{627}\u{644}.txt", false),
            ("\u{633}\u{631}\u{64a}\u{631} \u{627}\u{644}\u{623}\u{637}\u{641}\u{627}\u{644}.jpg", false),
        ] {
            let path = format!("C:\\Users\\Me\\{name}");
            let wanted = if refused { Err(SECRET) } else { Ok(path.clone()) };
            assert_eq!(by_name(&path), wanted, "{name}");
        }
    }

    /// Words that are harmless alone, and those next to which they are not.
    #[test]
    fn recovery_seed_and_keys_count_only_where_they_mean_a_secret() {
        for (name, refused) in [
            ("Data recovery guide.pdf", false),
            ("recovery codes.txt", true),
            ("GitHub-Recovery.txt", false),
            ("GitHub-Recovery-Code.txt", true),
            ("Recovery Key.pdf", true),
            ("Keys for recovery.txt", true),
            ("recovery phrase.txt", true),
            ("wallet recovery.docx", true),
            ("recoveryphrase.txt", true),
            ("seed list.txt", false),
            ("Seed Catalogue 2026.pdf", false),
            ("seed phrase.txt", true),
            ("seed words.txt", true),
            ("my_wallet_seed.txt", true),
            ("walletSeed.txt", true),
            ("seedwords.txt", true),
            ("wallet.jpg", false),
            ("phrase book.pdf", false),
            ("Piano keys lesson.pdf", false),
            ("SSH-Keys.txt", true),
            ("SSHKeys.txt", true),
            ("access keys.txt", true),
            ("me_accessKeys.csv", true),
            ("Key for api.txt", true),
            ("Master Key.txt", true),
            ("masterkey.txt", true),
            ("Windows license key.txt", true),
            ("licence-keys.txt", true),
            ("Product Key.docx", true),
            ("activation key.txt", true),
            ("wallet keys.txt", true),
            ("backup key.txt", true),
            ("encryption_key.txt", true),
            ("ssh notes.txt", false),
            ("access list.pdf", false),
            ("product photos.zip", false),
            ("backup plan.docx", false),
            ("key points.pdf", false),
            ("hotkeys for access.pdf", false),
            ("myKeys.txt", false),
            ("keys.txt", true),
            ("Keys", true),
            ("KEYS.tar.gz", true),
            ("keys (2).txt", true),
            ("keys\\a.txt", true),
            ("Keys\\lesson.pdf", true),
            ("Piano keys\\lesson.pdf", false),
            ("api keys.txt", true),
            ("My Private Keys.txt", true),
            ("my secret plan.txt", true),
            ("bus token.txt", true),
            ("secretary.docx", false),
            ("recovery\\guide.pdf", false),
        ] {
            let path = format!("C:\\Users\\Me\\{name}");
            let wanted = if refused { Err(SECRET) } else { Ok(path.clone()) };
            assert_eq!(by_name(&path), wanted, "{name}");
        }
    }

    #[test]
    fn programs_scripts_and_installers_are_refused() {
        for name in [
            "game.apk",
            "Game.APK",
            "game.xapk",
            "setup.exe",
            "setup.msi",
            "app.msix",
            "a.bat",
            "a.cmd",
            "a.ps1",
            "a.js",
            "a.vbs",
            "a.lnk",
            "photo.jpg.exe",
            "a.scr",
            "a.hta",
            "a.jar",
            "a.reg",
            "a.aab",
            "a.com",
        ] {
            assert_eq!(by_name(&format!("C:\\Users\\Me\\{name}")), Err(PROGRAM), "{name}");
        }
        assert!(by_name(r"C:\Users\Me\app.exe\readme.txt").is_ok(), "only what the file itself is");
    }

    #[test]
    fn tethers_own_folders_are_refused_wherever_they_are() {
        let own = [PathBuf::from(r"D:\Data\Tether")];
        assert_eq!(may_send(r"d:\data\tether\settings.json", &own), Err(PRIVATE));
        assert_eq!(may_send(r"D:\Data\Tether\clipboard\log", &own), Err(PRIVATE));
        assert!(!inside(r"D:\Data\Tether2\a.txt", &own[0]));
        assert!(!inside(r"D:\Data", &own[0]));
    }

    #[cfg(windows)]
    mod disk {
        use super::super::*;

        /// The folder as Windows writes it: the one for temporary files can have a short
        /// name in it.
        fn folder() -> (tempfile::TempDir, String) {
            // The usual name starts with a dot, and that is refused.
            let dir = tempfile::Builder::new().prefix("tether").tempdir().unwrap();
            let real = std::fs::canonicalize(dir.path()).unwrap();
            let real = real.to_str().unwrap().trim_start_matches(r"\\?\").to_string();
            let inner = format!(r"{real}\files");
            std::fs::create_dir(&inner).unwrap();
            (dir, inner)
        }

        #[test]
        fn a_file_that_is_there_passes_and_everything_else_does_not() {
            let (_dir, files) = folder();
            let path = format!(r"{files}\photo.jpg");
            assert_eq!(on_disk(&path), Err(MISSING));
            std::fs::write(&path, b"x").unwrap();
            assert_eq!(on_disk(&path), Ok(path.clone()));
            assert_eq!(on_disk(&path.to_uppercase()), Ok(path), "the true name for any case");
            assert_eq!(on_disk(&files), Err(FOLDER));
        }

        /// Windows opens the file under any spelling, so its true name counts.
        #[test]
        fn another_spelling_of_the_name_changes_nothing() {
            let (_dir, files) = folder();
            for (real, asked) in [
                ("api_key.txt", ["aPi_kEy.txt", "API_KEY.TXT", "aPI_KeY.tXt"]),
                ("myApiKey.txt", ["myapikey.txt", "MYAPIKEY.TXT", "mYaPiKeY.txt"]),
                ("recovery codes.txt", ["rEcovery cOdes.txt", "RECOVERY CODES.TXT", "recoverY codeS.txt"]),
                ("token.txt", ["tOkEn.txt", "TOKEN.txt", "ToKeN.txt"]),
                ("keys.txt", ["kEys.txt", "KEYS.txt", "keYs.txt"]),
                ("my secret.txt", ["my sEcret.txt", "MY SECRET.TXT", "mY seCret.txt"]),
                ("password.txt", ["PassWord.txt", "pAsSwOrD.txt", "PASSWORD.TXT"]),
            ] {
                std::fs::write(format!(r"{files}\{real}"), b"x").unwrap();
                for name in [real].into_iter().chain(asked) {
                    assert_eq!(may_send(&format!(r"{files}\{name}"), &[]), Err(SECRET), "{name} for {real}");
                }
            }
            let real = format!(r"{files}\Piano keys lesson.pdf");
            std::fs::write(&real, b"x").unwrap();
            for name in ["Piano keys lesson.pdf", "piano kEys LESSON.pdf"] {
                let gets = may_send(&format!(r"{files}\{name}"), &[]);
                assert_eq!(gets, Ok(PathBuf::from(&real)), "{name} goes under its true name");
            }
        }

        #[test]
        fn a_link_on_the_way_is_refused() {
            let (_dir, files) = folder();
            let real = format!(r"{files}\real");
            std::fs::create_dir(&real).unwrap();
            std::fs::write(format!(r"{real}\a.txt"), b"x").unwrap();
            assert_eq!(on_disk(&format!(r"{real}\a.txt")), Ok(format!(r"{real}\a.txt")));
            // A junction needs no rights.
            let junction = format!(r"{files}\there");
            let made = std::process::Command::new("cmd")
                .args(["/c", "mklink", "/J", &junction, &real])
                .stdout(std::process::Stdio::null())
                .status()
                .unwrap();
            assert!(made.success());
            assert!(std::path::Path::new(&format!(r"{junction}\a.txt")).is_file());
            assert_eq!(on_disk(&format!(r"{junction}\a.txt")), Err(LINK));
            // A link to a file needs a right that not every account has.
            let link = format!(r"{files}\b.txt");
            if std::os::windows::fs::symlink_file(format!(r"{real}\a.txt"), &link).is_ok() {
                assert_eq!(on_disk(&link), Err(LINK));
            }
        }
    }
}

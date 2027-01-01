//! Only for the Windows test run (ci/smoke.ps1); it is not part of the app.
//!
//! `seed <folder> <count>`: fill an empty history with `count` items.
//! `winv-on` / `restart-explorer`: the Win+V calls the settings page makes.
//! `pair-phone <app data> <local app data> <phone folder>`: write what pairing would,
//! so that a pretend phone on this machine can talk to the installed app.
//! `phone <phone folder> ...`: be that phone (copy, sync, offer, fetch).

use std::net::{Ipv4Addr, SocketAddr};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tether_clip::{Capture, Content, Device, KeyProtector, Limits, Protector, Store, Tab};
use tether_link::{Fingerprint, Identity, PairedPhone, PhoneStore, Session, DEFAULT_PORT};
use tether_sync::{Progress, Replica};
use tether_win::{winv, Dpapi};

const NO_LIMITS: Limits = Limits { text_days: 0, photo_days: 0, video_days: 0, file_days: 0, max_bytes: 0 };

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

fn say<E: std::fmt::Debug>(e: E) -> String {
    format!("{e:?}")
}

fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    std::fs::create_dir_all(path.parent().ok_or("no folder")?).map_err(say)?;
    std::fs::write(path, data).map_err(say)
}

/// The PC's key and the list of paired phones, as the app writes them itself.
fn pair(app_data: &Path, local: &Path, phone: &Path) -> Result<(), String> {
    let pc = Identity::generate()?;
    let identity = Identity::generate()?;
    write(&local.join("phone-key.bin"), &Dpapi.protect(&pc.to_bytes())?)?;
    write(&phone.join("phone.bin"), &identity.to_bytes())?;
    write(&phone.join("pc.txt"), pc.fingerprint().to_hex().as_bytes())?;
    std::fs::create_dir_all(app_data).map_err(say)?;
    let record = PairedPhone {
        fingerprint: identity.fingerprint(),
        name: "Test phone".into(),
        paired_at: now() / 1000,
        own: None,
        added_by: None,
    };
    PhoneStore::add(&Mutex::new(PhoneStore::load(app_data.join("phones.json"))), record).map_err(say)
}

struct Phone {
    store: Store,
    replica: Replica,
    session: Session,
}

impl Phone {
    fn open(dir: &Path) -> Result<Self, String> {
        let identity = Identity::from_bytes(&std::fs::read(dir.join("phone.bin")).map_err(say)?).ok_or("bad key")?;
        let pc = std::fs::read_to_string(dir.join("pc.txt")).map_err(say)?;
        let pc = Fingerprint::from_hex(&pc).ok_or("bad fingerprint")?;
        let (mut store, _) = Store::open(&dir.join("store"), &KeyProtector::new(&[7; 32])).map_err(say)?;
        store.set_device(Device::Phone);
        store.set_sharing(true);
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, DEFAULT_PORT));
        let mut session = Session::connect(&identity, pc, address).map_err(say)?;
        session.info().map_err(say)?;
        Ok(Self { store, replica: Replica::open(&dir.join("replica.json")), session })
    }

    fn sync(&mut self) -> Result<(), String> {
        self.replica.sync(&mut self.store, &mut self.session, &NO_LIMITS, &now).map(|_| ()).map_err(say)
    }

    fn copy(&mut self, content: Content) -> Result<(), String> {
        self.store.add(Capture { content, private: false }, now()).map_err(say)?;
        self.sync()
    }

    /// Put a file in the history, then send it when the PC asks.
    fn offer(&mut self, file: &str, secs: u64) -> Result<(), String> {
        let bytes = std::fs::metadata(file).map_err(say)?.len();
        self.copy(Content::Files { paths: vec![file.to_owned()], bytes })?;
        println!("offered");
        let until = Instant::now() + Duration::from_secs(secs);
        while Instant::now() < until {
            let news = self.replica.waiter().wait(&mut self.session, 5, &now).map_err(say)?;
            if news.changes {
                self.sync()?;
            }
            if let Some(id) = news.wanted.first() {
                loop {
                    match self.replica.upload_step(&self.store, &mut self.session, id, &now).map_err(say)? {
                        Progress::Going { .. } => {}
                        Progress::Done => {
                            println!("sent");
                            return Ok(());
                        }
                        other => return Err(format!("{other:?}")),
                    }
                }
            }
        }
        Err("the PC never asked for the file".into())
    }

    /// Fetch every file item the PC has, as Transfer on the phone would.
    fn fetch(&mut self, folder: &Path) -> Result<(), String> {
        self.sync()?;
        let items = self.store.list(Tab::History, "", 0, 100).items;
        for item in items.iter().filter(|i| i.away && i.file_count > 0) {
            loop {
                let step = self.replica.download_step(&mut self.store, &mut self.session, &item.id, folder, &now);
                match step.map_err(say)? {
                    Progress::Going { .. } => {}
                    Progress::Done => break,
                    other => return Err(format!("{other:?}")),
                }
            }
            println!("fetched {}", item.preview);
        }
        Ok(())
    }

    fn print(&self) {
        for item in self.store.list(Tab::History, "", 0, 20).items {
            println!("item away={} from_phone={} {}", item.away, item.from_phone, item.preview);
        }
    }
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["seed", folder, count] => {
            let count: u64 = count.parse().map_err(|_| "bad count")?;
            let (mut store, _) = Store::open(folder.as_ref(), &Dpapi).map_err(say)?;
            let now = now();
            for i in 0..count {
                let text = format!("needle-{i} a line of ordinary copied text, number {i} of {count}");
                let capture = Capture { content: Content::Text { text, html: None, rtf: None }, private: false };
                // A minute apart, the last one newest.
                store.add(capture, now - (count - i) * 60_000).map_err(say)?;
            }
            println!("{} items", store.len());
            Ok(())
        }
        ["winv-on"] => winv::enable(),
        ["restart-explorer"] => winv::restart_explorer(),
        ["pair-phone", app_data, local, phone] => pair(app_data.as_ref(), local.as_ref(), phone.as_ref()),
        ["phone", dir, "copy", text] => {
            let mut phone = Phone::open(dir.as_ref())?;
            phone.copy(Content::Text { text: text.to_owned(), html: None, rtf: None })
        }
        ["phone", dir, "sync"] => {
            let mut phone = Phone::open(dir.as_ref())?;
            phone.sync()?;
            phone.print();
            Ok(())
        }
        ["phone", dir, "offer", file, secs] => {
            Phone::open(dir.as_ref())?.offer(file, secs.parse().map_err(|_| "bad seconds")?)
        }
        ["phone", dir, "fetch", folder] => Phone::open(dir.as_ref())?.fetch(folder.as_ref()),
        _ => Err("usage: seed | winv-on | restart-explorer | pair-phone | phone".into()),
    }
}

//! The Start menu's apps: Windows' own "Applications" folder, which holds desktop
//! programs and apps from the Store alike. Its entries are read, drawn and started as
//! shell items, never through a command line.

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::UNIX_EPOCH;

use tether_link::CommandError;
use windows::core::{Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{PROPERTYKEY, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, DeleteObject, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB,
    DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::Storage::FileSystem::GetDriveTypeW;
use windows::Win32::System::Com::{CoTaskMemFree, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, BHID_SFUIObject, FOLDERID_AppsFolder, IEnumShellItems, IExtractIconW, IShellItem, IShellItem2,
    IShellItemImageFactory, SHCreateItemInKnownFolder, SHDefExtractIconW, SHGetIDListFromObject, SHGetKnownFolderItem,
    ShellExecuteExW, GIL_NOTFILENAME, KF_FLAG_DEFAULT, SEE_MASK_FLAG_NO_UI, SEE_MASK_INVOKEIDLIST, SEE_MASK_NOASYNC,
    SHELLEXECUTEINFOW, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING, SIIGBF_ICONONLY, SIIGBF_SCALEUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DestroyIcon, GetIconInfo, ASFW_ANY, HICON, ICONINFO, SHOW_WINDOW_CMD, SW_SHOWNORMAL,
};

use super::com::Com;
use super::{input, refused};
use crate::machine::{AppShell, StartApp};
use crate::picture::{self, Bitmap, SIDE};

const fn key(set: u128, pid: u32) -> PROPERTYKEY {
    PROPERTYKEY { fmtid: GUID::from_u128(set), pid }
}
const LINK_TARGET: PROPERTYKEY = key(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25, 2);
const LINK_ARGUMENTS: PROPERTYKEY = key(0x436f2667_14e2_4feb_b30a_146c53b5b674, 100);
/// Holds the version too.
const PACKAGE_FULL_NAME: PROPERTYKEY = key(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3, 21);

/// Wider or higher than any icon Windows gives for the size asked.
const MOST_PIXELS: i32 = 1024;

pub struct StartMenu {
    /// What [`AppShell::keys`] found. Let go before COM is.
    items: HashMap<String, IShellItem>,
    _com: Com,
}

impl StartMenu {
    pub fn new() -> Self {
        // The shell's parts expect a thread of this kind.
        let com = Com::new(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        Self { items: HashMap::new(), _com: com }
    }

    fn item(&self, key: &str) -> windows::core::Result<IShellItem> {
        match self.items.get(key) {
            Some(item) => Ok(item.clone()),
            // SAFETY: the text outlives the call.
            None => unsafe { SHCreateItemInKnownFolder(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, &HSTRING::from(key)) },
        }
    }

    /// `show` is how the app is told to show its window.
    fn start(&self, key: &str, show: SHOW_WINDOW_CMD) -> Result<(), CommandError> {
        let item = self.item(key).map_err(|_| CommandError::Invalid)?;
        // SAFETY: the list made here is freed below, after the call that uses it.
        unsafe {
            let list = SHGetIDListFromObject(&item).map_err(|_| CommandError::Invalid)?;
            let mut info = SHELLEXECUTEINFOW {
                cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
                // INVOKEIDLIST: do what its menu in Start does first. NOASYNC: this thread
                // ends right after. NO_UI: a failure is told on the phone, not on the PC;
                // Windows' question about administrator rights is still asked.
                fMask: SEE_MASK_INVOKEIDLIST | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
                lpIDList: list.cast(),
                nShow: show.0,
                ..Default::default()
            };
            let started = ShellExecuteExW(&mut info);
            CoTaskMemFree(Some(list.cast()));
            started.map_err(|e| refused("opening an app", e))
        }
    }
}

impl AppShell for StartMenu {
    fn keys(&mut self) -> Vec<String> {
        // SAFETY: plain COM calls on objects held here.
        let items: windows::core::Result<IEnumShellItems> = unsafe {
            SHGetKnownFolderItem::<IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)
                .and_then(|folder| folder.BindToHandler(None, &BHID_EnumItems))
        };
        let items = match items {
            Ok(items) => items,
            Err(e) => {
                refused("listing the apps", e);
                return Vec::new();
            }
        };
        let mut keys = Vec::new();
        loop {
            let mut next = [const { None }; 32];
            let mut got = 0;
            // SAFETY: `next` and `got` outlive the call. The last round says "fewer than asked".
            let _ = unsafe { items.Next(&mut next, Some(&mut got)) };
            if got == 0 {
                return keys;
            }
            for item in next.into_iter().flatten() {
                // SAFETY: as above.
                if let Some(key) = unsafe { item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING) }.ok().and_then(text) {
                    if self.items.insert(key.clone(), item).is_none() {
                        keys.push(key);
                    }
                }
            }
        }
    }

    fn read(&mut self, key: &str) -> Option<StartApp> {
        let item: IShellItem2 = self.item(key).ok()?.cast().ok()?;
        // SAFETY: plain COM calls; `text` frees what they give. A property that is not
        // there is an error.
        let (name, value) = unsafe {
            (item.GetDisplayName(SIGDN_NORMALDISPLAY).ok().and_then(text)?, |key: &PROPERTYKEY| {
                item.GetString(key).ok().and_then(text)
            })
        };
        let (target, package) = (value(&LINK_TARGET), value(&PACKAGE_FULL_NAME));
        let store = package.is_some();
        let look = package.or_else(|| target.as_deref().map(|t| format!("{t} {}", changed(t)))).unwrap_or_default();
        Some(StartApp { key: key.into(), name, target, arguments: value(&LINK_ARGUMENTS), store, look })
    }

    fn icon(&mut self, key: &str) -> Option<Vec<u8>> {
        let item = self.item(key).ok()?;
        // Asked for the picture outright, the shell keeps every icon it ever drew in this
        // process, at 256 x 256: tens of megabytes for one Start menu. Only when there is
        // no other way to one that is large enough.
        let own = extracted(&item);
        if own.as_ref().is_none_or(|p| p.width < SIDE) {
            if let Some(png) = drawn(&item).and_then(|p| picture::png(&picture::unframed(p))) {
                return Some(png);
            }
        }
        picture::png(&own?)
    }

    fn open(&mut self, key: &str) -> Result<(), CommandError> {
        // Windows lets only the program that had the last input bring a window forward,
        // or hand that on. That is Tether after an input that does nothing.
        input::nothing();
        // SAFETY: no pointers. Refused, the window may open behind the others.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        self.start(key, SW_SHOWNORMAL)
    }
}

/// What the Start menu calls the app with this key, if it has it. From any thread with COM.
pub fn name_of(key: &str) -> Option<String> {
    // SAFETY: the text outlives the call, and `text` frees what comes back.
    unsafe {
        let item: IShellItem =
            SHCreateItemInKnownFolder(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, &HSTRING::from(key)).ok()?;
        item.GetDisplayName(SIGDN_NORMALDISPLAY).ok().and_then(text)
    }
}

/// Takes over a text that the shell gave.
fn text(from: PWSTR) -> Option<String> {
    if from.is_null() {
        return None;
    }
    // SAFETY: a text of the shell's, ended by a zero and freed once, here.
    unsafe {
        let text = from.to_string().ok();
        CoTaskMemFree(Some(from.0 as *const c_void));
        text.filter(|t| !t.is_empty())
    }
}

/// Something that differs after the file was replaced. Only for a disk inside the PC: one
/// in the network may take a minute to say that it is not there.
fn changed(path: &str) -> String {
    let bytes = path.as_bytes();
    if bytes.len() < 3 || !bytes[0].is_ascii_alphabetic() || &bytes[1..3] != b":\\" {
        return String::new();
    }
    const FIXED: u32 = 3;
    // SAFETY: the text outlives the call.
    if unsafe { GetDriveTypeW(&HSTRING::from(&path[..3])) } != FIXED {
        return String::new();
    }
    let Ok(file) = std::fs::metadata(path) else { return String::new() };
    let when = file.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
    format!("{} {}", file.len(), when.map_or(0, |t| t.as_millis()))
}

/// The icon as the entry hands it out itself, at our size.
fn extracted(item: &IShellItem) -> Option<Bitmap> {
    let mut file = [0u16; 1024];
    let (mut index, mut flags) = (0, 0);
    // SAFETY: the buffers outlive the calls, which end the text with a zero; the icons
    // that come back are let go of by `Icon`.
    let icon = unsafe {
        let from: IExtractIconW = item.BindToHandler(None, &BHID_SFUIObject).ok()?;
        from.GetIconLocation(0, &mut file, &mut index, &mut flags).ok()?;
        let file = PCWSTR(file.as_ptr());
        let mut icon = Icon(HICON::default());
        // Out of a file, Windows picks the best size; the entry itself often only has 32.
        if flags & GIL_NOTFILENAME == 0 {
            let _ = SHDefExtractIconW(file, index, flags, Some(&mut icon.0), None, SIDE as u32);
        }
        if icon.0.is_invalid() {
            let _ = from.Extract(file, index as u32, Some(&mut icon.0), None, SIDE as u32);
        }
        icon
    };
    let mut parts = ICONINFO::default();
    // SAFETY: the two bitmaps it makes are ours, and `Owned` lets go of them.
    unsafe { GetIconInfo(icon.0, &mut parts) }.ok()?;
    let (color, mask) = (Owned(parts.hbmColor), Owned(parts.hbmMask));
    let mut picture = pixels(&color)?;
    picture.straight = true;
    if picture.bgra.iter().skip(3).step_by(4).all(|a| *a == 0) {
        // An old icon: its mask says what is see-through, in white.
        let mask = pixels(&mask).filter(|m| m.bgra.len() == picture.bgra.len())?;
        for (pixel, mask) in picture.bgra.as_chunks_mut::<4>().0.iter_mut().zip(mask.bgra.as_chunks::<4>().0) {
            pixel[3] = !mask[0];
        }
    }
    Some(picture)
}

/// The icon as the shell draws it.
fn drawn(item: &IShellItem) -> Option<Bitmap> {
    let item: IShellItemImageFactory = item.cast().ok()?;
    let size = SIZE { cx: SIDE as i32, cy: SIDE as i32 };
    // SAFETY: a plain COM call; `Owned` lets go of the bitmap.
    pixels(&Owned(unsafe { item.GetImage(size, SIIGBF_ICONONLY | SIIGBF_SCALEUP) }.ok()?))
}

struct Icon(HICON);

impl Drop for Icon {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: ours alone.
            let _ = unsafe { DestroyIcon(self.0) };
        }
    }
}

struct Owned(HBITMAP);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: ours, and no longer selected anywhere.
        let _ = unsafe { DeleteObject(self.0.into()) };
    }
}

fn pixels(bitmap: &Owned) -> Option<Bitmap> {
    let mut about = BITMAP::default();
    // SAFETY: `about` is as large as said.
    let got =
        unsafe { GetObjectW(bitmap.0.into(), size_of::<BITMAP>() as i32, Some((&mut about as *mut BITMAP).cast())) };
    let (width, height) = (about.bmWidth, about.bmHeight.abs());
    if got == 0 || !(1..=MOST_PIXELS).contains(&width) || !(1..=MOST_PIXELS).contains(&height) {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // Negative: the top row first.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bgra = vec![0u8; width as usize * height as usize * 4];
    // SAFETY: the buffer holds that many rows of 32-bit pixels; the drawing context is
    // deleted here.
    let rows = unsafe {
        let dc = CreateCompatibleDC(None);
        let rows = GetDIBits(dc, bitmap.0, 0, height as u32, Some(bgra.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteDC(dc);
        rows
    };
    (rows == height).then_some(Bitmap { width: width as usize, height: height as usize, bgra, straight: false })
}

/// Run by hand. They print counts, never what is on the PC.
#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GetProcessHandleCount, GR_GDIOBJECTS, GR_USEROBJECTS,
    };

    use super::*;
    use crate::apps::{self, LeftOut};

    /// Memory of its own in KB, GDI, USER and other handles.
    fn used() -> (usize, u32, u32, u32) {
        let mut memory = PROCESS_MEMORY_COUNTERS::default();
        // SAFETY: about this process, into a record of the size said.
        unsafe {
            let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut memory, size_of_val(&memory) as u32);
            let mut others = 0;
            let _ = GetProcessHandleCount(GetCurrentProcess(), &mut others);
            let count = |what| GetGuiResources(GetCurrentProcess(), what);
            (memory.PagefileUsage / 1024, count(GR_GDIOBJECTS), count(GR_USEROBJECTS), others)
        }
    }

    fn all(menu: &mut StartMenu) -> Vec<StartApp> {
        let keys = menu.keys();
        keys.iter().filter_map(|k| menu.read(k)).collect()
    }

    #[test]
    #[ignore = "reads this PC's Start menu"]
    fn the_real_start_menu_in_numbers() {
        println!("memory KB, GDI, USER, other handles at the start: {:?}", used());
        let mut handles = 0;
        for round in 1..=10 {
            // As in the app: a thread with a shell of its own for the list, and for each
            // message of twelve icons.
            let (entries, took) = std::thread::spawn(|| {
                let began = Instant::now();
                let mut menu = StartMenu::new();
                let keys = menu.keys();
                let listed = began.elapsed();
                let entries: Vec<StartApp> = keys.iter().filter_map(|k| menu.read(k)).collect();
                assert_eq!(entries.len(), keys.len(), "entries that cannot be read");
                (entries, (listed, began.elapsed()))
            })
            .join()
            .unwrap();
            let (list, keys) = apps::list(&entries);
            if round == 1 {
                numbers(&entries, list.apps.len());
            }
            let wanted: Vec<String> = list.apps.iter().map(|a| keys[&a.id].clone()).collect();
            let began = Instant::now();
            let mut longest = (Duration::ZERO, Duration::ZERO);
            let mut icons: Vec<Option<Vec<u8>>> = Vec::new();
            for twelve in wanted.chunks(12) {
                let twelve = twelve.to_vec();
                let message = Instant::now();
                let (some, one) = std::thread::spawn(move || {
                    let mut menu = StartMenu::new();
                    let mut longest = Duration::ZERO;
                    let icon = |key: &String| {
                        let one = Instant::now();
                        let icon = menu.icon(key);
                        longest = longest.max(one.elapsed());
                        icon
                    };
                    (twelve.iter().map(icon).collect::<Vec<_>>(), longest)
                })
                .join()
                .unwrap();
                icons.extend(some);
                longest = (longest.0.max(one), longest.1.max(message.elapsed()));
            }
            let all = began.elapsed();
            let sizes: Vec<usize> = icons.iter().flatten().map(Vec::len).collect();
            assert!(sizes.iter().all(|s| *s <= tether_link::types::MAX_ICON_PNG));
            if let (1, Some(to)) = (round, std::env::var_os("TETHER_ICON_SHEET")) {
                sheet(&icons, std::path::Path::new(&to));
            }
            println!(
                "round {round}: listed in {:?}, all read in {:?}; {} icons, {} without, in {all:?} \
                 (longest icon {:?}, longest twelve {:?}); {} KB in all, largest {} bytes",
                took.0,
                took.1,
                sizes.len(),
                icons.len() - sizes.len(),
                longest.0,
                longest.1,
                sizes.iter().sum::<usize>() / 1024,
                sizes.iter().max().unwrap_or(&0),
            );
            drop((icons, entries));
            println!("memory KB, GDI, USER, other handles after round {round}: {:?}", used());
            // The first rounds leave what Windows itself keeps for a program.
            assert!(round <= 3 || used().1 <= handles + 5, "bitmaps are left behind");
            if round <= 3 {
                handles = used().1;
            }
        }
    }

    fn numbers(entries: &[StartApp], kept: usize) {
        let of = |why, by_key: bool| {
            let is = |e: &&StartApp| apps::left_out(e) == Some(why) && (!by_key || e.target.is_none());
            entries.iter().filter(is).count()
        };
        let left = [LeftOut::Website, LeftOut::Document, LeftOut::Uninstaller, LeftOut::Reading];
        println!(
            "{} entries, {} from the Store; kept {kept}, one row for two {}, left out {:?}, of these by the key \
             alone {:?}",
            entries.len(),
            entries.iter().filter(|e| e.store).count(),
            entries.iter().filter(|e| apps::left_out(e).is_none()).count() - kept,
            left.map(|why| (why, of(why, false))),
            left.map(|why| (why, of(why, true))),
        );
    }

    /// Twelve icons from all over the list in one picture, on light and on dark.
    fn sheet(icons: &[Option<Vec<u8>>], to: &std::path::Path) {
        const COLUMNS: usize = 6;
        const CELL: usize = SIDE + 16;
        let there: Vec<&Vec<u8>> = icons.iter().flatten().collect();
        let (width, height) = (COLUMNS * CELL, 4 * CELL);
        let mut out = vec![0u8; width * height * 3];
        for (n, pixel) in out.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            pixel.fill(if n / width < height / 2 { 245 } else { 28 });
        }
        for n in 0..24 {
            let png = there[(n % 12) * there.len() / 12];
            let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
            let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
            reader.next_frame(&mut rgba).unwrap();
            for (at, p) in rgba.as_chunks::<4>().0.iter().enumerate() {
                let x = n % COLUMNS * CELL + 8 + at % SIDE;
                let y = n / COLUMNS * CELL + 8 + at / SIDE;
                for c in 0..3 {
                    let under = &mut out[(y * width + x) * 3 + c];
                    *under =
                        ((u32::from(p[c]) * u32::from(p[3]) + u32::from(*under) * (255 - u32::from(p[3]))) / 255) as u8;
                }
            }
        }
        let mut encoder = png::Encoder::new(std::fs::File::create(to).unwrap(), width as u32, height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.write_header().unwrap().write_image_data(&out).unwrap();
    }

    /// Every id must lead back to its entry also in a new process, without a list read
    /// just before.
    #[test]
    #[ignore = "reads this PC's Start menu"]
    fn every_entry_is_found_again_by_its_name_for_windows() {
        let mut menu = StartMenu::new();
        let entries = all(&mut menu);
        let mut fresh = StartMenu::new();
        let lost = entries.iter().filter(|e| fresh.read(&e.key).is_none_or(|again| again != **e)).count();
        let again = all(&mut StartMenu::new());
        println!("{} entries, {lost} not found again", entries.len());
        assert_eq!(lost, 0);
        assert!(apps::list(&entries).0 == apps::list(&again).0);
        assert!(fresh.read("Tether.NoSuchApp").is_none());
        assert_eq!(fresh.start("Tether.NoSuchApp", SW_SHOWNORMAL), Err(CommandError::Invalid));
    }

    /// Starts Windows' Character Map as a phone would have it started, and ends it. Does
    /// so only when this program itself was started on a desktop that nobody sees, whose
    /// name begins with "tether-hidden": what it starts then appears there too.
    #[test]
    #[ignore = "starts Character Map, on a hidden desktop only"]
    fn an_app_starts_by_its_entry() {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
        use windows::Win32::System::StationsAndDesktops::{
            EnumDesktopWindows, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME,
        };
        use windows::Win32::System::Threading::{
            GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32,
            PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
        };
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowThreadProcessId, SW_HIDE};

        unsafe extern "system" fn each(window: HWND, pids: LPARAM) -> BOOL {
            let mut pid = 0;
            // SAFETY: `pids` is the list below, which outlives the enumeration.
            unsafe {
                GetWindowThreadProcessId(window, Some(&mut pid));
                (*(pids.0 as *mut Vec<u32>)).push(pid);
            }
            true.into()
        }
        // SAFETY: reads the name of this thread's desktop into a buffer of the size said.
        let desktop = unsafe { GetThreadDesktop(GetCurrentThreadId()) }.unwrap();
        let mut name = [0u16; 64];
        let size = size_of_val(&name) as u32;
        unsafe { GetUserObjectInformationW(HANDLE(desktop.0), UOI_NAME, Some(name.as_mut_ptr().cast()), size, None) }
            .unwrap();
        assert!(String::from_utf16_lossy(&name).starts_with("tether-hidden"), "somebody would see it");

        let mut menu = StartMenu::new();
        let is_it = |e: &StartApp| e.target.as_ref().is_some_and(|t| t.to_lowercase().ends_with("\\charmap.exe"));
        let entry = all(&mut menu).into_iter().find(is_it).expect("Character Map in the Start menu");
        let began = Instant::now();
        menu.start(&entry.key, SW_HIDE).unwrap();
        println!("started in {:?}", began.elapsed());
        let ended = loop {
            let mut pids: Vec<u32> = Vec::new();
            // SAFETY: the list outlives the enumeration; every handle is closed.
            let ended = unsafe {
                let _ = EnumDesktopWindows(Some(desktop), Some(each), LPARAM(&mut pids as *mut _ as isize));
                pids.iter().find_map(|pid| {
                    let rights = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE;
                    let process = OpenProcess(rights, false, *pid).ok()?;
                    let mut path = [0u16; 512];
                    let mut length = path.len() as u32;
                    let path_text = PWSTR(path.as_mut_ptr());
                    let _ = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path_text, &mut length);
                    let it = String::from_utf16_lossy(&path[..length as usize]).to_lowercase();
                    let ended = it.ends_with("\\charmap.exe").then(|| TerminateProcess(process, 0).is_ok());
                    let _ = CloseHandle(process);
                    ended
                })
            };
            if ended.is_some() || began.elapsed() > Duration::from_secs(10) {
                break ended;
            }
            std::thread::sleep(Duration::from_millis(50));
        };
        println!("its window was there after {:?}; ended: {ended:?}", began.elapsed());
        assert_eq!(ended, Some(true));
    }
}

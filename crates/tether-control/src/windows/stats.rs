//! Readings of the PC, made only when asked. While someone keeps asking, the last
//! reading is kept so that the next one needs no wait; nothing runs in between.
//!
//! There is no processor temperature here: Windows has no source for it that a program
//! without administrator rights can rely on. Where the person has turned it on, it comes from
//! [`crate::heat`] and is put with these.

use std::ffi::c_void;
use std::fmt::Write as _;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use tether_link::types::{Stats, Usage};
use windows::core::{s, w, PCWSTR};
use windows::Wdk::Graphics::Direct3D::{
    D3DKMTCloseAdapter, D3DKMTOpenAdapterFromLuid, D3DKMTQueryAdapterInfo, D3DKMT_ADAPTERADDRESS, D3DKMT_ADAPTERTYPE,
    D3DKMT_ADAPTER_PERFDATA, D3DKMT_CLOSEADAPTER, D3DKMT_OPENADAPTERFROMLUID, D3DKMT_QUERYADAPTERINFO,
    KMTQAITYPE_ADAPTERADDRESS, KMTQAITYPE_ADAPTERPERFDATA, KMTQAITYPE_ADAPTERTYPE, KMTQUERYADAPTERINFOTYPE,
};
use windows::Win32::Foundation::{FreeLibrary, FILETIME, HMODULE, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT, PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use windows::Win32::System::Power::{CallNtPowerInformation, ProcessorInformation, PROCESSOR_POWER_INFORMATION};
use windows::Win32::System::SystemInformation::{
    GetTickCount64, GetWindowsDirectoryW, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};

use crate::stats::{busy_percent, disk_list, gpu_list, is_virtual, net_rate, Card, Device, Traffic};

/// Between the two readings a first answer needs.
const BETWEEN: Duration = Duration::from_millis(500);
/// The shortest time a rate is measured over.
const SHORTEST: Duration = Duration::from_millis(250);
/// After a longer gap the last reading is too old to measure from.
const KEPT: Duration = Duration::from_secs(5);
/// Lets a counter go above 100, as a boosting processor does.
const NO_CAP: u32 = 0x0000_8000;
const NVIDIA: u32 = 0x10DE;
/// `GetDriveTypeW`'s answer for a disk inside the PC.
const FIXED: u32 = 3;

fn ticks(t: FILETIME) -> u64 {
    u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)
}

/// (idle, kernel, user), where kernel includes idle.
fn processor_times() -> Option<(u64, u64, u64)> {
    let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: three values to write to.
    unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.ok()?;
    Some((ticks(idle), ticks(kernel), ticks(user)))
}

fn memory() -> Option<Usage> {
    let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the length is set.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some(Usage { used: status.ullTotalPhys.saturating_sub(status.ullAvailPhys), total: status.ullTotalPhys })
}

/// The space on a drive, from its root such as `C:\`.
fn space(root: &[u16; 4]) -> Option<Usage> {
    let (mut total, mut free) = (0u64, 0u64);
    // SAFETY: a terminated string and two values to write to.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut total), Some(&mut free)) }
        .ok()
        .map(|()| Usage { used: total.saturating_sub(free), total })
}

/// The drive Windows is on: its use and its letter.
fn system_drive() -> (Option<Usage>, Option<String>) {
    let mut folder = [0u16; 260];
    // SAFETY: the buffer's length goes with it.
    let length = unsafe { GetWindowsDirectoryW(Some(&mut folder)) } as usize;
    if length < 3 || length > folder.len() || folder[1] != u16::from(b':') {
        return (None, None);
    }
    let root = [folder[0], folder[1], u16::from(b'\\'), 0];
    (space(&root), Some(String::from_utf16_lossy(&root[..2])))
}

/// Every letter in use with Windows' type for it.
fn letters() -> Vec<([u16; 4], u32)> {
    // SAFETY: returns one bit for each letter.
    let used = unsafe { GetLogicalDrives() };
    (0..26u16)
        .filter(|bit| used & (1 << bit) != 0)
        .map(|bit| {
            let root = [u16::from(b'A') + bit, u16::from(b':'), u16::from(b'\\'), 0];
            // SAFETY: a terminated string.
            (root, unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) })
        })
        .collect()
}

/// The disks inside the PC (and outside ones Windows counts as such).
fn drives() -> Vec<(String, Option<Usage>)> {
    letters()
        .into_iter()
        .filter(|(_, kind)| *kind == FIXED)
        .map(|(root, _)| (String::from_utf16_lossy(&root[..2]), space(&root)))
        .collect()
}

/// The bytes moved by each real network card that is up.
fn traffic() -> Vec<Traffic> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    // SAFETY: Windows allocates the table; it is read and freed here.
    unsafe {
        if GetIfTable2(&mut table).0 != 0 || table.is_null() {
            return Vec::new();
        }
        let rows = std::slice::from_raw_parts((&raw const (*table).Table).cast(), (*table).NumEntries as usize);
        let cards = rows
            .iter()
            .filter(|row: &&windows::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2| {
                // Bit 0 is "real hardware", bit 1 "a filter on top of a card".
                row.InterfaceAndOperStatusFlags._bitfield & 0b11 == 0b01 && row.OperStatus == IfOperStatusUp
            })
            .map(|row| Traffic { card: row.InterfaceLuid.Value, received: row.InOctets, sent: row.OutOctets })
            .collect();
        FreeMibTable(table.cast::<c_void>());
        cards
    }
}

struct Adapter {
    name: String,
    vendor: u32,
    luid: LUID,
    dedicated: u64,
    shared: u64,
    /// Maker, model, board and revision.
    ids: [u32; 4],
    kind: Option<u32>,
    place: Option<(u32, u32, u32)>,
}

/// Every graphics adapter Windows lists, the virtual ones among them.
fn adapters() -> Vec<Adapter> {
    // SAFETY: plain reads of the adapters Windows lists.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return Vec::new() };
        let mut found: Vec<Adapter> = Vec::new();
        for d in (0..16)
            .map_while(|index| factory.EnumAdapters1(index).ok())
            .filter_map(|adapter| adapter.GetDesc1().ok())
            // Not Windows' own software renderer.
            .filter(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .filter(|d| !(d.VendorId == 0x1414 && d.DeviceId == 0x8c))
        {
            if found.iter().any(|a| a.luid == d.AdapterLuid) {
                continue;
            }
            let length = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
            found.push(Adapter {
                name: String::from_utf16_lossy(&d.Description[..length]),
                vendor: d.VendorId,
                luid: d.AdapterLuid,
                dedicated: d.DedicatedVideoMemory as u64,
                shared: d.SharedSystemMemory as u64,
                ids: [d.VendorId, d.DeviceId, d.SubSysId, d.Revision],
                kind: adapter_kind(d.AdapterLuid),
                place: adapter_place(d.AdapterLuid),
            });
        }
        found
    }
}

/// One question to a card's driver through Windows, as Task Manager asks them.
/// `Err` holds Windows' code.
fn ask<T>(luid: LUID, what: KMTQUERYADAPTERINFOTYPE, data: &mut T) -> Result<(), i32> {
    let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: luid, ..Default::default() };
    // SAFETY: the structure lives through the call.
    let status = unsafe { D3DKMTOpenAdapterFromLuid(&mut open) };
    if status.0 < 0 {
        return Err(status.0);
    }
    let mut query = D3DKMT_QUERYADAPTERINFO {
        hAdapter: open.hAdapter,
        Type: what,
        pPrivateDriverData: (&raw mut *data).cast(),
        PrivateDriverDataSize: size_of::<T>() as u32,
    };
    // SAFETY: the data is as long as said; the handle is open and closed once.
    let status = unsafe {
        let status = D3DKMTQueryAdapterInfo(&mut query);
        let _ = D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: open.hAdapter });
        status
    };
    if status.0 < 0 {
        return Err(status.0);
    }
    Ok(())
}

/// The temperature in tenths of a degree, 0 where there is no sensor.
fn driver_temperature(luid: LUID) -> Result<u32, i32> {
    let mut data = D3DKMT_ADAPTER_PERFDATA::default();
    ask(luid, KMTQAITYPE_ADAPTERPERFDATA, &mut data).map(|()| data.Temperature)
}

/// Windows' bits for what kind of adapter it is.
fn adapter_kind(luid: LUID) -> Option<u32> {
    let mut data = D3DKMT_ADAPTERTYPE::default();
    // SAFETY: every bit pattern of the union is a number.
    ask(luid, KMTQAITYPE_ADAPTERTYPE, &mut data).ok().map(|()| unsafe { data.Anonymous.Value })
}

/// Where in the PC it sits: bus, device, function.
fn adapter_place(luid: LUID) -> Option<(u32, u32, u32)> {
    let mut data = D3DKMT_ADAPTERADDRESS::default();
    ask(luid, KMTQAITYPE_ADAPTERADDRESS, &mut data)
        .ok()
        .map(|()| (data.BusNumber, data.DeviceNumber, data.FunctionNumber))
}

/// Windows' performance counters, closed again when dropped.
struct Counters(PDH_HQUERY);

impl Counters {
    fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: a new live query.
        (unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &mut query) } == 0).then_some(Self(query))
    }

    fn add(&self, path: PCWSTR) -> Option<PDH_HCOUNTER> {
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: the query is open and the path is a constant.
        (unsafe { PdhAddEnglishCounterW(self.0, path, 0, &mut counter) } == 0).then_some(counter)
    }

    fn collect(&self) {
        // SAFETY: the query is open. A failure shows as no values later.
        unsafe { PdhCollectQueryData(self.0) };
    }
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: opened in `open`, closed once.
        unsafe { PdhCloseQuery(self.0) };
    }
}

/// A counter's value is only good with status "valid" or "new".
fn value_of(v: &PDH_FMT_COUNTERVALUE) -> Option<f64> {
    if v.CStatus > 1 {
        return None;
    }
    // SAFETY: asked for as a double.
    Some(unsafe { v.Anonymous.doubleValue })
}

fn one(counter: PDH_HCOUNTER, format: PDH_FMT) -> Option<f64> {
    let mut value = PDH_FMT_COUNTERVALUE::default();
    // SAFETY: one value to write to.
    let code = unsafe { PdhGetFormattedCounterValue(counter, format, None, &mut value) };
    (code == 0).then(|| value_of(&value)).flatten()
}

/// Every instance of a wildcard counter, with its name.
fn each(counter: Option<PDH_HCOUNTER>) -> Vec<(String, f64)> {
    let Some(counter) = counter else { return Vec::new() };
    let (mut size, mut count) = (0u32, 0u32);
    // SAFETY: asks for the size only.
    let code = unsafe { PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None) };
    if code != PDH_MORE_DATA || size == 0 {
        return Vec::new();
    }
    // The names follow the items in the same buffer; 64-bit units keep it aligned.
    let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
    let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
    // SAFETY: the buffer is at least `size` bytes; `count` items are written.
    unsafe {
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(items)) != 0 {
            return Vec::new();
        }
        std::slice::from_raw_parts(items, count as usize)
            .iter()
            .filter_map(|item| Some((item.szName.to_string().ok()?, value_of(&item.FmtValue)?)))
            .collect()
    }
}

fn base_mhz() -> Option<u32> {
    windows_registry::LOCAL_MACHINE
        .open(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0")
        .and_then(|key| key.get_u32("~MHz"))
        .ok()
}

/// The speed Windows' power management reports, for where the counter says nothing
/// (some virtual machines). Often only the base speed.
fn reported_mhz() -> Option<u32> {
    // Room for more processors than any home PC has.
    let mut cores = vec![PROCESSOR_POWER_INFORMATION::default(); 512];
    let size = size_of_val(cores.as_slice()) as u32;
    // SAFETY: the buffer is as long as said.
    let status = unsafe {
        CallNtPowerInformation(ProcessorInformation, None, 0, Some(cores.as_mut_ptr().cast::<c_void>()), size)
    };
    (status.0 == 0).then(|| cores.iter().map(|c| c.CurrentMhz).max()).flatten().filter(|mhz| *mhz > 0)
}

/// NVIDIA's own library, installed with its driver. Only ever from System32.
struct Nvml(HMODULE);

impl Drop for Nvml {
    fn drop(&mut self) {
        // SAFETY: loaded once in `nvidia_celsius`.
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

/// The temperature of the first NVIDIA card, for a driver that does not tell Windows.
fn nvidia_celsius() -> Option<i16> {
    type Plain = unsafe extern "C" fn() -> i32;
    type Handle = unsafe extern "C" fn(u32, *mut *mut c_void) -> i32;
    type Temperature = unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32;
    // SAFETY: the signatures are NVML's documented ones; the library stays loaded
    // until everything has returned.
    unsafe {
        let library = Nvml(LoadLibraryExW(w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?);
        let init: Plain = std::mem::transmute(GetProcAddress(library.0, s!("nvmlInit_v2"))?);
        let shutdown: Plain = std::mem::transmute(GetProcAddress(library.0, s!("nvmlShutdown"))?);
        let by_index: Handle = std::mem::transmute(GetProcAddress(library.0, s!("nvmlDeviceGetHandleByIndex_v2"))?);
        let temperature: Temperature = std::mem::transmute(GetProcAddress(library.0, s!("nvmlDeviceGetTemperature"))?);
        if init() != 0 {
            return None;
        }
        let mut device = std::ptr::null_mut();
        let mut degrees = 0;
        // 0 is the sensor on the graphics chip.
        let read = by_index(0, &mut device) == 0 && temperature(device, 0, &mut degrees) == 0;
        shutdown();
        read.then(|| i16::try_from(degrees).ok()).flatten()
    }
}

fn cards(adapters: &[Adapter]) -> Vec<Card> {
    // NVML counts NVIDIA cards only; with two there is no telling which is which.
    let one_nvidia = adapters.iter().filter(|a| a.vendor == NVIDIA && !is_virtual(a.kind)).count() == 1;
    adapters
        .iter()
        .map(|a| {
            let celsius = driver_temperature(a.luid)
                .ok()
                .filter(|tenths| *tenths > 0)
                .and_then(|tenths| i16::try_from((tenths + 5) / 10).ok())
                .or_else(|| (one_nvidia && a.vendor == NVIDIA).then(nvidia_celsius).flatten());
            Card {
                name: a.name.clone(),
                luid: (a.luid.HighPart as u32, a.luid.LowPart),
                dedicated: a.dedicated,
                shared: a.shared,
                celsius,
                device: Device { ids: a.ids, kind: a.kind, place: a.place },
            }
        })
        .collect()
}

/// What a reading is measured from.
struct Sampler {
    counters: Option<Counters>,
    performance: Option<PDH_HCOUNTER>,
    engines: Option<PDH_HCOUNTER>,
    own_memory: Option<PDH_HCOUNTER>,
    borrowed_memory: Option<PDH_HCOUNTER>,
    idle: Option<PDH_HCOUNTER>,
    read: Option<PDH_HCOUNTER>,
    write: Option<PDH_HCOUNTER>,
    adapters: Vec<Adapter>,
    processor: Option<(u64, u64, u64)>,
    network: Vec<Traffic>,
    at: Instant,
}

// SAFETY: a performance query is not tied to the thread that opened it, and the
// sampler is only used while `LAST` is locked.
unsafe impl Send for Sampler {}

static LAST: Mutex<Option<Sampler>> = Mutex::new(None);

impl Sampler {
    /// The first of two samples.
    fn new() -> Self {
        let counters = Counters::open();
        let add = |path| counters.as_ref().and_then(|c| c.add(path));
        let performance = add(w!(r"\Processor Information(_Total)\% Processor Performance"));
        let engines = add(w!(r"\GPU Engine(*)\Utilization Percentage"));
        let own_memory = add(w!(r"\GPU Adapter Memory(*)\Dedicated Usage"));
        let borrowed_memory = add(w!(r"\GPU Adapter Memory(*)\Shared Usage"));
        let idle = add(w!(r"\LogicalDisk(*)\% Idle Time"));
        let read = add(w!(r"\LogicalDisk(*)\Disk Read Bytes/sec"));
        let write = add(w!(r"\LogicalDisk(*)\Disk Write Bytes/sec"));
        if let Some(c) = &counters {
            c.collect();
        }
        Sampler {
            counters,
            performance,
            engines,
            own_memory,
            borrowed_memory,
            idle,
            read,
            write,
            adapters: adapters(),
            processor: processor_times(),
            network: traffic(),
            at: Instant::now(),
        }
    }

    /// Measured since the last sample, which this one replaces.
    fn sample(&mut self) -> Stats {
        let between = self.at.elapsed();
        self.at = Instant::now();
        if let Some(c) = &self.counters {
            c.collect();
        }
        let processor = processor_times();
        let cpu_percent = std::mem::replace(&mut self.processor, processor).zip(processor).and_then(|(then, now)| {
            busy_percent(now.0.saturating_sub(then.0), now.1.saturating_sub(then.1), now.2.saturating_sub(then.2))
        });
        let network = traffic();
        let rates = net_rate(&std::mem::replace(&mut self.network, network), &self.network, between);

        // As Task Manager does it: the base speed times how far above or below it
        // the processor runs.
        let format = PDH_FMT(PDH_FMT_DOUBLE.0 | NO_CAP);
        let cpu_mhz = self
            .performance
            .and_then(|c| one(c, format))
            .zip(base_mhz())
            .map(|(percent, base)| (f64::from(base) * percent / 100.0).round() as u32)
            .filter(|mhz| *mhz > 0)
            .or_else(reported_mhz);
        let (gpus, main) =
            gpu_list(&cards(&self.adapters), &each(self.engines), &each(self.own_memory), &each(self.borrowed_memory));
        // For a phone that shows one card.
        let main = main.and_then(|i| gpus.get(i));
        let (disk, disk_name) = system_drive();

        Stats {
            cpu_percent,
            cpu_mhz,
            cpu_celsius: None,
            memory: memory(),
            gpu_name: main.map(|g| g.name.clone()),
            gpu_percent: main.and_then(|g| g.percent),
            gpu_celsius: main.and_then(|g| g.celsius),
            disk,
            disk_name,
            net_down: rates.map(|r| r.0),
            net_up: rates.map(|r| r.1),
            // SAFETY: reads the time since Windows started.
            uptime_secs: Some(unsafe { GetTickCount64() } / 1000),
            disks: disk_list(drives(), &each(self.idle), &each(self.read), &each(self.write)),
            gpus,
        }
    }
}

pub fn read() -> Stats {
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    match last.as_mut() {
        Some(sampler) if sampler.at.elapsed() <= KEPT => {
            std::thread::sleep(SHORTEST.saturating_sub(sampler.at.elapsed()));
            sampler.sample()
        }
        _ => {
            // The old one goes first, so two are never open.
            *last = None;
            let sampler = last.insert(Sampler::new());
            std::thread::sleep(BETWEEN);
            sampler.sample()
        }
    }
}

/// Processor time this program has used, in milliseconds.
fn own_time_ms() -> u64 {
    let mut times = [FILETIME::default(); 4];
    let [created, ended, kernel, user] = &mut times;
    // SAFETY: four values to write to; the handle stands for this process.
    let read = unsafe { GetProcessTimes(GetCurrentProcess(), created, ended, kernel, user) };
    read.map_or(0, |()| (ticks(*kernel) + ticks(*user)) / 10_000)
}

/// What each source returns on this PC, and what a reading costs. Reads only; for
/// the check program.
pub fn report() -> String {
    let mut out = String::new();
    let o = &mut out;
    let _ = writeln!(o, "Graphics adapters (Windows' whole list; the readings below show each real card once):");
    for a in adapters() {
        let _ = writeln!(
            o,
            "  {} (ids {:04x?}), luid {:#x}/{:#x}, kind {:x?}{}, place {:?}, own memory {} MB, may borrow {} MB, \
             driver temperature {}",
            a.name,
            a.ids,
            a.luid.HighPart,
            a.luid.LowPart,
            a.kind,
            if is_virtual(a.kind) { " (virtual, left out)" } else { "" },
            a.place,
            a.dedicated >> 20,
            a.shared >> 20,
            match driver_temperature(a.luid) {
                Ok(0) => "0 (no sensor told)".to_string(),
                Ok(tenths) => format!("{:.1} C", f64::from(tenths) / 10.0),
                Err(code) => format!("refused, code {code:#x}"),
            }
        );
    }
    let _ = writeln!(o, "NVIDIA library temperature: {:?}", nvidia_celsius());
    let _ = writeln!(o, "Drive letters (type 3 is a disk inside the PC):");
    for (root, kind) in letters() {
        let name = String::from_utf16_lossy(&root[..2]);
        let _ = writeln!(o, "  {name} type {kind} space {:?}", (kind == FIXED).then(|| space(&root)).flatten());
    }
    // Motherboard zones: shown here to see what this PC says, never used by Tether.
    let counters = Counters::open();
    let zones = counters.as_ref().and_then(|c| c.add(w!(r"\Thermal Zone Information(*)\Temperature")));
    if let Some(c) = &counters {
        c.collect();
    }
    let _ = writeln!(o, "Thermal zones (kelvin, not the processor): {:?}", each(zones));

    let started = Instant::now();
    let first = read();
    let _ = writeln!(o, "First reading took {} ms:\n{first:#?}", started.elapsed().as_millis());
    const TIMES: u64 = 30;
    let before = own_time_ms();
    let mut last = first;
    for _ in 0..TIMES {
        std::thread::sleep(Duration::from_secs(1));
        last = read();
    }
    let used = own_time_ms().saturating_sub(before);
    let _ = writeln!(o, "Last of {TIMES} readings, one a second:\n{last:#?}");
    let _ = writeln!(o, "Cost while the phone watches: {used} ms of processor time in {TIMES} s.");
    let _ = writeln!(o, "Cost while nobody watches: nothing runs.");
    out
}

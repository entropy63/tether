//! One reading of the PC. Nothing runs between readings: what needs two samples
//! takes them half a second apart and then lets go of everything.
//!
//! There is no processor temperature: Windows has no source for it that a program
//! without administrator rights can rely on.

use std::ffi::c_void;
use std::time::{Duration, Instant};

use tether_link::types::{Stats, Usage};
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, FILETIME, HMODULE, LUID};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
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
use windows::Win32::System::Threading::GetSystemTimes;

use crate::stats::{busy_percent, gpu_percent, net_rate, Traffic};

const BETWEEN: Duration = Duration::from_millis(500);
/// Lets a counter go above 100, as a boosting processor does.
const NO_CAP: u32 = 0x0000_8000;
const NVIDIA: u32 = 0x10DE;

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

/// The drive Windows is on: its use and its letter.
fn system_drive() -> (Option<Usage>, Option<String>) {
    let mut folder = [0u16; 260];
    // SAFETY: the buffer's length goes with it.
    let length = unsafe { GetWindowsDirectoryW(Some(&mut folder)) } as usize;
    if length < 3 || length > folder.len() || folder[1] != u16::from(b':') {
        return (None, None);
    }
    let root = [folder[0], folder[1], u16::from(b'\\'), 0];
    let name = String::from_utf16_lossy(&root[..2]);
    let (mut total, mut free) = (0u64, 0u64);
    // SAFETY: a terminated string and two values to write to.
    let usage = unsafe { GetDiskFreeSpaceExW(PCWSTR(root.as_ptr()), None, Some(&mut total), Some(&mut free)) }
        .ok()
        .map(|()| Usage { used: total.saturating_sub(free), total });
    (usage, Some(name))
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

struct Gpu {
    name: String,
    vendor: u32,
    luid: LUID,
}

/// The graphics card with the most memory of its own.
fn gpu() -> Option<Gpu> {
    // SAFETY: plain reads of the adapters Windows lists.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        (0..16)
            .map_while(|index| factory.EnumAdapters1(index).ok())
            .filter_map(|adapter| adapter.GetDesc1().ok())
            // Not Windows' own software renderer.
            .filter(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
            .filter(|d| !(d.VendorId == 0x1414 && d.DeviceId == 0x8c))
            .max_by_key(|d| d.DedicatedVideoMemory)
            .map(|d| {
                let length = d.Description.iter().position(|c| *c == 0).unwrap_or(d.Description.len());
                let name = String::from_utf16_lossy(&d.Description[..length]);
                Gpu { name, vendor: d.VendorId, luid: d.AdapterLuid }
            })
    }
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
fn each(counter: PDH_HCOUNTER) -> Vec<(String, f64)> {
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

/// The temperature of the first NVIDIA card.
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

pub fn read() -> Stats {
    let card = gpu();
    let counters = Counters::open();
    let performance =
        counters.as_ref().and_then(|c| c.add(w!(r"\Processor Information(_Total)\% Processor Performance")));
    let engines = counters.as_ref().filter(|_| card.is_some());
    let engines = engines.and_then(|c| c.add(w!(r"\GPU Engine(*)\Utilization Percentage")));

    // The first of two samples.
    if let Some(c) = &counters {
        c.collect();
    }
    let started = Instant::now();
    let processor = processor_times();
    let network = traffic();
    std::thread::sleep(BETWEEN);
    let between = started.elapsed();
    if let Some(c) = &counters {
        c.collect();
    }
    let cpu_percent = processor.zip(processor_times()).and_then(|(then, now)| {
        busy_percent(now.0.saturating_sub(then.0), now.1.saturating_sub(then.1), now.2.saturating_sub(then.2))
    });
    let rates = net_rate(&network, &traffic(), between);

    // As Task Manager does it: the base speed times how far above or below it the
    // processor runs.
    let format = PDH_FMT(PDH_FMT_DOUBLE.0 | NO_CAP);
    let cpu_mhz = performance
        .and_then(|c| one(c, format))
        .zip(base_mhz())
        .map(|(percent, base)| (f64::from(base) * percent / 100.0).round() as u32)
        .filter(|mhz| *mhz > 0)
        .or_else(reported_mhz);
    let gpu_percent = engines.zip(card.as_ref()).and_then(|(counter, card)| {
        let items = each(counter);
        let luid = (card.luid.HighPart as u32, card.luid.LowPart);
        gpu_percent(items.iter().map(|(name, value)| (name.as_str(), *value)), luid)
    });
    let gpu_celsius = card.as_ref().filter(|c| c.vendor == NVIDIA).and_then(|_| nvidia_celsius());
    let (disk, disk_name) = system_drive();

    Stats {
        cpu_percent,
        cpu_mhz,
        cpu_celsius: None,
        memory: memory(),
        gpu_name: card.map(|c| c.name),
        gpu_percent,
        gpu_celsius,
        disk,
        disk_name,
        net_down: rates.map(|r| r.0),
        net_up: rates.map(|r| r.1),
        // SAFETY: reads the time since Windows started.
        uptime_secs: Some(unsafe { GetTickCount64() } / 1000),
        gpus: Vec::new(),
        disks: Vec::new(),
    }
}

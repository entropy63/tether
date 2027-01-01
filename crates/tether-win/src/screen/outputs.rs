//! The screens that are showing something, and the names Windows gives them.

use windows::core::Interface;
use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_MODE_ROTATION;
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1};
use windows::Win32::Graphics::Gdi::HMONITOR;

pub(super) struct Output {
    pub adapter: IDXGIAdapter1,
    pub output: IDXGIOutput1,
    pub monitor: HMONITOR,
    pub name: String,
    /// Where it is on the desktop, in real pixels.
    pub left: i32,
    pub top: i32,
    pub width: u32,
    pub height: u32,
    pub rotation: DXGI_MODE_ROTATION,
}

impl Output {
    pub fn primary(&self) -> bool {
        self.left == 0 && self.top == 0
    }
}

fn text(wide: &[u16]) -> String {
    let end = wide.iter().position(|&c| c == 0).unwrap_or(wide.len());
    String::from_utf16_lossy(&wide[..end])
}

/// `\\.\DISPLAY1` and the monitor's own name, for every screen in use.
fn monitor_names() -> Vec<(String, String)> {
    let mut names = Vec::new();
    // SAFETY: the two arrays are as long as the counts given, and each request
    // header says which structure follows it and how big it is.
    unsafe {
        let (mut paths, mut modes) = (0, 0);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).0 != 0 {
            return names;
        }
        let mut path = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
        let mut mode = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
        let got = QueryDisplayConfig(
            QDC_ONLY_ACTIVE_PATHS,
            &mut paths,
            path.as_mut_ptr(),
            &mut modes,
            mode.as_mut_ptr(),
            None,
        );
        if got.0 != 0 {
            return names;
        }
        for p in path.iter().take(paths as usize) {
            let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                    size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                    adapterId: p.sourceInfo.adapterId,
                    id: p.sourceInfo.id,
                },
                ..Default::default()
            };
            let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
                header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                    r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                    size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                    adapterId: p.targetInfo.adapterId,
                    id: p.targetInfo.id,
                },
                ..Default::default()
            };
            if DisplayConfigGetDeviceInfo(&mut source.header) == 0
                && DisplayConfigGetDeviceInfo(&mut target.header) == 0
            {
                names.push((text(&source.viewGdiDeviceName), text(&target.monitorFriendlyDeviceName)));
            }
        }
    }
    names
}

/// The card's name and maker, for the probe.
pub(super) fn describe(adapter: &IDXGIAdapter1) -> String {
    // SAFETY: fills in a description.
    match unsafe { adapter.GetDesc1() } {
        Ok(d) => format!("{} (vendor {:04X}, id {:x})", text(&d.Description), d.VendorId, d.AdapterLuid.LowPart),
        Err(e) => format!("unknown card: {e}"),
    }
}

/// Every card Windows lists, also those with no screen.
pub(super) fn adapters() -> Vec<IDXGIAdapter1> {
    let mut all = Vec::new();
    // SAFETY: plain COM calls; enumeration ends at the first error.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return all };
        while let Ok(adapter) = factory.EnumAdapters1(all.len() as u32) {
            all.push(adapter);
        }
    }
    all
}

/// Every screen, the main one first.
pub(super) fn list() -> Vec<Output> {
    let names = monitor_names();
    let mut all = Vec::new();
    // SAFETY: plain COM calls; enumeration ends at the first error.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return all };
        let mut a = 0;
        while let Ok(adapter) = factory.EnumAdapters1(a) {
            a += 1;
            let mut o = 0;
            while let Ok(output) = adapter.EnumOutputs(o) {
                o += 1;
                let Ok(desc) = output.GetDesc() else { continue };
                if !desc.AttachedToDesktop.as_bool() {
                    continue;
                }
                let Ok(output) = output.cast::<IDXGIOutput1>() else { continue };
                let gdi = text(&desc.DeviceName);
                let name = names.iter().find(|n| n.0 == gdi && !n.1.is_empty()).map(|n| n.1.clone());
                let r = desc.DesktopCoordinates;
                all.push(Output {
                    adapter: adapter.clone(),
                    output,
                    monitor: desc.Monitor,
                    name: name.unwrap_or_default(),
                    left: r.left,
                    top: r.top,
                    width: (r.right - r.left).max(0) as u32,
                    height: (r.bottom - r.top).max(0) as u32,
                    rotation: desc.Rotation,
                });
            }
        }
    }
    all.sort_by_key(|o| !o.primary());
    for (i, o) in all.iter_mut().enumerate() {
        if o.name.is_empty() {
            o.name = if o.primary() { "Main screen".into() } else { format!("Screen {}", i + 1) };
        }
    }
    all
}

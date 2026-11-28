//! Graphics adapter detection for Windows.
//!
//! Two documented sources are used, in order of information quality:
//!
//! 1. **DXGI** (`IDXGIFactory1` / `DXGI_ADAPTER_DESC1`) — gives the adapter's
//!    marketing name, PCI vendor/device ids, the adapter flag (so software
//!    rasterisers can be filtered) and, crucially, `DedicatedVideoMemory`.
//!    Available since Windows 7 and used by every game launcher.
//! 2. **`EnumDisplayDevicesW`** — always present, but reports only a name.
//!
//! DXGI adapters win when both are available. If DXGI fails (very old drivers,
//! or a session without a graphics stack) VYTRON falls back to the display
//! device list and leaves VRAM unset rather than guessing.

use windows::core::PCWSTR;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayDevicesW, DISPLAY_DEVICEW, DISPLAY_DEVICE_MIRRORING_DRIVER,
};

use vytron_common::model::GpuInfo;

use crate::wide;

/// PCI vendor id → vendor name. Only ids VYTRON can state with certainty.
fn vendor_name(vendor_id: u32) -> Option<String> {
    let name = match vendor_id {
        0x1002 | 0x1022 => "AMD",
        0x10DE => "NVIDIA",
        0x8086 => "Intel",
        0x13B5 => "ARM",
        0x1414 => "Microsoft",
        0x15AD => "VMware",
        0x1AF4 => "Red Hat / virtio",
        0x1B36 => "Red Hat / QXL",
        0x80EE => "Oracle VirtualBox",
        0x1234 => "QEMU / Bochs",
        0x5333 => "S3 Graphics",
        _ => return None,
    };
    Some(name.to_string())
}

/// Adapters reported by DXGI, including dedicated VRAM.
fn dxgi_adapters() -> Vec<GpuInfo> {
    let mut out = Vec::new();
    // SAFETY: CreateDXGIFactory1 has no preconditions; failure returns Err.
    let factory: IDXGIFactory1 = match unsafe { CreateDXGIFactory1() } {
        Ok(factory) => factory,
        Err(_) => return out,
    };
    let mut index = 0u32;
    // EnumAdapters1 returns DXGI_ERROR_NOT_FOUND once the list is exhausted.
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        // Skip the "Microsoft Basic Render Driver" and other software adapters:
        // they are not hardware and would mislead compatibility reporting.
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&desc.Description)
            .trim_end_matches('\0')
            .trim()
            .to_string();
        if name.is_empty() {
            continue;
        }
        if out
            .iter()
            .any(|gpu: &GpuInfo| gpu.name.eq_ignore_ascii_case(&name))
        {
            continue;
        }
        let vram = desc.DedicatedVideoMemory as u64;
        out.push(GpuInfo {
            name,
            vendor: vendor_name(desc.VendorId),
            driver: None,
            // A zero value means "shared memory only" (integrated graphics):
            // that is a real answer, but not a VRAM figure, so keep it unset.
            vram_bytes: (vram > 0).then_some(vram),
            bus_id: Some(format!("{:04X}:{:04X}", desc.VendorId, desc.DeviceId)),
        });
    }
    out
}

/// Names from `EnumDisplayDevicesW`, used only when DXGI reports nothing.
fn display_adapters() -> Vec<GpuInfo> {
    let mut out: Vec<GpuInfo> = Vec::new();
    let mut index = 0u32;
    loop {
        let mut device = DISPLAY_DEVICEW {
            cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
            ..Default::default()
        };
        // SAFETY: `device.cb` is set as the API requires.
        let ok = unsafe { EnumDisplayDevicesW(PCWSTR::null(), index, &mut device, 0) };
        if !ok.as_bool() {
            break;
        }
        index += 1;
        if device.StateFlags.0 & DISPLAY_DEVICE_MIRRORING_DRIVER.0 != 0 {
            continue;
        }
        let name = String::from_utf16_lossy(&device.DeviceString)
            .trim()
            .to_string();
        if name.is_empty() || out.iter().any(|gpu| gpu.name == name) {
            continue;
        }
        let lower = name.to_lowercase();
        let vendor = if lower.contains("nvidia") {
            Some("NVIDIA".to_string())
        } else if lower.contains("amd") || lower.contains("radeon") {
            Some("AMD".to_string())
        } else if lower.contains("intel") {
            Some("Intel".to_string())
        } else {
            None
        };
        out.push(GpuInfo {
            name,
            vendor,
            driver: None,
            vram_bytes: None,
            bus_id: None,
        });
    }
    out
}

/// All hardware adapters this session can see, best source first.
pub fn adapters() -> Vec<GpuInfo> {
    let dxgi = dxgi_adapters();
    if dxgi.is_empty() {
        display_adapters()
    } else {
        dxgi
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_ids_map_to_known_vendors() {
        assert_eq!(vendor_name(0x10DE).as_deref(), Some("NVIDIA"));
        assert_eq!(vendor_name(0x1002).as_deref(), Some("AMD"));
        assert_eq!(vendor_name(0x8086).as_deref(), Some("Intel"));
        assert_eq!(vendor_name(0xDEAD), None);
    }

    #[test]
    fn detection_does_not_panic() {
        // On a headless CI machine this may return an empty list; it must not panic.
        let _ = adapters();
    }
}

#[allow(dead_code)]
fn _assert_wide_used() {
    let _ = wide("x");
}

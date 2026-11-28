//! Volume and device queries that go beyond `GetDriveTypeW`.
//!
//! Two documented IOCTLs are used, both available to an unprivileged process:
//!
//! * `IOCTL_STORAGE_QUERY_PROPERTY` / `StorageDeviceProperty` — bus type
//!   (NVMe, SATA, USB, …) and the device's product id.
//! * `IOCTL_STORAGE_QUERY_PROPERTY` / `StorageDeviceSeekPenaltyProperty` —
//!   whether the device incurs a seek penalty. A device that reports no seek
//!   penalty is solid-state; one that does is mechanical. This is the same
//!   signal Windows itself uses for defragmentation scheduling.
//!
//! If a driver does not answer either query, VYTRON returns `MediaKind::Unknown`
//! instead of inferring from the drive letter or capacity.

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetVolumeInformationW, FILE_ATTRIBUTE_NORMAL, FILE_READ_ATTRIBUTES,
    FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, STORAGE_BUS_TYPE,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
    DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR,
    STORAGE_PROPERTY_ID, STORAGE_PROPERTY_QUERY,
};
use windows::Win32::System::IO::DeviceIoControl;

use vytron_common::model::MediaKind;

use crate::wide;

/// Filesystem name of a volume, e.g. `NTFS`. `None` when Windows cannot say.
pub fn filesystem_name(root: &str) -> Option<String> {
    let wide_root = wide(root);
    let mut buffer = [0u16; 64];
    // SAFETY: root is NUL-terminated and the buffer is valid for its length.
    let ok = unsafe {
        GetVolumeInformationW(
            PCWSTR(wide_root.as_ptr()),
            None,
            None,
            None,
            None,
            Some(&mut buffer),
        )
    };
    if ok.is_err() {
        return None;
    }
    let name = String::from_utf16_lossy(&buffer)
        .trim_end_matches('\0')
        .trim()
        .to_string();
    (!name.is_empty()).then_some(name)
}

/// Open `\\.\X:` for attribute queries. Never opens the filesystem itself.
fn open_volume(letter: char) -> Option<HANDLE> {
    let path = format!("\\\\.\\{letter}:");
    let wide_path = wide(&path);
    // SAFETY: the path is NUL-terminated and outlives the call. Failing to open
    // the volume (permissions, offline disk) is a normal `None`.
    unsafe {
        CreateFileW(
            PCWSTR(wide_path.as_ptr()),
            FILE_READ_ATTRIBUTES.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            None,
        )
    }
    .ok()
}

fn query<T>(handle: HANDLE, property: STORAGE_PROPERTY_ID, out: &mut T) -> bool
where
    T: Sized,
{
    let request = STORAGE_PROPERTY_QUERY {
        PropertyId: property,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut returned = 0u32;
    // SAFETY: both buffers are correctly sized for the documented structures;
    // the driver writes at most `size_of::<T>()` bytes.
    let result = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&request as *const _ as *const c_void),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(out as *mut T as *mut c_void),
            std::mem::size_of::<T>() as u32,
            Some(&mut returned),
            None,
        )
    };
    result.is_ok()
}

fn bus_type(handle: HANDLE) -> Option<STORAGE_BUS_TYPE> {
    // STORAGE_DEVICE_DESCRIPTOR is variable-length; the fixed fields are enough
    // for the bus type, so a generous fixed buffer avoids pointer arithmetic.
    let mut buffer = [0u8; 1024];
    let mut returned = 0u32;
    let request = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // SAFETY: the output buffer is larger than STORAGE_DEVICE_DESCRIPTOR and the
    // driver reports how much it wrote.
    let result = unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&request as *const _ as *const c_void),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(buffer.as_mut_ptr() as *mut c_void),
            buffer.len() as u32,
            Some(&mut returned),
            None,
        )
    };
    if result.is_err() || (returned as usize) < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return None;
    }
    // SAFETY: the buffer holds at least the fixed part of the descriptor; the
    // read is unaligned because the layout is byte-packed.
    let descriptor =
        unsafe { std::ptr::read_unaligned(buffer.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
    Some(descriptor.BusType)
}

fn seeks(handle: HANDLE) -> Option<bool> {
    let mut descriptor = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    query(handle, StorageDeviceSeekPenaltyProperty, &mut descriptor)
        .then_some(descriptor.IncursSeekPenalty)
}

/// Classify a drive letter's media using bus type and seek penalty.
pub fn media_for_drive(letter: char) -> Option<MediaKind> {
    use windows::Win32::Storage::FileSystem::{BusTypeMmc, BusTypeNvme, BusTypeSd, BusTypeUsb};
    let handle = open_volume(letter)?;
    let kind = (|| {
        let bus = bus_type(handle);
        if bus == Some(BusTypeNvme) {
            return Some(MediaKind::Nvme);
        }
        if bus == Some(BusTypeUsb) || bus == Some(BusTypeMmc) || bus == Some(BusTypeSd) {
            return Some(MediaKind::Removable);
        }
        match seeks(handle) {
            Some(false) => Some(MediaKind::Ssd),
            Some(true) => Some(MediaKind::Hdd),
            None => None,
        }
    })();
    // SAFETY: the handle came from CreateFileW and is owned here.
    unsafe {
        let _ = CloseHandle(handle);
    }
    kind
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_volume_reports_a_filesystem() {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".to_string());
        let root = format!("{drive}\\");
        // A real Windows machine always answers this for its own system volume.
        assert!(filesystem_name(&root).is_some());
    }

    #[test]
    fn media_detection_never_panics_on_any_letter() {
        for letter in 'A'..='Z' {
            let _ = media_for_drive(letter);
        }
    }
}

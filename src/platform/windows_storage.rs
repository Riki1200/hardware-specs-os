use std::ffi::c_void;
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows_sys::Win32::System::IO::DeviceIoControl;

use crate::model::{Class, Node, Units};

const QUERY_PROPERTY: u32 = 0x002D_1400;
const DRIVE_GEOMETRY: u32 = 0x0007_00A0;
const DISK_PERFORMANCE: u32 = 0x0007_0020;
const VOLUME_EXTENTS: u32 = 0x0056_0000;
const DEVICE_PROPERTY: u32 = 0;
const SEEK_PENALTY_PROPERTY: u32 = 7;
const PROTOCOL_PROPERTY: u32 = 50;
const PROTOCOL_NVME: u32 = 3;
const NVME_LOG_PAGE: u32 = 2;
const SMART_LOG: u32 = 2;
const LOG_SIZE: usize = 512;
const PROTOCOL_HEADER: usize = 40;
const MAX_DRIVES: u32 = 32;
const BUS_USB: u32 = 7;
const BUS_SD: u32 = 12;
const BUS_MMC: u32 = 13;
const BUS_VIRTUAL: u32 = 15;
const BUS_NVME: u32 = 17;

pub struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

fn open_with(path: &str, access: u32) -> Option<Handle> {
    let path = wide(path);
    let handle = unsafe { CreateFileW(path.as_ptr(), access, FILE_SHARE_READ | FILE_SHARE_WRITE, null(), OPEN_EXISTING, 0, null_mut()) };
    (handle != INVALID_HANDLE_VALUE && !handle.is_null()).then_some(Handle(handle))
}

pub fn open(path: &str) -> Option<Handle> {
    open_with(path, 0)
}

fn ioctl(handle: &Handle, code: u32, input: &[u8], size: usize) -> Option<Vec<u8>> {
    let mut output = vec![0u8; size];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle.0,
            code,
            if input.is_empty() { null() } else { input.as_ptr().cast::<c_void>() },
            input.len() as u32,
            output.as_mut_ptr().cast(),
            output.len() as u32,
            &mut returned,
            null_mut(),
        )
    };
    (ok != 0).then(|| {
        output.truncate(returned as usize);
        output
    })
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(offset..offset + 4)?.try_into().ok()?))
}

fn u64_at(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.get(offset..offset + 8)?.try_into().ok()?))
}

fn text_at(bytes: &[u8], offset: Option<u32>) -> Option<String> {
    let start = offset.filter(|&o| o > 0)? as usize;
    let rest = bytes.get(start..)?;
    let end = rest.iter().position(|&b| b == 0).unwrap_or(rest.len());
    let text = String::from_utf8_lossy(&rest[..end]).trim().to_string();
    (!text.is_empty()).then_some(text)
}

fn property_query(id: u32) -> Vec<u8> {
    let mut query = vec![0u8; 12];
    query[..4].copy_from_slice(&id.to_le_bytes());
    query
}

pub type VolumeInfo = (String, String, Option<String>);

pub struct Drive {
    pub number: u32,
    pub vendor: Option<String>,
    pub product: Option<String>,
    pub revision: Option<String>,
    pub serial: Option<String>,
    pub bus: u32,
    pub removable: bool,
    pub rotational: Option<bool>,
    pub size: Option<f64>,
}

fn drive_path(number: u32) -> String {
    format!(r"\\.\PhysicalDrive{number}")
}

fn read_drive(number: u32) -> Option<Drive> {
    let handle = open(&drive_path(number))?;
    let descriptor = ioctl(&handle, QUERY_PROPERTY, &property_query(DEVICE_PROPERTY), 1024)?;
    let bus = u32_at(&descriptor, 28).unwrap_or(0);
    let seek = ioctl(&handle, QUERY_PROPERTY, &property_query(SEEK_PENALTY_PROPERTY), 12);
    let geometry = ioctl(&handle, DRIVE_GEOMETRY, &[], 256);
    Some(Drive {
        number,
        vendor: text_at(&descriptor, u32_at(&descriptor, 12)),
        product: text_at(&descriptor, u32_at(&descriptor, 16)),
        revision: text_at(&descriptor, u32_at(&descriptor, 20)),
        serial: text_at(&descriptor, u32_at(&descriptor, 24)),
        bus,
        removable: descriptor.get(10).is_some_and(|&b| b != 0),
        rotational: seek.as_deref().and_then(|s| s.get(8)).map(|&b| b != 0),
        size: geometry.as_deref().and_then(|g| u64_at(g, 24)).map(|s| s as f64),
    })
}

pub fn drives() -> Vec<Drive> {
    (0..MAX_DRIVES).filter_map(read_drive).filter(|d| d.bus != BUS_VIRTUAL).collect()
}

pub fn drive_name(number: u32) -> String {
    format!("PhysicalDrive{number}")
}

fn volume_disk(letter: &str) -> Option<(u32, f64)> {
    let handle = open(&format!(r"\\.\{}", letter.trim_end_matches('\\')))?;
    let extents = ioctl(&handle, VOLUME_EXTENTS, &[], 256)?;
    (u32_at(&extents, 0)? >= 1).then_some(())?;
    Some((u32_at(&extents, 8)?, u64_at(&extents, 24)? as f64))
}

pub fn disk_nodes(volumes: &[VolumeInfo]) -> Vec<Node> {
    let placed: Vec<(u32, f64, &VolumeInfo)> =
        volumes.iter().filter_map(|v| volume_disk(&v.0).map(|(disk, size)| (disk, size, v))).collect();
    drives()
        .into_iter()
        .map(|drive| {
            let mut node = Node::new(Class::Disk, format!("disk:{}", drive.number));
            node.description = Some(
                match (drive.bus, drive.rotational) {
                    (BUS_NVME, _) => "NVMe disk",
                    (BUS_USB, _) => "USB disk",
                    (BUS_SD | BUS_MMC, _) => "SD/MMC card",
                    _ => "ATA disk",
                }
                .into(),
            );
            node.product = drive.product.clone();
            node.vendor = drive.vendor.clone();
            node.version = drive.revision.clone();
            node.serial = drive.serial.clone();
            node.logicalname.push(drive_name(drive.number));
            node.units = Units::Bytes;
            node.size = drive.size;
            match drive.rotational {
                Some(true) => node.set("media", "HDD"),
                Some(false) => node.set("media", "SSD"),
                None => {}
            }
            if drive.removable || matches!(drive.bus, BUS_USB | BUS_SD | BUS_MMC) {
                node.cap("removable", "Removable");
            }
            node.children = placed
                .iter()
                .filter(|(disk, _, _)| *disk == drive.number)
                .enumerate()
                .map(|(i, (_, size, (mount, label, filesystem)))| {
                    let mut volume = Node::new(Class::Volume, format!("volume:{i}"));
                    volume.description = Some(filesystem.as_ref().map_or_else(|| "Partition".into(), |f| format!("{f} volume")));
                    volume.units = Units::Bytes;
                    volume.size = Some(*size);
                    volume.logicalname.push(mount.clone());
                    if let Some(filesystem) = filesystem {
                        volume.set("filesystem", filesystem.to_lowercase());
                    }
                    if !label.is_empty() && label != mount {
                        volume.set("label", label);
                    }
                    volume.set("mountpoint", mount);
                    volume.cap("mounted", "Mounted");
                    volume
                })
                .collect();
            node
        })
        .collect()
}

pub fn counters() -> Vec<(String, u64, u64)> {
    (0..MAX_DRIVES)
        .filter_map(|number| {
            let handle = open(&drive_path(number))?;
            let performance = ioctl(&handle, DISK_PERFORMANCE, &[], 88)?;
            Some((drive_name(number), u64_at(&performance, 0)?, u64_at(&performance, 8)?))
        })
        .collect()
}

pub fn nvme_logs() -> Vec<(String, Vec<u8>)> {
    drives()
        .into_iter()
        .filter(|d| d.bus == BUS_NVME)
        .filter_map(|drive| {
            let mut query = vec![0u8; 8 + PROTOCOL_HEADER + LOG_SIZE];
            let fields = [PROTOCOL_PROPERTY, 0, PROTOCOL_NVME, NVME_LOG_PAGE, SMART_LOG, 0, PROTOCOL_HEADER as u32, LOG_SIZE as u32];
            for (i, value) in fields.iter().enumerate() {
                query[i * 4..i * 4 + 4].copy_from_slice(&value.to_le_bytes());
            }
            let output = [0, GENERIC_READ, GENERIC_READ | GENERIC_WRITE]
                .into_iter()
                .filter_map(|access| open_with(&drive_path(drive.number), access))
                .find_map(|handle| ioctl(&handle, QUERY_PROPERTY, &query, query.len()))?;
            let start = 8 + PROTOCOL_HEADER;
            let log = output.get(start..start + LOG_SIZE)?.to_vec();
            Some((drive_name(drive.number), log))
        })
        .collect()
}

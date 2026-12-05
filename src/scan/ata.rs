use std::fs;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::path::Path;

use super::nvme::Health;

const DATA_SIZE: usize = 512;
const SG_IO: u64 = 0x2285;
const SG_DXFER_FROM_DEV: i32 = -3;
const ATA_16: u8 = 0x85;
const PIO_DATA_IN: u8 = 4 << 1;
const FROM_DEVICE_BLOCKS: u8 = 0x0E;
const SMART: u8 = 0xB0;
const READ_DATA: u8 = 0xD0;
const SECTOR: f64 = 512.0;
const TIMEOUT_MS: u32 = 5000;

const REALLOCATED: u8 = 5;
const POWER_ON_HOURS: u8 = 9;
const POWER_CYCLES: u8 = 12;
const UNEXPECTED_POWER_LOSS: u8 = 174;
const WEAR_LEVELING: u8 = 177;
const TEMPERATURE_ALT: u8 = 190;
const POWER_OFF_RETRACT: u8 = 192;
const TEMPERATURE: u8 = 194;
const PENDING: u8 = 197;
const UNCORRECTABLE: u8 = 198;
const SSD_LIFE_LEFT: u8 = 231;
const MEDIA_WEAROUT: u8 = 233;
const WRITTEN: u8 = 241;
const READ: u8 = 242;

#[repr(C)]
struct SgIoHeader {
    interface_id: i32,
    dxfer_direction: i32,
    cmd_len: u8,
    mx_sb_len: u8,
    iovec_count: u16,
    dxfer_len: u32,
    dxferp: *mut u8,
    cmdp: *const u8,
    sbp: *mut u8,
    timeout: u32,
    flags: u32,
    pack_id: i32,
    usr_ptr: *mut u8,
    status: u8,
    masked_status: u8,
    msg_status: u8,
    sb_len_wr: u8,
    host_status: u16,
    driver_status: u16,
    resid: i32,
    duration: u32,
    info: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attribute {
    pub id: u8,
    pub value: u8,
    pub raw: u64,
}

pub fn attributes(data: &[u8]) -> Vec<Attribute> {
    if data.len() < DATA_SIZE {
        return Vec::new();
    }
    data[2..2 + 30 * 12]
        .as_chunks::<12>()
        .0
        .iter()
        .filter(|entry| entry[0] != 0)
        .map(|entry| {
            let mut raw = [0u8; 8];
            raw[..6].copy_from_slice(&entry[5..11]);
            Attribute { id: entry[0], value: entry[3], raw: u64::from_le_bytes(raw) }
        })
        .collect()
}

pub fn parse(data: &[u8]) -> Option<Health> {
    let attributes = attributes(data);
    if attributes.is_empty() {
        return None;
    }
    let find = |id: u8| attributes.iter().find(|a| a.id == id);
    let raw = |id: u8| find(id).map(|a| a.raw);
    let low = |id: u8, bytes: u32| raw(id).map(|r| r & ((1u64 << (8 * bytes)) - 1));
    let temperature = low(TEMPERATURE, 1).or_else(|| low(TEMPERATURE_ALT, 1)).filter(|&c| c > 0 && c < 120).map(|c| c as f32);
    let used = [SSD_LIFE_LEFT, MEDIA_WEAROUT, WEAR_LEVELING]
        .into_iter()
        .find_map(find)
        .filter(|a| a.value > 0 && a.value <= 100)
        .map(|a| 100 - a.value);
    let media_errors = raw(PENDING).unwrap_or(0) + raw(UNCORRECTABLE).unwrap_or(0);
    Some(Health {
        critical_warning: 0,
        temperature,
        spare: None,
        spare_threshold: None,
        used,
        reallocated: raw(REALLOCATED),
        read_bytes: raw(READ).map_or(0.0, |r| r as f64 * SECTOR),
        written_bytes: raw(WRITTEN).map_or(0.0, |r| r as f64 * SECTOR),
        power_cycles: raw(POWER_CYCLES).unwrap_or(0),
        power_on_hours: low(POWER_ON_HOURS, 4).unwrap_or(0),
        unsafe_shutdowns: raw(UNEXPECTED_POWER_LOSS).or_else(|| raw(POWER_OFF_RETRACT)).unwrap_or(0),
        media_errors,
        error_entries: 0,
    })
}

pub fn drives(block: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(block) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("sd"))
        .filter(|n| fs::read_to_string(block.join(n).join("device/vendor")).is_ok_and(|v| v.trim() == "ATA"))
        .collect();
    names.sort();
    names
}

pub fn command() -> [u8; 16] {
    let mut cdb = [0u8; 16];
    cdb[0] = ATA_16;
    cdb[1] = PIO_DATA_IN;
    cdb[2] = FROM_DEVICE_BLOCKS;
    cdb[4] = READ_DATA;
    cdb[6] = 1;
    cdb[10] = 0x4F;
    cdb[12] = 0xC2;
    cdb[14] = SMART;
    cdb
}

#[cfg(target_os = "linux")]
pub fn read_data(drive: &str) -> std::io::Result<Vec<u8>> {
    let file = fs::OpenOptions::new().read(true).open(format!("/dev/{drive}"))?;
    let cdb = command();
    let mut buffer = vec![0u8; DATA_SIZE];
    let mut sense = [0u8; 32];
    let mut header = SgIoHeader {
        interface_id: i32::from(b'S'),
        dxfer_direction: SG_DXFER_FROM_DEV,
        cmd_len: cdb.len() as u8,
        mx_sb_len: sense.len() as u8,
        iovec_count: 0,
        dxfer_len: DATA_SIZE as u32,
        dxferp: buffer.as_mut_ptr(),
        cmdp: cdb.as_ptr(),
        sbp: sense.as_mut_ptr(),
        timeout: TIMEOUT_MS,
        flags: 0,
        pack_id: 0,
        usr_ptr: std::ptr::null_mut(),
        status: 0,
        masked_status: 0,
        msg_status: 0,
        sb_len_wr: 0,
        host_status: 0,
        driver_status: 0,
        resid: 0,
        duration: 0,
        info: 0,
    };
    let result = unsafe { libc::ioctl(file.as_raw_fd(), SG_IO as _, &mut header as *mut SgIoHeader) };
    if result < 0 {
        return Err(std::io::Error::last_os_error());
    }
    if header.host_status != 0 || attributes(&buffer).is_empty() {
        return Err(std::io::Error::other("the drive did not return SMART data"));
    }
    Ok(buffer)
}

#[cfg(not(target_os = "linux"))]
pub fn read_data(_: &str) -> std::io::Result<Vec<u8>> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scan::nvme::Status;
    use crate::testing::TempDir;

    fn entry(data: &mut [u8], slot: usize, id: u8, value: u8, raw: u64) {
        let offset = 2 + slot * 12;
        data[offset] = id;
        data[offset + 3] = value;
        data[offset + 5..offset + 11].copy_from_slice(&raw.to_le_bytes()[..6]);
    }

    fn sample() -> Vec<u8> {
        let mut data = vec![0u8; DATA_SIZE];
        entry(&mut data, 0, REALLOCATED, 100, 0);
        entry(&mut data, 1, POWER_ON_HOURS, 90, 0x0000_1234_0000_2710);
        entry(&mut data, 2, POWER_CYCLES, 99, 1500);
        entry(&mut data, 3, TEMPERATURE, 64, 0x0028_0012_0024);
        entry(&mut data, 4, SSD_LIFE_LEFT, 92, 0);
        entry(&mut data, 5, WRITTEN, 100, 2_000_000);
        entry(&mut data, 6, UNEXPECTED_POWER_LOSS, 100, 21);
        data
    }

    #[test]
    fn reads_attributes_from_the_smart_table() {
        let attributes = attributes(&sample());
        assert_eq!(attributes.len(), 7);
        assert_eq!(attributes[2], Attribute { id: POWER_CYCLES, value: 99, raw: 1500 });
        assert!(super::attributes(&[0; 10]).is_empty());
    }

    #[test]
    fn turns_attributes_into_drive_health() {
        let health = parse(&sample()).expect("health");
        assert_eq!(health.temperature, Some(36.0));
        assert_eq!(health.power_on_hours, 10_000);
        assert_eq!((health.power_cycles, health.unsafe_shutdowns), (1500, 21));
        assert_eq!(health.used, Some(8));
        assert_eq!(health.written_bytes, 2_000_000.0 * 512.0);
        assert_eq!(health.status(), Status::Good);
        assert_eq!(health.spare, None);
        assert!(parse(&[0; DATA_SIZE]).is_none());
    }

    #[test]
    fn rates_failing_and_worn_hard_drives() {
        let mut data = vec![0u8; DATA_SIZE];
        entry(&mut data, 0, POWER_ON_HOURS, 50, 40_000);
        entry(&mut data, 1, PENDING, 100, 8);
        assert_eq!(parse(&data).map(|h| (h.status(), h.used, h.media_errors)), Some((Status::Failing, None, 8)));
        let mut data = vec![0u8; DATA_SIZE];
        entry(&mut data, 0, REALLOCATED, 98, 12);
        assert_eq!(parse(&data).map(|h| h.status()), Some(Status::Worn));
    }

    #[test]
    fn builds_the_smart_read_command_and_finds_ata_drives() {
        let cdb = command();
        assert_eq!((cdb[0], cdb[4], cdb[10], cdb[12], cdb[14]), (0x85, 0xD0, 0x4F, 0xC2, 0xB0));
        let sys = TempDir::new();
        sys.file("block/sda/device/vendor", "ATA     \n");
        sys.file("block/sdb/device/vendor", "Kingston\n");
        sys.dir("block/nvme0n1");
        assert_eq!(drives(&sys.join("block")), ["sda"]);
        let text = crate::scan::nvme::encode(&[("sda".into(), sample())]);
        let decoded = crate::scan::nvme::decode(&text);
        assert_eq!(decoded.first().map(|(n, h)| (n.as_str(), h.power_cycles)), Some(("sda", 1500)));
    }
}

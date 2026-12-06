use std::fs;
#[cfg(target_os = "linux")]
use std::os::fd::AsRawFd;
use std::path::Path;

const LOG_SIZE: usize = 512;
const SMART_LOG: u32 = 0x02;
const GET_LOG_PAGE: u8 = 0x02;
const ALL_NAMESPACES: u32 = 0xFFFF_FFFF;
const NVME_IOCTL_ADMIN_CMD: u64 = 0xC048_4E41;
const DATA_UNIT: f64 = 512_000.0;

#[repr(C)]
#[derive(Default)]
struct AdminCommand {
    opcode: u8,
    flags: u8,
    reserved: u16,
    nsid: u32,
    cdw2: u32,
    cdw3: u32,
    metadata: u64,
    addr: u64,
    metadata_len: u32,
    data_len: u32,
    cdw10: u32,
    cdw11: u32,
    cdw12: u32,
    cdw13: u32,
    cdw14: u32,
    cdw15: u32,
    timeout_ms: u32,
    result: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Good,
    Worn,
    Failing,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Health {
    pub critical_warning: u8,
    pub temperature: Option<f32>,
    pub spare: Option<u8>,
    pub spare_threshold: Option<u8>,
    pub used: Option<u8>,
    pub reallocated: Option<u64>,
    pub read_bytes: f64,
    pub written_bytes: f64,
    pub power_cycles: u64,
    pub power_on_hours: u64,
    pub unsafe_shutdowns: u64,
    pub media_errors: u64,
    pub error_entries: u64,
}

impl Health {
    pub fn parse(log: &[u8]) -> Option<Health> {
        if log.len() < LOG_SIZE {
            return None;
        }
        let counter = |offset: usize| u64::from_le_bytes(log[offset..offset + 8].try_into().unwrap_or_default());
        let kelvin = u16::from_le_bytes([log[1], log[2]]);
        Some(Health {
            critical_warning: log[0],
            temperature: (kelvin > 0).then(|| f32::from(kelvin) - 273.15),
            spare: Some(log[3]),
            spare_threshold: Some(log[4]),
            used: Some(log[5]),
            reallocated: None,
            read_bytes: counter(32) as f64 * DATA_UNIT,
            written_bytes: counter(48) as f64 * DATA_UNIT,
            power_cycles: counter(112),
            power_on_hours: counter(128),
            unsafe_shutdowns: counter(144),
            media_errors: counter(160),
            error_entries: counter(176),
        })
    }

    pub fn status(&self) -> Status {
        let low_spare = self.spare.zip(self.spare_threshold).is_some_and(|(spare, threshold)| spare < threshold);
        if self.critical_warning != 0 || self.media_errors > 0 || low_spare {
            Status::Failing
        } else if self.used.is_some_and(|u| u >= 90) || self.reallocated.is_some_and(|r| r > 0) {
            Status::Worn
        } else {
            Status::Good
        }
    }

    pub fn life_left(&self) -> Option<f32> {
        self.used.map(|used| 1.0 - f32::from(used.min(100)) / 100.0)
    }
}

pub fn controllers(class: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(class) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.strip_prefix("nvme").is_some_and(|r| !r.is_empty() && r.bytes().all(|b| b.is_ascii_digit())))
        .collect();
    names.sort();
    names
}

#[cfg(target_os = "linux")]
pub fn read_log(controller: &str) -> std::io::Result<Vec<u8>> {
    let file = fs::File::open(format!("/dev/{controller}"))?;
    let mut buffer = vec![0u8; LOG_SIZE];
    let mut command = AdminCommand {
        opcode: GET_LOG_PAGE,
        nsid: ALL_NAMESPACES,
        addr: buffer.as_mut_ptr() as u64,
        data_len: LOG_SIZE as u32,
        cdw10: SMART_LOG | (((LOG_SIZE / 4 - 1) as u32) << 16),
        ..AdminCommand::default()
    };
    let status = unsafe { libc::ioctl(file.as_raw_fd(), NVME_IOCTL_ADMIN_CMD as _, &mut command as *mut AdminCommand) };
    match status {
        0 => Ok(buffer),
        s if s < 0 => Err(std::io::Error::last_os_error()),
        s => Err(std::io::Error::other(format!("NVMe status {s:#x}"))),
    }
}

#[cfg(not(target_os = "linux"))]
pub fn read_log(_: &str) -> std::io::Result<Vec<u8>> {
    Err(std::io::Error::from(std::io::ErrorKind::Unsupported))
}

pub fn encode(logs: &[(String, Vec<u8>)]) -> String {
    logs.iter()
        .map(|(name, log)| {
            let hex: String = log.iter().map(|b| format!("{b:02x}")).collect();
            format!("{name} {hex}\n")
        })
        .collect()
}

pub fn decode(text: &str) -> Vec<(String, Health)> {
    text.lines()
        .filter_map(|line| {
            let (name, hex) = line.split_once(' ')?;
            if hex.len() % 2 != 0 {
                return None;
            }
            let bytes: Option<Vec<u8>> = (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect();
            let bytes = bytes?;
            let health = if name.starts_with("sd") { super::ata::parse(&bytes)? } else { Health::parse(&bytes)? };
            Some((name.to_string(), health))
        })
        .collect()
}

pub fn controller_of(device: &str) -> Option<String> {
    let name = device.strip_prefix("/dev/").unwrap_or(device);
    let rest = name.strip_prefix("nvme")?;
    let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
    (!number.is_empty()).then(|| format!("nvme{number}"))
}

pub fn drive_of(device: &str) -> Option<String> {
    if device.starts_with("PhysicalDrive") {
        return Some(device.to_string());
    }
    controller_of(device).or_else(|| {
        let name = device.strip_prefix("/dev/").unwrap_or(device);
        let rest = name.strip_prefix("sd")?;
        let letters: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
        (!letters.is_empty()).then(|| format!("sd{letters}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn sample_log() -> Vec<u8> {
        let mut log = vec![0u8; LOG_SIZE];
        log[1..3].copy_from_slice(&313u16.to_le_bytes());
        log[3] = 100;
        log[4] = 10;
        log[5] = 3;
        log[32..40].copy_from_slice(&2_000_000u64.to_le_bytes());
        log[48..56].copy_from_slice(&4_000_000u64.to_le_bytes());
        log[112..120].copy_from_slice(&850u64.to_le_bytes());
        log[128..136].copy_from_slice(&4321u64.to_le_bytes());
        log[144..152].copy_from_slice(&12u64.to_le_bytes());
        log[176..184].copy_from_slice(&7u64.to_le_bytes());
        log
    }

    #[test]
    fn parses_the_smart_log() {
        let health = Health::parse(&sample_log()).expect("valid log");
        assert!((health.temperature.expect("temperature") - 39.85).abs() < 0.01);
        assert_eq!((health.spare, health.spare_threshold, health.used), (Some(100), Some(10), Some(3)));
        assert_eq!(health.read_bytes, 2_000_000.0 * DATA_UNIT);
        assert_eq!(health.written_bytes, 4_000_000.0 * DATA_UNIT);
        assert_eq!((health.power_cycles, health.power_on_hours, health.unsafe_shutdowns), (850, 4321, 12));
        assert_eq!((health.media_errors, health.error_entries), (0, 7));
        assert_eq!(health.status(), Status::Good);
        assert!((health.life_left().expect("life") - 0.97).abs() < 1e-6);
        assert_eq!(Health::parse(&[0; 100]), None);
    }

    #[test]
    fn rates_drive_condition() {
        let good = Health::parse(&sample_log()).expect("valid log");
        assert_eq!(Health { used: Some(95), ..good.clone() }.status(), Status::Worn);
        assert_eq!(Health { reallocated: Some(3), ..good.clone() }.status(), Status::Worn);
        assert_eq!(Health { used: None, spare: None, ..good.clone() }.status(), Status::Good);
        assert_eq!(Health { media_errors: 1, ..good.clone() }.status(), Status::Failing);
        assert_eq!(Health { critical_warning: 0x04, ..good.clone() }.status(), Status::Failing);
        assert_eq!(Health { spare: Some(5), ..good }.status(), Status::Failing);
    }

    #[test]
    fn round_trips_logs_through_text() {
        let text = encode(&[("nvme0".into(), sample_log()), ("nvme1".into(), vec![0u8; 8])]);
        let decoded = decode(&text);
        assert_eq!(decoded.len(), 1);
        assert_eq!(decoded[0].0, "nvme0");
        assert_eq!(decoded[0].1.power_on_hours, 4321);
        assert!(decode("nvme0 zz\nbroken").is_empty());
    }

    #[test]
    fn finds_controllers() {
        let sys = TempDir::new();
        sys.dir("nvme/nvme1");
        sys.dir("nvme/nvme0");
        sys.dir("nvme/nvme-subsys0");
        assert_eq!(controllers(&sys.join("nvme")), ["nvme0", "nvme1"]);
        assert_eq!(controller_of("/dev/nvme0n1").as_deref(), Some("nvme0"));
        assert_eq!(controller_of("nvme12n3").as_deref(), Some("nvme12"));
        assert_eq!(controller_of("/dev/sda"), None);
        assert_eq!(drive_of("/dev/sdb").as_deref(), Some("sdb"));
        assert_eq!(drive_of("/dev/nvme1n1").as_deref(), Some("nvme1"));
        assert_eq!(drive_of("/dev/mmcblk0"), None);
        assert_eq!(drive_of("PhysicalDrive2").as_deref(), Some("PhysicalDrive2"));
    }
}

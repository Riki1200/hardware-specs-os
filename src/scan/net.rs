use std::collections::HashMap;
use std::ffi::CStr;
use std::net::{Ipv4Addr, Ipv6Addr};

const SIOCETHTOOL: libc::c_ulong = 0x8946;
const ETHTOOL_GDRVINFO: u32 = 0x0000_0003;

pub fn addresses() -> HashMap<String, Vec<String>> {
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    let mut list: *mut libc::ifaddrs = std::ptr::null_mut();
    unsafe {
        if libc::getifaddrs(&mut list) != 0 {
            return map;
        }
        let mut cursor = list;
        while let Some(entry) = cursor.as_ref() {
            cursor = entry.ifa_next;
            if entry.ifa_addr.is_null() || entry.ifa_name.is_null() {
                continue;
            }
            let name = CStr::from_ptr(entry.ifa_name).to_string_lossy().into_owned();
            let address = match i32::from((*entry.ifa_addr).sa_family) {
                libc::AF_INET => {
                    let sin = &*entry.ifa_addr.cast::<libc::sockaddr_in>();
                    Some(Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr)).to_string())
                }
                libc::AF_INET6 => {
                    let sin6 = &*entry.ifa_addr.cast::<libc::sockaddr_in6>();
                    let ip = Ipv6Addr::from(sin6.sin6_addr.s6_addr);
                    (!ip.is_unicast_link_local()).then(|| ip.to_string())
                }
                _ => None,
            };
            if let Some(address) = address {
                map.entry(name).or_default().push(address);
            }
        }
        libc::freeifaddrs(list);
    }
    map
}

#[repr(C)]
struct EthtoolDrvinfo {
    cmd: u32,
    driver: [u8; 32],
    version: [u8; 32],
    fw_version: [u8; 32],
    bus_info: [u8; 32],
    erom_version: [u8; 32],
    reserved2: [u8; 12],
    n_priv_flags: u32,
    n_stats: u32,
    testinfo_len: u32,
    eedump_len: u32,
    regdump_len: u32,
}

#[repr(C)]
struct IfReq {
    name: [u8; libc::IFNAMSIZ],
    data: *mut libc::c_void,
    padding: [u8; 16],
}

pub struct DriverInfo {
    pub driver: Option<String>,
    pub version: Option<String>,
    pub firmware: Option<String>,
}

fn c_string(bytes: &[u8]) -> Option<String> {
    let end = bytes.iter().position(|&c| c == 0).unwrap_or(bytes.len());
    let text = String::from_utf8_lossy(&bytes[..end]).trim().to_string();
    (!text.is_empty() && text != "N/A").then_some(text)
}

pub fn driver_info(interface: &str) -> Option<DriverInfo> {
    if interface.len() >= libc::IFNAMSIZ {
        return None;
    }
    unsafe {
        let fd = libc::socket(libc::AF_INET, libc::SOCK_DGRAM | libc::SOCK_CLOEXEC, 0);
        if fd < 0 {
            return None;
        }
        let mut info: EthtoolDrvinfo = std::mem::zeroed();
        info.cmd = ETHTOOL_GDRVINFO;
        let mut request: IfReq = std::mem::zeroed();
        request.name[..interface.len()].copy_from_slice(interface.as_bytes());
        request.data = (&raw mut info).cast();
        let result = libc::ioctl(fd, SIOCETHTOOL as _, &mut request);
        libc::close(fd);
        (result >= 0).then(|| DriverInfo {
            driver: c_string(&info.driver),
            version: c_string(&info.version),
            firmware: c_string(&info.fw_version),
        })
    }
}

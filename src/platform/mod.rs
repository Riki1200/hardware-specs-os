#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
mod macos_iokit;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod other;
#[cfg(any(target_os = "macos", test))]
mod profiler;
#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_storage;

#[cfg(target_os = "linux")]
pub use linux::*;
#[cfg(target_os = "macos")]
pub use macos::*;
#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
pub use other::*;
#[cfg(windows)]
pub use windows::*;

use std::path::PathBuf;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTimes {
    pub idle: u64,
    pub total: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MemoryInfo {
    pub total: f64,
    pub used: f64,
    pub free: f64,
    pub swap_total: f64,
    pub swap_used: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Host {
    pub hostname: String,
    pub kernel: String,
    pub os: String,
    pub desktop: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceCounters {
    pub name: String,
    pub rx: u64,
    pub tx: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcessUnits {
    pub ticks_per_second: f64,
    pub page_size: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cache {
    pub level: u8,
    pub kind: &'static str,
    pub size: u64,
    pub instances: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Processor {
    pub name: Option<String>,
    pub vendor: Option<String>,
    pub cores: usize,
    pub threads: usize,
    pub mhz: Option<f64>,
    pub max_mhz: Option<f64>,
    pub caches: Vec<Cache>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Boot {
    pub uefi: Option<bool>,
    pub secure: Option<bool>,
}

pub const KERNEL_PREFIX: &str = if cfg!(target_os = "linux") {
    "Linux "
} else if cfg!(target_os = "macos") {
    "Darwin "
} else {
    ""
};

pub const fn privileged_reads() -> bool {
    cfg!(target_os = "linux")
}

pub fn disk_usage(path: &str) -> Option<(f64, f64)> {
    #[cfg(unix)]
    return unix::usage(path);
    #[cfg(windows)]
    return disk_space(path);
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        None
    }
}

pub fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn open_path(path: &std::path::Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(path).spawn();
}

fn env_dir(name: &str) -> Option<PathBuf> {
    std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from)
}

pub fn config_base() -> Option<PathBuf> {
    if cfg!(windows) {
        env_dir("APPDATA")
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Application Support"))
    } else {
        env_dir("XDG_CONFIG_HOME").or_else(|| home().map(|h| h.join(".config")))
    }
}

pub fn cache_base() -> Option<PathBuf> {
    if cfg!(windows) {
        env_dir("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        home().map(|h| h.join("Library").join("Caches"))
    } else {
        env_dir("XDG_CACHE_HOME").or_else(|| home().map(|h| h.join(".cache")))
    }
}

use std::ffi::CString;

pub fn usage(path: &str) -> Option<(f64, f64)> {
    let path = CString::new(path).ok()?;
    let mut stats: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(path.as_ptr(), &mut stats) } != 0 {
        return None;
    }
    let fragment = stats.f_frsize as f64;
    let total = stats.f_blocks as f64 * fragment;
    let used = (stats.f_blocks as f64 - stats.f_bfree as f64).max(0.0) * fragment;
    Some((total, used))
}

pub fn local_time(seconds: i64) -> Option<(i32, u32, u32, u32, u32)> {
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let time: libc::time_t = seconds as libc::time_t;
    if unsafe { libc::localtime_r(&time, &mut tm) }.is_null() {
        return None;
    }
    Some((tm.tm_year + 1900, (tm.tm_mon + 1) as u32, tm.tm_mday as u32, tm.tm_hour as u32, tm.tm_min as u32))
}

pub fn page_size() -> f64 {
    unsafe { libc::sysconf(libc::_SC_PAGESIZE) }.max(1) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_file_system_usage() {
        let (size, used) = usage("/").expect("statvfs on /");
        assert!(size > 0.0 && used <= size);
        assert!(usage("/definitely/not/a/mount/point").is_none());
        assert!(usage("bad\0path").is_none());
    }

    #[test]
    fn converts_to_local_time() {
        let (year, month, day, hour, minute) = local_time(1_700_000_000).expect("local time");
        assert_eq!((year, month), (2023, 11));
        assert!((13..=15).contains(&day) && hour < 24 && minute < 60);
        assert!(page_size() >= 1024.0);
    }
}

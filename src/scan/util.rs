use std::cmp::Ordering;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::str::FromStr;

const PLACEHOLDERS: &[&str] = &[
    "to be filled by o.e.m.",
    "default string",
    "not specified",
    "not applicable",
    "not available",
    "system product name",
    "system manufacturer",
    "system version",
    "system serial number",
    "base board serial number",
    "chassis serial number",
    "chassis version",
    "chassis manufacture",
    "type1productconfigid",
    "type2 - board serial number",
    "type2 - board version",
    "type2 - board product name1",
    "o.e.m.",
    "oem",
    "none",
    "unknown",
    "123456789",
    "0123456789",
    "xxxxxxxxxxxx",
    "sernum0",
    "no dimm",
    "x.x",
    "-cf",
];

pub fn is_placeholder(s: &str) -> bool {
    let lower = s.trim().to_ascii_lowercase();
    let filler = lower.len() > 4 && lower.chars().all(|c| matches!(c, '0' | 'f' | ' '));
    lower.is_empty() || filler || PLACEHOLDERS.contains(&lower.as_str())
}

pub fn read(path: impl AsRef<Path>) -> Option<String> {
    let text = fs::read_to_string(path).ok()?;
    let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    (!is_placeholder(text)).then(|| text.to_string())
}

pub fn read_num<T: FromStr>(path: impl AsRef<Path>) -> Option<T> {
    read(path)?.parse().ok()
}

pub fn read_hex(path: impl AsRef<Path>) -> Option<u32> {
    let text = read(path)?;
    u32::from_str_radix(text.trim_start_matches("0x"), 16).ok()
}

pub fn link_name(path: impl AsRef<Path>) -> Option<String> {
    let target = fs::read_link(path).ok()?;
    Some(target.file_name()?.to_string_lossy().into_owned())
}

pub fn exists(path: impl AsRef<Path>) -> bool {
    path.as_ref().exists()
}

pub fn uevent(dir: &Path) -> HashMap<String, String> {
    key_values(&fs::read_to_string(dir.join("uevent")).unwrap_or_default(), None)
}

pub fn udev_block_properties(devnum: &str) -> HashMap<String, String> {
    let text = fs::read_to_string(format!("/run/udev/data/b{devnum}")).unwrap_or_default();
    key_values(&text, Some("E:"))
}

fn key_values(text: &str, prefix: Option<&str>) -> HashMap<String, String> {
    text.lines()
        .filter_map(|line| match prefix {
            Some(p) => line.strip_prefix(p),
            None => Some(line),
        })
        .filter_map(|line| line.split_once('='))
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

pub fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    dirs.sort_by(|a, b| natural_cmp(&a.0, &b.0));
    dirs
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    fn split(s: &str) -> (&str, u64) {
        let digits = s.bytes().rev().take_while(u8::is_ascii_digit).count();
        let (head, tail) = s.split_at(s.len() - digits);
        (head, tail.parse().unwrap_or(0))
    }
    split(a).cmp(&split(b)).then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_firmware_placeholders() {
        assert!(is_placeholder("To Be Filled By O.E.M."));
        assert!(is_placeholder("0000000000"));
        assert!(is_placeholder("  "));
        assert!(!is_placeholder("B850 EAGLE WIFI6E"));
        assert!(!is_placeholder("F1"));
    }

    #[test]
    fn sorts_numbers_naturally() {
        let mut names = vec!["input10", "input2", "input1"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["input1", "input2", "input10"]);
    }
}

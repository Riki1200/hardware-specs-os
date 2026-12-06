use crate::model::Units;

pub fn bytes(v: f64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = v;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{v:.0} {}", UNITS[i]) } else { format!("{v:.1} {}", UNITS[i]) }
}

pub fn fraction_bytes(used: f64, total: f64) -> String {
    let (used, total) = (bytes(used), bytes(total));
    match (used.rsplit_once(' '), total.rsplit_once(' ')) {
        (Some((amount, unit)), Some((_, total_unit))) if unit == total_unit => format!("{amount} / {total}"),
        _ => format!("{used} / {total}"),
    }
}

const PCIE_LANE_MBPS: [(f64, &str, f64); 6] =
    [(2.5, "1.0", 250.0), (5.0, "2.0", 500.0), (8.0, "3.0", 985.0), (16.0, "4.0", 1969.0), (32.0, "5.0", 3938.0), (64.0, "6.0", 7563.0)];

pub fn pcie_link(link: &str) -> Option<String> {
    let (speed, width) = link.split_once(" GT/s x")?;
    let speed: f64 = speed.trim().parse().ok()?;
    let lanes: f64 = width.trim().parse().ok()?;
    let (_, generation, lane) = PCIE_LANE_MBPS.iter().find(|(gt, _, _)| (gt - speed).abs() < 0.01)?;
    let total = lane * lanes;
    let bandwidth = if total >= 1000.0 { format!("{:.1} GB/s", total / 1000.0) } else { format!("{total:.0} MB/s") };
    Some(format!("PCIe {generation} ×{lanes} · {bandwidth}"))
}

pub fn iso_date(date: &str) -> Option<String> {
    let mut parts = date.trim().split('/');
    let (month, day, year) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || year.len() != 4 {
        return None;
    }
    let (month, day, year): (u32, u32, u32) = (month.parse().ok()?, day.parse().ok()?, year.parse().ok()?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then(|| format!("{year}-{month:02}-{day:02}"))
}

pub fn hertz(v: f64) -> String {
    if v >= 1e9 {
        format!("{:.2} GHz", v / 1e9)
    } else if v >= 1e6 {
        format!("{:.0} MHz", v / 1e6)
    } else {
        format!("{v:.0} Hz")
    }
}

pub fn bits(v: f64) -> String {
    if v >= 1e9 {
        format!("{:.1} Gbit/s", v / 1e9)
    } else if v >= 1e6 {
        format!("{:.0} Mbit/s", v / 1e6)
    } else {
        format!("{v:.0} bit/s")
    }
}

pub fn rate(bytes_per_second: f64) -> String {
    format!("{}/s", bytes(bytes_per_second))
}

pub fn with_units(v: f64, units: Units) -> String {
    match units {
        Units::Bytes => bytes(v),
        Units::Hertz => hertz(v),
        Units::BitsPerSecond => bits(v),
        Units::MilliwattHours => format!("{} mWh", plain(v)),
        Units::MilliampHours => format!("{} mAh", plain(v)),
        Units::None => plain(v),
    }
}

fn plain(v: f64) -> String {
    if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v:.2}") }
}

pub fn local_time(seconds: i64) -> String {
    crate::platform::local_time(seconds)
        .map(|(year, month, day, hour, minute)| format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}"))
        .unwrap_or_default()
}

pub fn now() -> String {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    local_time(seconds as i64)
}

pub fn duration_hours(hours: u64) -> String {
    match hours {
        0..48 => format!("{hours} h"),
        _ => format!("{hours} h · {} d", hours / 24),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_durations_and_dates() {
        assert_eq!(duration_hours(5), "5 h");
        assert_eq!(duration_hours(4321), "4321 h · 180 d");
        let date = local_time(1_700_000_000);
        assert_eq!(date.len(), 16);
        assert!(date.starts_with("2023-11-1"));
        assert_eq!(now().len(), 16);
    }

    #[test]
    fn explains_pcie_links_and_dates() {
        assert_eq!(pcie_link("2.5 GT/s x1").as_deref(), Some("PCIe 1.0 ×1 · 250 MB/s"));
        assert_eq!(pcie_link("16.0 GT/s x16").as_deref(), Some("PCIe 4.0 ×16 · 31.5 GB/s"));
        assert_eq!(pcie_link("8.0 GT/s x4").as_deref(), Some("PCIe 3.0 ×4 · 3.9 GB/s"));
        assert_eq!(pcie_link("weird"), None);
        assert_eq!(iso_date("09/26/2024").as_deref(), Some("2024-09-26"));
        assert_eq!(iso_date("2024-09-26"), None);
        assert_eq!(iso_date("13/01/2024"), None);
    }

    #[test]
    fn formats_binary_sizes() {
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(1536.0), "1.5 KiB");
        assert_eq!(bytes(16.0 * 1024.0 * 1024.0 * 1024.0), "16.0 GiB");
        let gib = 1024.0 * 1024.0 * 1024.0;
        assert_eq!(fraction_bytes(1.4 * gib, 16.0 * gib), "1.4 / 16.0 GiB");
        assert_eq!(fraction_bytes(15.9 * 1024.0 * 1024.0, 0.5 * gib), "15.9 / 512.0 MiB");
        assert_eq!(fraction_bytes(900.0 * 1024.0 * 1024.0, 2.0 * gib), "900.0 MiB / 2.0 GiB");
    }

    #[test]
    fn formats_frequencies_and_speeds() {
        assert_eq!(hertz(5_452_214_000.0), "5.45 GHz");
        assert_eq!(hertz(33_000_000.0), "33 MHz");
        assert_eq!(bits(1e9), "1.0 Gbit/s");
        assert_eq!(bits(480e6), "480 Mbit/s");
    }

    #[test]
    fn formats_by_units() {
        assert_eq!(with_units(52000.0, Units::MilliwattHours), "52000 mWh");
        assert_eq!(with_units(1.5, Units::None), "1.50");
        assert_eq!(with_units(2048.0, Units::Bytes), "2.0 KiB");
    }
}

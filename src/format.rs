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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_binary_sizes() {
        assert_eq!(bytes(512.0), "512 B");
        assert_eq!(bytes(1536.0), "1.5 KiB");
        assert_eq!(bytes(16.0 * 1024.0 * 1024.0 * 1024.0), "16.0 GiB");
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

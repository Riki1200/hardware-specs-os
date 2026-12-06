#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Family {
    Legacy,
    Sse,
    Avx,
    Avx512,
    Amx,
    Neon,
    Sve,
    Other,
}

impl Family {
    pub const ALL: [Family; 8] =
        [Family::Legacy, Family::Sse, Family::Avx, Family::Avx512, Family::Amx, Family::Neon, Family::Sve, Family::Other];

    pub fn of(flag: &str) -> Family {
        let flag = flag.to_ascii_lowercase();
        if flag.starts_with("avx512") {
            Family::Avx512
        } else if flag.starts_with("avx") || ["fma", "fma4", "f16c", "xop"].contains(&flag.as_str()) {
            Family::Avx
        } else if flag.starts_with("sse") || flag == "ssse3" || flag == "pni" || flag == "misalignsse" {
            Family::Sse
        } else if flag.starts_with("amx") {
            Family::Amx
        } else if flag.starts_with("mmx") || flag.starts_with("3dnow") {
            Family::Legacy
        } else if flag.starts_with("asimd") || flag == "neon" || flag == "fphp" {
            Family::Neon
        } else if flag.starts_with("sve") {
            Family::Sve
        } else {
            Family::Other
        }
    }

    pub const fn id(self) -> &'static str {
        match self {
            Family::Legacy => "flags-family-legacy",
            Family::Sse => "flags-family-sse",
            Family::Avx => "flags-family-avx",
            Family::Avx512 => "flags-family-avx512",
            Family::Amx => "flags-family-amx",
            Family::Neon => "flags-family-neon",
            Family::Sve => "flags-family-sve",
            Family::Other => "flags-family-other",
        }
    }
}

const ORDER: &[&str] = &[
    "mmx",
    "mmxext",
    "3dnow",
    "3dnowext",
    "3dnowprefetch",
    "sse",
    "sse2",
    "pni",
    "ssse3",
    "sse4a",
    "sse4_1",
    "sse4_2",
    "misalignsse",
    "avx",
    "f16c",
    "fma",
    "fma4",
    "xop",
    "avx2",
    "avx_vnni",
    "avx_vnni_int8",
    "avx_ifma",
    "avx_ne_convert",
    "avx512f",
    "avx512cd",
    "avx512bw",
    "avx512dq",
    "avx512vl",
    "avx512ifma",
    "avx512vbmi",
    "avx512_vbmi2",
    "avx512_vnni",
    "avx512_bitalg",
    "avx512_vpopcntdq",
    "avx512_bf16",
    "avx512_fp16",
    "avx512_vp2intersect",
    "amx_tile",
    "amx_bf16",
    "amx_int8",
    "fpu",
    "lm",
    "aes",
    "vaes",
    "pclmulqdq",
    "vpclmulqdq",
    "sha_ni",
];

pub fn sort(flags: &mut [&(String, String)]) {
    let rank = |flag: &str| ORDER.iter().position(|o| *o == flag).unwrap_or(ORDER.len());
    flags.sort_by(|a, b| rank(&a.0).cmp(&rank(&b.0)).then_with(|| a.0.cmp(&b.0)));
}

const LABELS: &[(&str, &str)] = &[
    ("pni", "SSE3"),
    ("sse4_1", "SSE4.1"),
    ("sse4_2", "SSE4.2"),
    ("sse4a", "SSE4a"),
    ("mmxext", "MMX+"),
    ("3dnow", "3DNow!"),
    ("3dnowext", "3DNow!+"),
    ("3dnowprefetch", "3DNow! Prefetch"),
    ("fma", "FMA3"),
    ("avx_vnni", "AVX-VNNI"),
    ("avx_vnni_int8", "AVX-VNNI-INT8"),
    ("avx_ifma", "AVX-IFMA"),
    ("avx_ne_convert", "AVX-NE-CONVERT"),
    ("aes", "AES-NI"),
    ("sha_ni", "SHA"),
    ("vmx", "VT-x"),
    ("svm", "AMD-V"),
    ("lm", "x86-64"),
    ("ht", "SMT"),
    ("asimd", "NEON"),
];

pub fn label(flag: &str, family: Family) -> String {
    if let Some((_, label)) = LABELS.iter().find(|(key, _)| *key == flag) {
        return (*label).to_string();
    }
    let short = match family {
        Family::Avx512 => flag.strip_prefix("avx512"),
        Family::Amx => flag.strip_prefix("amx"),
        _ => None,
    };
    match short.map(|s| s.trim_start_matches('_')).filter(|s| !s.is_empty()) {
        Some(rest) => rest.to_uppercase(),
        None => flag.replace('_', " ").to_uppercase(),
    }
}

const V2: &[&str] = &["cx16", "lahf_lm", "popcnt", "pni", "sse4_1", "sse4_2", "ssse3"];
const V3: &[&str] = &["avx", "avx2", "bmi1", "bmi2", "f16c", "fma", "abm", "movbe", "xsave"];
const V4: &[&str] = &["avx512f", "avx512bw", "avx512cd", "avx512dq", "avx512vl"];

pub fn x86_level(flags: &[&str]) -> Option<u8> {
    let all = |list: &[&str]| list.iter().all(|f| flags.contains(f));
    if !flags.contains(&"lm") {
        return None;
    }
    let mut level = 1;
    for list in [V2, V3, V4] {
        if !all(list) {
            break;
        }
        level += 1;
    }
    Some(level)
}

pub struct Feature {
    pub label: &'static str,
    pub id: &'static str,
    pub present: bool,
}

pub fn essentials(flags: &[&str]) -> Vec<Feature> {
    let any = |list: &[&str]| list.iter().any(|f| flags.contains(f));
    let checks: &[(&'static str, &'static str, &[&str])] = if flags.contains(&"lm") || flags.contains(&"sse2") {
        &[
            ("SSE4.2", "feature-sse42", &["sse4_2"]),
            ("AVX2", "feature-avx2", &["avx2"]),
            ("AVX-512", "feature-avx512", &["avx512f"]),
            ("AES-NI", "feature-aes", &["aes"]),
            ("SHA", "feature-sha", &["sha_ni"]),
            ("VT-x / AMD-V", "feature-virtualization", &["vmx", "svm"]),
        ]
    } else {
        &[
            ("NEON", "feature-neon", &["asimd", "neon"]),
            ("SVE", "feature-sve", &["sve"]),
            ("AES", "feature-aes", &["aes"]),
            ("SHA-2", "feature-sha", &["sha2"]),
            ("CRC32", "feature-crc32", &["crc32"]),
        ]
    };
    checks.iter().map(|(label, id, keys)| Feature { label, id, present: any(keys) }).collect()
}

pub fn best_vector(flags: &[&str]) -> Option<&'static str> {
    let has = |prefix: &str| flags.iter().any(|f| f.starts_with(prefix));
    [
        ("amx", "AMX"),
        ("avx512", "AVX-512"),
        ("avx2", "AVX2"),
        ("avx", "AVX"),
        ("sve", "SVE"),
        ("asimd", "NEON"),
        ("sse4_2", "SSE4.2"),
        ("sse2", "SSE2"),
    ]
    .into_iter()
    .find(|(prefix, _)| has(prefix))
    .map(|(_, name)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    const V1: &[&str] = &["lm", "cmov", "cx8", "fpu", "fxsr", "mmx", "syscall", "sse2"];

    #[test]
    fn labels_flags_for_people() {
        assert_eq!(label("sse4_1", Family::Sse), "SSE4.1");
        assert_eq!(label("pni", Family::Sse), "SSE3");
        assert_eq!(label("avx512_vnni", Family::Avx512), "VNNI");
        assert_eq!(label("avx512f", Family::Avx512), "F");
        assert_eq!(label("amx_tile", Family::Amx), "TILE");
        assert_eq!(label("constant_tsc", Family::Other), "CONSTANT TSC");
        assert_eq!(Family::of("avx512bw"), Family::Avx512);
        assert_eq!(Family::of("f16c"), Family::Avx);
        assert_eq!(Family::of("pni"), Family::Sse);
        assert_eq!(Family::of("xsave"), Family::Other);
    }

    #[test]
    fn sorts_vector_flags_by_generation() {
        let raw: Vec<(String, String)> =
            ["avx2", "sse2", "pni", "avx", "sse4_2", "mmx", "zzz", "sse"].iter().map(|f| ((*f).to_string(), String::new())).collect();
        let mut flags: Vec<&(String, String)> = raw.iter().collect();
        sort(&mut flags);
        let names: Vec<&str> = flags.iter().map(|f| f.0.as_str()).collect();
        assert_eq!(names, ["mmx", "sse", "sse2", "pni", "sse4_2", "avx", "avx2", "zzz"]);
    }

    #[test]
    fn computes_the_x86_64_level() {
        let v3 = [V1, V2, V3].concat();
        assert_eq!(x86_level(&v3), Some(3));
        assert_eq!(x86_level(&[V1, V2, V3, V4].concat()), Some(4));
        assert_eq!(x86_level(V1), Some(1));
        assert_eq!(x86_level(&["asimd", "aes"]), None);
        let features = essentials(&v3);
        assert!(features.iter().any(|f| f.label == "AVX2" && f.present));
        assert!(features.iter().any(|f| f.label == "AVX-512" && !f.present));
        assert_eq!(best_vector(&v3), Some("AVX2"));
        assert_eq!(best_vector(&["asimd", "aes"]), Some("NEON"));
        assert_eq!(best_vector(&["fpu"]), None);
    }
}

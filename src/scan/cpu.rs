use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;

use super::util::{read, read_num, subdirs};
use crate::format;
use crate::model::{Class, Node, Units};

const CPU_DIR: &str = "/sys/devices/system/cpu";

type Block = HashMap<String, String>;

pub struct CpuScan {
    pub nodes: Vec<Node>,
    pub flags: BTreeSet<String>,
    pub logical: usize,
}

struct CpuInfo {
    blocks: Vec<Block>,
    global: Block,
}

impl CpuInfo {
    fn read() -> CpuInfo {
        let text = fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
        let mut blocks = Vec::new();
        let mut global = Block::new();
        for chunk in text.split("\n\n") {
            let block: Block =
                chunk.lines().filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
            if block.contains_key("processor") && block.len() > 1 {
                blocks.push(block);
            } else {
                global.extend(block);
            }
        }
        CpuInfo { blocks, global }
    }

    fn block(&self, cpu: usize) -> Option<&Block> {
        self.blocks.iter().find(|b| b.get("processor").and_then(|p| p.parse::<usize>().ok()) == Some(cpu)).or(self.blocks.first())
    }
}

pub fn scan() -> CpuScan {
    let info = CpuInfo::read();
    let online = read(format!("{CPU_DIR}/online")).map(|s| cpu_list(&s)).unwrap_or_default();
    let present = read(format!("{CPU_DIR}/present")).map_or_else(|| online.clone(), |s| cpu_list(&s));

    let mut packages: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for &cpu in &present {
        let package = read_num::<i64>(topology(cpu, "physical_package_id")).unwrap_or(0).max(0);
        packages.entry(package).or_default().push(cpu);
    }
    if packages.is_empty() {
        packages.insert(0, (0..info.blocks.len().max(1)).collect());
    }

    let multiple = packages.len() > 1;
    let mut flags = BTreeSet::new();
    let nodes = packages
        .iter()
        .enumerate()
        .map(|(n, (package, cpus))| {
            let id = if multiple { format!("cpu:{n}") } else { "cpu".to_string() };
            let node = package_node(&info, id, *package, cpus, &online);
            flags.extend(node.caps.iter().map(|(k, _)| k.clone()));
            node
        })
        .collect();
    CpuScan { nodes, flags, logical: present.len() }
}

pub fn from_platform(processor: crate::platform::Processor) -> CpuScan {
    let mut node = Node::new(Class::Processor, "cpu");
    node.description = Some("CPU".into());
    node.businfo = Some("cpu@0".into());
    let (vendor, brand, flags) = cpuid();
    node.product = processor.name.or(brand);
    node.vendor = processor.vendor.or(vendor).map(|v| vendor_name(&v));
    let threads = processor.threads.max(1);
    let cores = if processor.cores == 0 { threads } else { processor.cores };
    node.set("cores", cores.to_string());
    node.set("enabledcores", cores.to_string());
    node.set("threads", threads.to_string());
    node.units = Units::Hertz;
    node.size = processor.mhz.map(|m| m * 1e6);
    node.capacity = processor.max_mhz.map(|m| m * 1e6);
    node.width = Some(if cfg!(target_pointer_width = "64") { 64 } else { 32 });
    for flag in &flags {
        node.cap(flag, flag_description(flag));
    }
    node.children = processor
        .caches
        .iter()
        .enumerate()
        .map(|(i, cache)| {
            let mut child = Node::new(Class::Memory, format!("cache:{i}"));
            child.description = Some(match cache.kind {
                "Data" => format!("L{} data cache", cache.level),
                "Instruction" => format!("L{} instruction cache", cache.level),
                _ => format!("L{} cache", cache.level),
            });
            let instances = cache.instances.max(1);
            child.size = Some((cache.size * instances as u64) as f64);
            child.units = Units::Bytes;
            child.set("instances", instances.to_string());
            child.set("per_instance", format::bytes(cache.size as f64));
            child.cap(&cache.kind.to_lowercase(), "");
            child
        })
        .collect();
    CpuScan { nodes: vec![node], flags: flags.into_iter().collect(), logical: threads }
}

#[cfg(target_arch = "x86_64")]
fn cpuid() -> (Option<String>, Option<String>, Vec<String>) {
    use std::arch::x86_64::{__cpuid, __cpuid_count};
    let text = |words: &[u32]| -> String {
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).filter(|&b| b != 0).collect();
        String::from_utf8_lossy(&bytes).trim().to_string()
    };
    let leaf0 = __cpuid(0);
    let vendor = text(&[leaf0.ebx, leaf0.edx, leaf0.ecx]);
    let extended = __cpuid(0x8000_0000).eax;
    let brand = (extended >= 0x8000_0004).then(|| {
        let words: Vec<u32> = (0x8000_0002..=0x8000_0004u32)
            .flat_map(|leaf| {
                let r = __cpuid(leaf);
                [r.eax, r.ebx, r.ecx, r.edx]
            })
            .collect();
        text(&words)
    });
    let leaf1 = __cpuid(1);
    let leaf7 = if leaf0.eax >= 7 { __cpuid_count(7, 0) } else { __cpuid(0) };
    let ext1 = if extended >= 0x8000_0001 { __cpuid(0x8000_0001) } else { __cpuid(0) };
    let bits: [(&str, u32, u32); 43] = [
        ("fpu", leaf1.edx, 0),
        ("cx8", leaf1.edx, 8),
        ("fxsr", leaf1.edx, 24),
        ("cx16", leaf1.ecx, 13),
        ("movbe", leaf1.ecx, 22),
        ("pclmulqdq", leaf1.ecx, 1),
        ("vmx", leaf1.ecx, 5),
        ("xsave", leaf1.ecx, 26),
        ("f16c", leaf1.ecx, 29),
        ("avx512dq", leaf7.ebx, 17),
        ("rdseed", leaf7.ebx, 18),
        ("avx512cd", leaf7.ebx, 28),
        ("avx512bw", leaf7.ebx, 30),
        ("avx512vl", leaf7.ebx, 31),
        ("vaes", leaf7.ecx, 9),
        ("lahf_lm", ext1.ecx, 0),
        ("svm", ext1.ecx, 2),
        ("abm", ext1.ecx, 5),
        ("tsc", leaf1.edx, 4),
        ("pae", leaf1.edx, 6),
        ("cmov", leaf1.edx, 15),
        ("mmx", leaf1.edx, 23),
        ("sse", leaf1.edx, 25),
        ("sse2", leaf1.edx, 26),
        ("ht", leaf1.edx, 28),
        ("pni", leaf1.ecx, 0),
        ("ssse3", leaf1.ecx, 9),
        ("fma", leaf1.ecx, 12),
        ("sse4_1", leaf1.ecx, 19),
        ("sse4_2", leaf1.ecx, 20),
        ("popcnt", leaf1.ecx, 23),
        ("aes", leaf1.ecx, 25),
        ("avx", leaf1.ecx, 28),
        ("rdrand", leaf1.ecx, 30),
        ("hypervisor", leaf1.ecx, 31),
        ("bmi1", leaf7.ebx, 3),
        ("avx2", leaf7.ebx, 5),
        ("bmi2", leaf7.ebx, 8),
        ("avx512f", leaf7.ebx, 16),
        ("sha_ni", leaf7.ebx, 29),
        ("lm", ext1.edx, 29),
        ("nx", ext1.edx, 20),
        ("syscall", ext1.edx, 11),
    ];
    let flags = bits.iter().filter(|(_, register, bit)| register & (1 << bit) != 0).map(|(name, _, _)| name.to_string()).collect();
    (Some(vendor).filter(|v| !v.is_empty()), brand.filter(|b| !b.is_empty()), flags)
}

#[cfg(not(target_arch = "x86_64"))]
fn cpuid() -> (Option<String>, Option<String>, Vec<String>) {
    (None, None, Vec::new())
}

fn package_node(info: &CpuInfo, id: String, package: i64, cpus: &[usize], online: &[usize]) -> Node {
    let mut node = Node::new(Class::Processor, id);
    node.description = Some("CPU".into());
    node.businfo = Some(format!("cpu@{package}"));
    let first = info.block(cpus[0]);

    node.product = model_name(info, cpus);
    node.vendor = first
        .and_then(|b| b.get("vendor_id").or_else(|| b.get("CPU implementer")))
        .map(|v| vendor_name(v))
        .or_else(|| first.and_then(|b| b.get("mvendorid")).map(|v| format!("RISC-V ({v})")));

    if let Some(block) = first {
        if let (Some(family), Some(model)) = (block.get("cpu family"), block.get("model")) {
            let stepping = block.get("stepping").map_or("0", String::as_str);
            node.version = Some(format!("{family}.{model}.{stepping}"));
            node.set("family", family);
            node.set("model", model);
            node.set("stepping", stepping);
        }
        if let Some(microcode) = block.get("microcode") {
            node.set("microcode", microcode);
        }
        if let Some(variant) = block.get("CPU variant").or_else(|| block.get("CPU revision")) {
            node.version = Some(variant.clone());
        }
        if let Some(bugs) = block.get("bugs") {
            node.set("bugs", bugs);
        }
    }
    for (name, status) in vulnerabilities(Path::new(CPU_DIR).join("vulnerabilities").as_path()) {
        node.set(&format!("vuln.{name}"), status);
    }

    let cores: BTreeSet<(i64, i64)> = cpus
        .iter()
        .map(|&cpu| {
            let core = read_num(topology(cpu, "core_id")).unwrap_or(cpu as i64);
            let die = read_num(topology(cpu, "die_id")).or_else(|| read_num(topology(cpu, "cluster_id")));
            (core, die.unwrap_or(0))
        })
        .collect();
    let enabled = cpus.iter().filter(|c| online.contains(c)).count();
    node.set("cores", cores.len().to_string());
    node.set("enabledcores", cores.len().min(enabled).to_string());
    node.set("threads", cpus.len().to_string());

    let max_khz = |file: &str| cpus.iter().filter_map(|&c| read_num::<f64>(cpufreq(c, file))).reduce(f64::max);
    node.units = Units::Hertz;
    node.size = max_khz("scaling_cur_freq").map(|k| k * 1000.0).or_else(|| {
        let mhz = first.and_then(|b| b.get("cpu MHz"))?.parse::<f64>().ok()?;
        Some(mhz * 1e6)
    });
    node.capacity = max_khz("cpuinfo_max_freq").map(|k| k * 1000.0);
    if let Some(min) = cpus.iter().filter_map(|&c| read_num::<f64>(cpufreq(c, "cpuinfo_min_freq"))).reduce(f64::min) {
        node.set("minfreq", format::hertz(min * 1000.0));
    }
    if let Some(governor) = read(cpufreq(cpus[0], "scaling_governor")) {
        node.set("governor", governor);
    }
    if let Some(driver) = read(cpufreq(cpus[0], "scaling_driver")) {
        node.set("cpufreq", driver);
    }

    let feature_list: Vec<&str> = first
        .and_then(|b| b.get("flags").or_else(|| b.get("Features")).or_else(|| b.get("isa")))
        .map(|f| f.split_whitespace().collect())
        .unwrap_or_default();
    let long_mode = feature_list.contains(&"lm") || cfg!(target_pointer_width = "64");
    node.width = Some(if long_mode { 64 } else { 32 });
    for flag in feature_list {
        node.cap(flag, flag_description(flag));
    }

    node.children = caches(cpus);
    node
}

fn vulnerabilities(dir: &Path) -> Vec<(String, String)> {
    let mut entries: Vec<(String, String)> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let status = read(entry.path())?;
            Some((name, status))
        })
        .collect();
    entries.sort();
    entries
}

fn topology(cpu: usize, file: &str) -> String {
    format!("{CPU_DIR}/cpu{cpu}/topology/{file}")
}

fn cpufreq(cpu: usize, file: &str) -> String {
    format!("{CPU_DIR}/cpu{cpu}/cpufreq/{file}")
}

fn cpu_list(list: &str) -> Vec<usize> {
    list.split(',')
        .filter(|part| !part.is_empty())
        .flat_map(|part| match part.split_once('-') {
            Some((a, b)) => (a.parse().unwrap_or(0)..=b.parse().unwrap_or(0)).collect::<Vec<_>>(),
            None => part.parse().into_iter().collect(),
        })
        .collect()
}

fn model_name(info: &CpuInfo, cpus: &[usize]) -> Option<String> {
    let first = info.block(cpus[0]);
    let named = first.and_then(|b| ["model name", "cpu model", "uarch", "cpu"].iter().find_map(|key| b.get(*key)).cloned());
    if named.is_some() {
        return named;
    }
    let mut parts: Vec<String> = Vec::new();
    for block in cpus.iter().filter_map(|&c| info.block(c)) {
        if let (Some(implementer), Some(part)) = (block.get("CPU implementer"), block.get("CPU part")) {
            let name = arm_part(implementer, part);
            if !parts.contains(&name) {
                parts.push(name);
            }
        }
    }
    if !parts.is_empty() {
        return Some(parts.join(" + "));
    }
    first
        .and_then(|b| b.get("Processor"))
        .or_else(|| info.global.get("Hardware"))
        .or_else(|| info.global.get("Processor"))
        .cloned()
        .or_else(devicetree_cpu)
}

fn devicetree_cpu() -> Option<String> {
    subdirs(Path::new("/proc/device-tree/cpus")).into_iter().find_map(|(_, path)| {
        let compatible = fs::read(path.join("compatible")).ok()?;
        let text = String::from_utf8_lossy(&compatible);
        text.split('\0').find(|s| !s.is_empty()).map(str::to_string)
    })
}

fn vendor_name(code: &str) -> String {
    match code.trim() {
        "AuthenticAMD" => "Advanced Micro Devices [AMD]",
        "GenuineIntel" => "Intel Corp.",
        "HygonGenuine" => "Hygon",
        "CentaurHauls" => "Centaur",
        "Shanghai" => "Zhaoxin",
        "0x41" => "ARM",
        "0x42" => "Broadcom",
        "0x43" => "Cavium",
        "0x48" => "HiSilicon",
        "0x4e" => "NVIDIA",
        "0x51" => "Qualcomm",
        "0x53" => "Samsung",
        "0x61" => "Apple",
        "0x6d" => "Microsoft",
        "0xc0" => "Ampere Computing",
        other => other,
    }
    .to_string()
}

fn arm_part(implementer: &str, part: &str) -> String {
    let name = match (implementer, part) {
        ("0x41", "0xd03") => "Cortex-A53",
        ("0x41", "0xd04") => "Cortex-A35",
        ("0x41", "0xd05") => "Cortex-A55",
        ("0x41", "0xd07") => "Cortex-A57",
        ("0x41", "0xd08") => "Cortex-A72",
        ("0x41", "0xd09") => "Cortex-A73",
        ("0x41", "0xd0a") => "Cortex-A75",
        ("0x41", "0xd0b") => "Cortex-A76",
        ("0x41", "0xd0c") => "Neoverse-N1",
        ("0x41", "0xd0d") => "Cortex-A77",
        ("0x41", "0xd40") => "Neoverse-V1",
        ("0x41", "0xd41") => "Cortex-A78",
        ("0x41", "0xd44") => "Cortex-X1",
        ("0x41", "0xd46") => "Cortex-A510",
        ("0x41", "0xd47") => "Cortex-A710",
        ("0x41", "0xd48") => "Cortex-X2",
        ("0x41", "0xd49") => "Neoverse-N2",
        ("0x41", "0xd4b") => "Cortex-A78C",
        ("0x41", "0xd4d") => "Cortex-A715",
        ("0x41", "0xd4e") => "Cortex-X3",
        ("0x41", "0xd4f") => "Neoverse-V2",
        ("0x41", "0xd80") => "Cortex-A520",
        ("0x41", "0xd81") => "Cortex-A720",
        ("0x41", "0xd82") => "Cortex-X4",
        ("0x61", _) => "Apple Silicon",
        ("0x51", _) => "Qualcomm Kryo",
        _ => return format!("{} {part}", vendor_name(implementer)),
    };
    name.to_string()
}

fn caches(cpus: &[usize]) -> Vec<Node> {
    struct Cache {
        each: u64,
        ways: Option<u32>,
        instances: BTreeSet<String>,
    }
    let mut caches: BTreeMap<(u8, String), Cache> = BTreeMap::new();
    for &cpu in cpus {
        for (name, dir) in subdirs(Path::new(&format!("{CPU_DIR}/cpu{cpu}/cache"))) {
            if !name.starts_with("index") {
                continue;
            }
            let (Some(level), Some(kind), Some(size)) = (read_num::<u8>(dir.join("level")), read(dir.join("type")), read(dir.join("size")))
            else {
                continue;
            };
            let shared = read(dir.join("shared_cpu_list")).unwrap_or_else(|| cpu.to_string());
            let entry = caches.entry((level, kind)).or_insert_with(|| Cache {
                each: parse_size(&size),
                ways: read_num(dir.join("ways_of_associativity")),
                instances: BTreeSet::new(),
            });
            entry.instances.insert(shared);
        }
    }
    caches
        .into_iter()
        .enumerate()
        .map(|(i, ((level, kind), cache))| {
            let mut node = Node::new(Class::Memory, format!("cache:{i}"));
            node.description = Some(match kind.as_str() {
                "Data" => format!("L{level} data cache"),
                "Instruction" => format!("L{level} instruction cache"),
                _ => format!("L{level} cache"),
            });
            node.size = Some((cache.each * cache.instances.len() as u64) as f64);
            node.units = Units::Bytes;
            node.set("instances", cache.instances.len().to_string());
            node.set("per_instance", format::bytes(cache.each as f64));
            if let Some(ways) = cache.ways.filter(|&w| w > 0) {
                node.set("ways", ways.to_string());
            }
            node.cap(&kind.to_lowercase(), "");
            node
        })
        .collect()
}

fn parse_size(size: &str) -> u64 {
    let (number, multiplier) = match size.chars().last() {
        Some('K') => (&size[..size.len() - 1], 1 << 10),
        Some('M') => (&size[..size.len() - 1], 1 << 20),
        Some('G') => (&size[..size.len() - 1], 1 << 30),
        _ => (size, 1),
    };
    number.trim().parse::<u64>().unwrap_or(0) * multiplier
}

fn flag_description(flag: &str) -> &'static str {
    match flag {
        "fpu" => "mathematical co-processor",
        "tsc" => "time stamp counter",
        "pae" => "4GB+ memory addressing (Physical Address Extension)",
        "cmov" => "conditional move instruction",
        "mmx" => "multimedia extensions (MMX)",
        "sse" => "streaming SIMD extensions (SSE)",
        "sse2" => "streaming SIMD extensions (SSE2)",
        "pni" => "streaming SIMD extensions (SSE3)",
        "ssse3" => "supplemental SSE3",
        "sse4_1" => "SSE 4.1",
        "sse4_2" => "SSE 4.2",
        "sse4a" => "SSE 4a",
        "ht" => "simultaneous multithreading",
        "syscall" => "fast system calls",
        "nx" => "no-execute bit (NX)",
        "lm" => "64bits extensions (x86-64)",
        "aes" => "hardware AES encryption (AES-NI)",
        "avx" => "advanced vector extensions (AVX)",
        "avx2" => "advanced vector extensions 2 (AVX2)",
        "avx512f" => "AVX-512 foundation",
        "avx512_bf16" => "AVX-512 BFloat16",
        "avx_vnni" => "AVX vector neural network instructions",
        "fma" => "fused multiply-add (FMA3)",
        "f16c" => "half-precision conversion",
        "sha_ni" => "SHA extensions",
        "rdrand" => "hardware random number generator",
        "rdseed" => "hardware random seed generator",
        "svm" => "AMD-V virtualization",
        "vmx" => "Intel VT-x virtualization",
        "hypervisor" => "running under a hypervisor",
        "cpb" => "core performance boost",
        "constant_tsc" => "constant-rate time stamp counter",
        "popcnt" => "population count",
        "bmi1" | "bmi2" => "bit manipulation instructions",
        "smep" => "supervisor mode execution protection",
        "smap" => "supervisor mode access prevention",
        "sme" => "secure memory encryption",
        "sev" => "secure encrypted virtualization",
        "ibrs" | "ibpb" | "stibp" | "ssbd" => "speculative execution mitigation",
        "neon" | "asimd" => "advanced SIMD (NEON)",
        "fp" => "floating point",
        "pmull" | "sha1" | "sha2" | "sha512" | "sha3" => "hardware cryptography",
        "crc32" => "hardware CRC32",
        "atomics" => "large system extensions atomics",
        "sve" | "sve2" => "scalable vector extension",
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cpu_lists() {
        assert_eq!(cpu_list("0-3,8,10-11"), [0, 1, 2, 3, 8, 10, 11]);
        assert!(cpu_list("").is_empty());
    }

    #[test]
    fn parses_cache_sizes() {
        assert_eq!(parse_size("48K"), 48 * 1024);
        assert_eq!(parse_size("32M"), 32 << 20);
        assert_eq!(parse_size("512"), 512);
    }

    #[test]
    fn names_arm_cores() {
        assert_eq!(arm_part("0x41", "0xd0b"), "Cortex-A76");
        assert_eq!(arm_part("0x99", "0x1"), "0x99 0x1");
    }

    #[test]
    fn reads_vulnerability_status() {
        let dir = crate::testing::TempDir::new();
        dir.files("vulnerabilities", &[("spectre_v1", "Mitigation: usercopy barriers\n"), ("meltdown", "Not affected\n")]);
        let found = vulnerabilities(&dir.join("vulnerabilities"));
        assert_eq!(found, [("meltdown".into(), "Not affected".into()), ("spectre_v1".into(), "Mitigation: usercopy barriers".into())]);
        assert!(vulnerabilities(&dir.join("missing")).is_empty());
    }

    #[test]
    fn scans_this_machine() {
        let scan = scan();
        assert!(!scan.nodes.is_empty());
        assert!(scan.logical >= 1);
    }
}

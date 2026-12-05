use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use super::page::Page;
use crate::format;
use crate::i18n;
use crate::live::Live;
use crate::model::Node;

pub fn summary(root: &Node, live: &Live) -> String {
    let nodes = root.flatten();
    let mut out = format!(
        "{}\n{}: {}\n{}: {}\n{}: {}\n",
        live.hostname,
        i18n::text("summary-os"),
        live.os,
        i18n::text("summary-kernel"),
        live.kernel,
        i18n::text("summary-arch"),
        live.arch
    );
    for page in Page::ALL.into_iter().filter(|p| !matches!(p, Page::Overview | Page::Devices)) {
        let items: Vec<&&Node> = nodes.iter().filter(|n| page.includes(n)).collect();
        if items.is_empty() {
            continue;
        }
        out.push_str(&format!("\n[{}]\n", i18n::text(page.id())));
        for node in items {
            out.push_str("- ");
            out.push_str(&node.product.clone().unwrap_or_else(|| i18n::description(node.title())));
            if let Some(vendor) = &node.vendor {
                out.push_str(&format!(" ({vendor})"));
            }
            if let Some(size) = node.size {
                out.push_str(&format!(" · {}", format::with_units(size, node.units)));
            }
            out.push('\n');
        }
    }
    out
}

pub fn write_json(root: &Node, hostname: &str) -> io::Result<PathBuf> {
    let dir = download_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
    write_json_to(&dir, root, hostname)
}

fn write_json_to(dir: &Path, root: &Node, hostname: &str) -> io::Result<PathBuf> {
    let json = serde_json::to_string_pretty(&root.to_json()).map_err(io::Error::other)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("hardware-specs-os-{hostname}-{stamp}.json"));
    fs::write(&path, json)?;
    Ok(path)
}

pub(super) fn download_dir() -> Option<PathBuf> {
    let home = crate::platform::home()?;
    let config = crate::platform::config_base().unwrap_or_else(|| home.join(".config"));
    Some(download_dir_in(&home, &config))
}

fn download_dir_in(home: &Path, config: &Path) -> PathBuf {
    let configured = fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|text| {
        let line = text.lines().find(|l| l.starts_with("XDG_DOWNLOAD_DIR="))?;
        let value = line.split_once('=')?.1.trim_matches('"');
        Some(PathBuf::from(value.replace("$HOME", &home.to_string_lossy())))
    });
    configured.filter(|p| p.is_dir()).or_else(|| Some(home.join("Downloads")).filter(|p| p.is_dir())).unwrap_or_else(|| home.to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Class, Units};
    use crate::testing::{TempDir, language_lock};

    fn machine() -> Node {
        let mut root = Node::new(Class::System, "computer");
        let mut cpu = Node::new(Class::Processor, "cpu");
        cpu.product = Some("AMD Ryzen 5 9600X".into());
        cpu.vendor = Some("Advanced Micro Devices [AMD]".into());
        cpu.size = Some(5.44e9);
        cpu.units = Units::Hertz;
        let mut memory = Node::new(Class::Memory, "memory");
        memory.description = Some("System memory".into());
        memory.size = Some((32u64 << 30) as f64);
        memory.units = Units::Bytes;
        root.children = vec![cpu, memory];
        root.number(0);
        root
    }

    #[test]
    fn summarizes_components_in_the_current_language() {
        let _guard = language_lock();
        i18n::install("en-US");
        let mut live = Live::default();
        live.hostname = "workstation".into();
        live.os = "Fedora Linux 45".into();
        live.kernel = "7.3.6".into();
        live.arch = "x86_64".into();
        let text = summary(&machine(), &live);
        assert!(text.starts_with("workstation\nOperating system: Fedora Linux 45\nKernel: 7.3.6\nArchitecture: x86_64\n"));
        assert!(text.contains("\n[Processor]\n- AMD Ryzen 5 9600X (Advanced Micro Devices [AMD]) · 5.44 GHz\n"));
        assert!(text.contains("\n[Memory]\n- System memory · 32.0 GiB\n"));
        assert!(!text.contains("[Storage]"));

        i18n::install("es-ES");
        let spanish = summary(&machine(), &live);
        assert!(spanish.contains("Sistema operativo: Fedora Linux 45"));
        assert!(spanish.contains("- Memoria del sistema · 32.0 GiB"));
        i18n::install("en-US");
    }

    #[test]
    fn finds_the_download_directory() {
        let dir = TempDir::new();
        let home = dir.dir("home");
        let config = dir.dir("config");
        assert_eq!(download_dir_in(&home, &config), home);

        dir.file("config/user-dirs.dirs", "XDG_DESKTOP_DIR=\"$HOME/Escritorio\"\nXDG_DOWNLOAD_DIR=\"$HOME/Descargas\"\n");
        assert_eq!(download_dir_in(&home, &config), home);
        let downloads = dir.dir("home/Descargas");
        assert_eq!(download_dir_in(&home, &config), downloads);
        let other = dir.dir("other");
        assert_eq!(download_dir_in(&other, &dir.join("none")), other);
        let standard = dir.dir("other/Downloads");
        assert_eq!(download_dir_in(&other, &dir.join("none")), standard);
    }

    #[test]
    fn writes_the_tree_as_json() {
        let dir = TempDir::new();
        let path = write_json_to(&dir.join("exports"), &machine(), "workstation").expect("export");
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        assert!(name.starts_with("hardware-specs-os-workstation-") && name.ends_with(".json"));
        let json: serde_json::Value = serde_json::from_str(&fs::read_to_string(&path).expect("read export")).expect("valid JSON");
        assert_eq!(json["class"], "system");
        assert_eq!(json["children"][0]["product"], "AMD Ryzen 5 9600X");
    }
}

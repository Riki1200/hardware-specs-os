use std::fs;
use std::io;
use std::path::PathBuf;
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
    let json = serde_json::to_string_pretty(&root.to_json()).map_err(io::Error::other)?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let dir = download_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
    fs::create_dir_all(&dir)?;
    let path = dir.join(format!("hardware-specs-os-{hostname}-{stamp}.json"));
    fs::write(&path, json)?;
    Ok(path)
}

fn download_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let config = std::env::var_os("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    let configured = fs::read_to_string(config.join("user-dirs.dirs")).ok().and_then(|text| {
        let line = text.lines().find(|l| l.starts_with("XDG_DOWNLOAD_DIR="))?;
        let value = line.split_once('=')?.1.trim_matches('"');
        Some(PathBuf::from(value.replace("$HOME", &home.to_string_lossy())))
    });
    configured.filter(|p| p.is_dir()).or(Some(home))
}

use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use super::categories::{Category, group_by};
use super::export::download_dir;
use super::sections::listed;
use crate::format;
use crate::i18n;
use crate::live::Live;
use crate::model::Node;

const STYLE: &str = "\
body{font-family:system-ui,-apple-system,'Segoe UI',sans-serif;margin:0;background:#f4f4f5;color:#18181b}\
main{max-width:980px;margin:0 auto;padding:40px 28px}\
header{background:linear-gradient(135deg,#7c3aed,#4f46e5);color:#fff;border-radius:16px;padding:28px 32px;margin-bottom:28px}\
header h1{margin:0 0 6px;font-size:28px}header p{margin:2px 0;opacity:.9}\
h2{display:flex;align-items:center;gap:10px;font-size:20px;margin:32px 0 12px}\
h2 .swatch{width:12px;height:12px;border-radius:4px;display:inline-block}\
h2 .count{font-size:13px;font-weight:500;color:#71717a}\
.facts{display:grid;grid-template-columns:repeat(auto-fit,minmax(200px,1fr));gap:12px}\
.fact{background:#fff;border:1px solid #e4e4e7;border-radius:12px;padding:14px 16px}\
.fact span{display:block;font-size:12px;color:#71717a}.fact b{font-size:15px}\
.device{background:#fff;border:1px solid #e4e4e7;border-radius:12px;padding:16px 18px;margin-bottom:12px;break-inside:avoid}\
.device h3{margin:0;font-size:15px}.device .sub{color:#71717a;font-size:13px;margin:2px 0 10px}\
table{width:100%;border-collapse:collapse;font-size:13px}td{padding:5px 0;border-top:1px solid #f4f4f5;vertical-align:top}\
td:first-child{color:#71717a;width:38%}footer{color:#a1a1aa;font-size:12px;margin-top:36px;text-align:center}\
@media print{body{background:#fff}header{print-color-adjust:exact;-webkit-print-color-adjust:exact}}";

pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

fn hex(color: cpui::Color) -> String {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", channel(color.r), channel(color.g), channel(color.b))
}

pub fn html(root: &Node, live: &Live, generated: &str) -> String {
    let mut out = String::new();
    let title = format!("{} · {}", i18n::text("report-title"), live.hostname);
    let model = [root.vendor.as_deref(), root.product.as_deref()].into_iter().flatten().collect::<Vec<_>>().join(" ");
    let _ = write!(
        out,
        "<!DOCTYPE html><html lang=\"{}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
         <title>{}</title><style>{STYLE}</style></head><body><main><header><h1>{}</h1>",
        escape(&i18n::current_language()),
        escape(&title),
        escape(if model.is_empty() { &live.hostname } else { &model }),
    );
    let _ =
        write!(out, "<p>{} · {}{} · {}</p>", escape(&live.os), crate::platform::KERNEL_PREFIX, escape(&live.kernel), escape(&live.arch));
    let _ = write!(out, "<p>{}</p></header>", escape(&format!("{} {generated}", i18n::text("report-generated"))));

    let nodes: Vec<&Node> = root.flatten().into_iter().filter(|n| listed(n, false) && !n.is_evdev()).collect();
    let cpu = nodes.iter().find(|n| n.class == crate::model::Class::Processor).map(|n| n.title().to_string());
    let facts = [
        (i18n::text("page-processor"), cpu.unwrap_or_else(|| "—".into())),
        (i18n::text("page-memory"), format::bytes(live.memory_total)),
        (i18n::text("report-devices"), nodes.len().to_string()),
        (i18n::text("summary-os"), live.os.clone()),
    ];
    out.push_str("<section class=\"facts\">");
    for (label, value) in facts {
        let _ = write!(out, "<div class=\"fact\"><span>{}</span><b>{}</b></div>", escape(&label), escape(&value));
    }
    out.push_str("</section>");

    for (category, members) in group_by(nodes.iter().copied(), Category::of) {
        let _ = write!(
            out,
            "<h2><span class=\"swatch\" style=\"background:{}\"></span>{}<span class=\"count\">{}</span></h2>",
            hex(category.color()),
            escape(&i18n::text(category.id())),
            members.len()
        );
        for node in members {
            device(&mut out, node);
        }
    }
    let _ = write!(
        out,
        "<footer>{} {} {}</footer></main></body></html>",
        escape(env!("CARGO_PKG_NAME")),
        escape(env!("CARGO_PKG_VERSION")),
        escape(generated)
    );
    out
}

fn device(out: &mut String, node: &Node) {
    let title =
        node.product.clone().unwrap_or_else(|| node.description.as_deref().map(i18n::description).unwrap_or_else(|| node.id.clone()));
    let mut subtitle = vec![i18n::class_name(node.class)];
    subtitle.extend(node.vendor.clone());
    let _ =
        write!(out, "<div class=\"device\"><h3>{}</h3><div class=\"sub\">{}</div><table>", escape(&title), escape(&subtitle.join(" · ")));
    let mut rows: Vec<(String, String)> = Vec::new();
    if node.product.is_some()
        && let Some(description) = &node.description
    {
        rows.push((i18n::text("field-description"), i18n::description(description)));
    }
    if let Some(size) = node.size {
        rows.push((i18n::text("stat-size"), format::with_units(size, node.units)));
    }
    if let Some(capacity) = node.capacity {
        rows.push((i18n::text("stat-capacity"), format::with_units(capacity, node.units)));
    }
    if let Some(version) = &node.version {
        rows.push((i18n::text("field-version"), version.clone()));
    }
    if let Some(bus) = &node.businfo {
        rows.push((i18n::text("field-bus"), bus.clone()));
    }
    if !node.logicalname.is_empty() {
        rows.push((i18n::text("field-logical-name"), node.logicalname.join(", ")));
    }
    rows.extend(node.config.iter().map(|(k, v)| (i18n::config_label(k), i18n::value(v))));
    for (label, value) in rows {
        let _ = write!(out, "<tr><td>{}</td><td>{}</td></tr>", escape(&label), escape(&value));
    }
    out.push_str("</table></div>");
}

pub fn write_report(root: &Node, live: &Live) -> io::Result<PathBuf> {
    let dir = download_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home directory"))?;
    write_report_to(&dir, root, live)
}

fn write_report_to(dir: &Path, root: &Node, live: &Live) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let generated = format::now();
    let stamp = generated.replace([' ', ':'], "-");
    let path = dir.join(format!("hardware-report-{}-{stamp}.html", live.hostname));
    fs::write(&path, html(root, live, &generated))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Class;
    use crate::testing::{TempDir, language_lock};

    fn machine() -> Node {
        let mut root = Node::new(Class::System, "computer");
        root.vendor = Some("ACME".into());
        root.product = Some("Box <Pro>".into());
        let mut cpu = Node::new(Class::Processor, "cpu");
        cpu.product = Some("Ryzen 5 & friends".into());
        cpu.set("cores", "6");
        let mut gpu = Node::new(Class::Display, "display");
        gpu.product = Some("Radeon".into());
        gpu.businfo = Some("pci@0000:03:00.0".into());
        root.children = vec![cpu, gpu];
        root.number(0);
        root
    }

    #[test]
    fn escapes_markup() {
        assert_eq!(escape("<a href=\"x\">Tom & 'Jerry'</a>"), "&lt;a href=&quot;x&quot;&gt;Tom &amp; &#39;Jerry&#39;&lt;/a&gt;");
    }

    #[test]
    fn builds_a_report_grouped_by_category() {
        let _guard = language_lock();
        i18n::install(i18n::DEFAULT_LANGUAGE);
        let mut live = Live::default();
        live.hostname = "box".into();
        live.os = "Fedora".into();
        live.kernel = "6.1".into();
        live.arch = "x86_64".into();
        let page = html(&machine(), &live, "2026-12-05 10:00");
        assert!(page.starts_with("<!DOCTYPE html>"));
        assert!(page.contains("ACME Box &lt;Pro&gt;"));
        assert!(page.contains("Ryzen 5 &amp; friends"));
        assert!(page.contains(&i18n::text("cat-compute")));
        assert!(page.contains(&i18n::text("cat-graphics")));
        assert!(page.contains("pci@0000:03:00.0"));
        assert!(page.find(&i18n::text("cat-compute")) < page.find(&i18n::text("cat-graphics")));
        assert!(page.ends_with("</html>"));

        let dir = TempDir::new();
        let path = write_report_to(&dir.join("out"), &machine(), &live).expect("written");
        assert!(path.file_name().expect("name").to_string_lossy().starts_with("hardware-report-box-"));
        assert!(fs::read_to_string(path).expect("readable").contains("Radeon"));
    }
}

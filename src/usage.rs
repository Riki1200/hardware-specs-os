use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use serde_json::{Value, json};

pub const SUPPORTED: bool = cfg!(target_os = "linux");
const ITEMS_PER_KIND: usize = 40;
const MAX_THREADS: usize = 8;
const FILE_NAME: &str = "storage-usage.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Apps,
    Games,
    Development,
    Documents,
    Downloads,
    Desktop,
    Pictures,
    Videos,
    Music,
    Caches,
    Trash,
    Personal,
    System,
    Unmeasured,
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::Apps,
        Kind::Games,
        Kind::Development,
        Kind::Documents,
        Kind::Downloads,
        Kind::Desktop,
        Kind::Pictures,
        Kind::Videos,
        Kind::Music,
        Kind::Caches,
        Kind::Trash,
        Kind::Personal,
        Kind::System,
        Kind::Unmeasured,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Kind::Apps => "usage-apps",
            Kind::Games => "usage-games",
            Kind::Development => "usage-development",
            Kind::Documents => "usage-documents",
            Kind::Downloads => "usage-downloads",
            Kind::Desktop => "usage-desktop",
            Kind::Pictures => "usage-pictures",
            Kind::Videos => "usage-videos",
            Kind::Music => "usage-music",
            Kind::Caches => "usage-caches",
            Kind::Trash => "usage-trash",
            Kind::Personal => "usage-personal",
            Kind::System => "usage-system",
            Kind::Unmeasured => "usage-unmeasured",
        }
    }

    fn parse(id: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.id() == id)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub kind: Kind,
    pub name: String,
    pub path: PathBuf,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub mount: String,
    pub size: u64,
    pub used: u64,
    pub compressed: bool,
    pub files: u64,
    pub unreadable: u64,
    pub seconds: f32,
    pub date: String,
    pub items: Vec<Item>,
}

impl Report {
    pub fn measured(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }

    pub fn total(&self) -> u64 {
        self.used.max(self.measured())
    }

    pub fn totals(&self) -> Vec<(Kind, u64)> {
        let mut sums: HashMap<Kind, u64> = HashMap::new();
        for item in &self.items {
            *sums.entry(item.kind).or_default() += item.bytes;
        }
        sums.insert(Kind::Unmeasured, self.used.saturating_sub(self.measured()));
        let mut totals: Vec<(Kind, u64)> = sums.into_iter().filter(|(_, bytes)| *bytes > 0).collect();
        totals.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        totals
    }

    pub fn top(&self, kind: Option<Kind>) -> Vec<&Item> {
        let mut items: Vec<&Item> = self.items.iter().filter(|i| kind.is_none_or(|k| i.kind == k)).collect();
        items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        items
    }

    fn to_json(&self) -> Value {
        let items: Vec<Value> = self
            .items
            .iter()
            .map(|i| json!({ "kind": i.kind.id(), "name": i.name, "path": i.path.to_string_lossy(), "bytes": i.bytes }))
            .collect();
        json!({
            "mount": self.mount,
            "size": self.size,
            "used": self.used,
            "compressed": self.compressed,
            "files": self.files,
            "unreadable": self.unreadable,
            "seconds": self.seconds,
            "date": self.date,
            "items": items,
        })
    }

    fn from_json(value: &Value) -> Option<Report> {
        let text = |key: &str| value.get(key)?.as_str().map(str::to_string);
        let number = |key: &str| value.get(key)?.as_u64();
        let items = value
            .get("items")?
            .as_array()?
            .iter()
            .filter_map(|item| {
                Some(Item {
                    kind: Kind::parse(item.get("kind")?.as_str()?)?,
                    name: item.get("name")?.as_str()?.to_string(),
                    path: PathBuf::from(item.get("path")?.as_str()?),
                    bytes: item.get("bytes")?.as_u64()?,
                })
            })
            .collect();
        Some(Report {
            mount: text("mount")?,
            size: number("size")?,
            used: number("used")?,
            compressed: value.get("compressed")?.as_bool()?,
            files: number("files")?,
            unreadable: number("unreadable")?,
            seconds: value.get("seconds")?.as_f64()? as f32,
            date: text("date")?,
            items,
        })
    }
}

#[derive(Default)]
pub struct Progress {
    pub files: AtomicU64,
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub kind: Kind,
    pub name: String,
    pub split: bool,
    pub full_names: bool,
    pub names: HashMap<String, String>,
}

impl Rule {
    fn whole(kind: Kind, name: &str) -> Rule {
        Rule { kind, name: name.to_string(), split: false, full_names: false, names: HashMap::new() }
    }

    fn split(kind: Kind, name: &str) -> Rule {
        Rule { split: true, ..Rule::whole(kind, name) }
    }

    fn named(kind: Kind, name: &str, names: HashMap<String, String>) -> Rule {
        Rule { names, ..Rule::split(kind, name) }
    }
}

#[derive(Debug, Default)]
pub struct Plan {
    pub mount: String,
    pub roots: Vec<PathBuf>,
    pub rules: HashMap<PathBuf, Rule>,
    pub skip: HashSet<PathBuf>,
    pub allocated: bool,
    pub compressed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub source: String,
    pub root: String,
    pub path: PathBuf,
    pub options: String,
}

pub fn parse_mountinfo(text: &str) -> Vec<Mount> {
    text.lines()
        .filter_map(|line| {
            let (left, right) = line.split_once(" - ")?;
            let left: Vec<&str> = left.split_whitespace().collect();
            let right: Vec<&str> = right.split_whitespace().collect();
            let unescape = |s: &str| s.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\");
            Some(Mount {
                root: unescape(left.get(3)?),
                path: PathBuf::from(unescape(left.get(4)?)),
                source: right.get(1)?.to_string(),
                options: right.get(2).copied().unwrap_or_default().to_string(),
            })
        })
        .collect()
}

fn is_snapshot(mount: &Mount) -> bool {
    let text = format!("{} {}", mount.root, mount.path.display()).to_lowercase();
    text.contains("snapshot") || text.contains("timeshift")
}

pub fn volume_of(mounts: &[Mount], target: &Path) -> Option<(Mount, Vec<PathBuf>)> {
    let home = mounts.iter().filter(|m| target.starts_with(&m.path)).max_by_key(|m| m.path.as_os_str().len())?;
    if !home.source.starts_with("/dev/") {
        return None;
    }
    let mut seen = HashSet::new();
    let mut roots: Vec<PathBuf> = mounts
        .iter()
        .filter(|m| m.source == home.source && !is_snapshot(m) && seen.insert(m.root.clone()))
        .map(|m| m.path.clone())
        .collect();
    roots.sort();
    roots.dedup();
    Some((home.clone(), roots))
}

pub fn parse_user_dirs(text: &str, home: &Path) -> Vec<(String, PathBuf)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let (key, value) = line.split_once('=')?;
            let key = key.strip_prefix("XDG_")?.strip_suffix("_DIR")?;
            let value = value.trim().trim_matches('"').replace("$HOME", &home.to_string_lossy());
            let path = PathBuf::from(value);
            (path != home).then(|| (key.to_string(), path))
        })
        .collect()
}

fn vdf_values<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    let quoted = format!("\"{key}\"");
    text.lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix(&quoted)?;
            let value = rest.trim().strip_prefix('"')?.strip_suffix('"')?;
            Some(value)
        })
        .collect()
}

pub fn steam_libraries(text: &str) -> Vec<PathBuf> {
    vdf_values(text, "path").into_iter().map(|p| PathBuf::from(p.replace("\\\\", "\\"))).collect()
}

pub fn steam_game(manifest: &str) -> Option<(String, String)> {
    let name = vdf_values(manifest, "name").first()?.trim().to_string();
    let dir = vdf_values(manifest, "installdir").first()?.to_string();
    Some((dir, name))
}

fn steam_games(library: &Path) -> HashMap<String, String> {
    let Ok(entries) = fs::read_dir(library.join("steamapps")) else {
        return HashMap::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".acf"))
        .filter_map(|e| steam_game(&fs::read_to_string(e.path()).ok()?))
        .collect()
}

pub fn desktop_name(text: &str) -> Option<String> {
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
        } else if in_entry && let Some(name) = line.strip_prefix("Name=") {
            return Some(name.trim().to_string()).filter(|n| !n.is_empty());
        }
    }
    None
}

fn flatpak_names(installations: &[PathBuf]) -> HashMap<String, String> {
    let mut names = HashMap::new();
    for installation in installations {
        let Ok(entries) = fs::read_dir(installation.join("app")) else {
            continue;
        };
        for entry in entries.flatten() {
            let id = entry.file_name().to_string_lossy().to_string();
            let desktop = installation.join("exports/share/applications").join(format!("{id}.desktop"));
            if let Some(name) = fs::read_to_string(desktop).ok().as_deref().and_then(desktop_name) {
                names.insert(id, name);
            }
        }
    }
    names
}

fn canonical(path: PathBuf) -> PathBuf {
    fs::canonicalize(&path).unwrap_or(path)
}

const DEVELOPMENT: &[&str] = &[
    ".cargo",
    ".rustup",
    ".npm",
    ".bun",
    ".deno",
    ".gradle",
    ".m2",
    "go",
    ".nvm",
    ".pyenv",
    ".conda",
    "miniconda3",
    "anaconda3",
    ".android",
    "Android/Sdk",
    ".local/share/JetBrains",
    ".vscode",
    ".dotnet",
    ".nuget",
];

pub fn rules_for(home: &Path, user_dirs: &[(String, PathBuf)], steam: &[(PathBuf, HashMap<String, String>)]) -> Plan {
    let mut plan = Plan::default();
    let rules = &mut plan.rules;
    rules.insert(PathBuf::from("/"), Rule { full_names: true, ..Rule::split(Kind::System, "/") });
    rules.insert(home.to_path_buf(), Rule::split(Kind::Personal, "~"));
    for (key, path) in user_dirs {
        let kind = match key.as_str() {
            "DOCUMENTS" => Kind::Documents,
            "DOWNLOAD" => Kind::Downloads,
            "DESKTOP" => Kind::Desktop,
            "PICTURES" => Kind::Pictures,
            "VIDEOS" => Kind::Videos,
            "MUSIC" => Kind::Music,
            _ => continue,
        };
        rules.insert(path.clone(), Rule::split(kind, &path.file_name().unwrap_or_default().to_string_lossy()));
    }
    rules.insert(home.join(".cache"), Rule::split(Kind::Caches, ".cache"));
    rules.insert(home.join(".local/share/Trash"), Rule::whole(Kind::Trash, "Trash"));
    let installations = [PathBuf::from("/var/lib/flatpak"), home.join(".local/share/flatpak")];
    let flatpak = flatpak_names(&installations);
    for installation in &installations {
        rules.insert(installation.clone(), Rule::whole(Kind::Apps, "Flatpak"));
        rules.insert(installation.join("app"), Rule::named(Kind::Apps, "Flatpak", flatpak.clone()));
        plan.skip.insert(installation.join("repo"));
    }
    rules.insert(home.join(".var/app"), Rule::named(Kind::Apps, "Flatpak", flatpak));
    rules.insert(PathBuf::from("/var/lib/snapd/snaps"), Rule::split(Kind::Apps, "Snap"));
    rules.insert(PathBuf::from("/opt"), Rule::split(Kind::Apps, "/opt"));
    rules.insert(home.join("Applications"), Rule::split(Kind::Apps, "Applications"));
    rules.insert(home.join("Games"), Rule::split(Kind::Games, "Games"));
    rules.insert(home.join("Games/Heroic"), Rule::split(Kind::Games, "Heroic"));
    rules.insert(home.join(".local/share/lutris"), Rule::whole(Kind::Games, "Lutris"));
    for (library, games) in steam {
        rules.insert(library.clone(), Rule::whole(Kind::Games, "Steam"));
        rules.insert(library.join("steamapps/common"), Rule::named(Kind::Games, "Steam", games.clone()));
    }
    for dir in DEVELOPMENT {
        let name = dir.rsplit('/').next().unwrap_or(dir);
        rules.insert(home.join(dir), Rule::whole(Kind::Development, name));
    }
    plan
}

pub fn plan() -> Option<Plan> {
    let home = canonical(crate::platform::home()?);
    let mounts = parse_mountinfo(&fs::read_to_string("/proc/self/mountinfo").ok()?);
    let (volume, roots) = volume_of(&mounts, &home)?;
    let config = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    let mut user_dirs = parse_user_dirs(&fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default(), &home);
    for (key, name) in [
        ("DESKTOP", "Desktop"),
        ("DOCUMENTS", "Documents"),
        ("DOWNLOAD", "Downloads"),
        ("MUSIC", "Music"),
        ("PICTURES", "Pictures"),
        ("VIDEOS", "Videos"),
    ] {
        if !user_dirs.iter().any(|(k, _)| k == key) {
            user_dirs.push((key.to_string(), home.join(name)));
        }
    }
    let user_dirs: Vec<(String, PathBuf)> = user_dirs.into_iter().map(|(k, p)| (k, canonical(p))).collect();
    let mut libraries: Vec<PathBuf> = [home.join(".local/share/Steam"), home.join(".steam/steam")]
        .into_iter()
        .filter_map(|root| fs::read_to_string(root.join("steamapps/libraryfolders.vdf")).ok())
        .flat_map(|text| steam_libraries(&text))
        .map(canonical)
        .collect();
    libraries.sort();
    libraries.dedup();
    let steam: Vec<(PathBuf, HashMap<String, String>)> = libraries.into_iter().map(|l| (l.clone(), steam_games(&l))).collect();
    let mut plan = rules_for(&home, &user_dirs, &steam);
    plan.mount = volume.path.to_string_lossy().to_string();
    plan.compressed = volume.options.contains("compress");
    plan.roots = roots;
    plan.allocated = true;
    Some(plan)
}

struct Slot {
    kind: Kind,
    name: String,
    path: PathBuf,
    bytes: u64,
}

struct Job {
    path: PathBuf,
    dev: u64,
    slot: usize,
    rule: Option<Rule>,
}

struct Shared<'a> {
    plan: &'a Plan,
    progress: &'a Progress,
    queue: Mutex<(Vec<Job>, usize)>,
    ready: Condvar,
    slots: Mutex<Vec<Slot>>,
    linked: Mutex<HashSet<(u64, u64)>>,
    unreadable: AtomicU64,
}

struct Stat {
    dir: bool,
    file: bool,
    bytes: u64,
    dev: u64,
    ino: u64,
    links: u64,
}

#[cfg(unix)]
fn stat(meta: &fs::Metadata, allocated: bool) -> Stat {
    use std::os::unix::fs::MetadataExt;
    Stat {
        dir: meta.is_dir(),
        file: meta.is_file(),
        bytes: if allocated { meta.blocks() * 512 } else { meta.len() },
        dev: meta.dev(),
        ino: meta.ino(),
        links: meta.nlink(),
    }
}

#[cfg(not(unix))]
fn stat(meta: &fs::Metadata, _allocated: bool) -> Stat {
    Stat { dir: meta.is_dir(), file: meta.is_file(), bytes: meta.len(), dev: 0, ino: 0, links: 1 }
}

impl Shared<'_> {
    fn slot(&self, kind: Kind, name: String, path: PathBuf) -> usize {
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.push(Slot { kind, name, path, bytes: 0 });
        slots.len() - 1
    }

    fn child_slot(&self, job: &Job, path: &Path, name: &str) -> (usize, Option<Rule>) {
        if let Some(rule) = self.plan.rules.get(path) {
            return (self.slot(rule.kind, rule.name.clone(), path.to_path_buf()), rule.split.then(|| rule.clone()));
        }
        match &job.rule {
            Some(parent) => {
                let label = if parent.full_names {
                    path.to_string_lossy().to_string()
                } else {
                    parent.names.get(name).map_or(name, String::as_str).trim().to_string()
                };
                (self.slot(parent.kind, label, path.to_path_buf()), None)
            }
            None => (job.slot, None),
        }
    }

    fn push(&self, jobs: Vec<Job>) {
        if jobs.is_empty() {
            return;
        }
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.0.extend(jobs);
        self.ready.notify_all();
    }

    fn next(&self) -> Option<Job> {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.progress.cancel.load(Ordering::Relaxed) {
                queue.0.clear();
                self.ready.notify_all();
                return None;
            }
            if let Some(job) = queue.0.pop() {
                queue.1 += 1;
                return Some(job);
            }
            if queue.1 == 0 {
                return None;
            }
            queue = self.ready.wait(queue).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn done(&self) {
        let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
        queue.1 -= 1;
        if queue.1 == 0 && queue.0.is_empty() {
            self.ready.notify_all();
        }
    }

    fn visit(&self, job: Job) {
        let Ok(entries) = fs::read_dir(&job.path) else {
            self.unreadable.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let mut children = Vec::new();
        let mut own = 0u64;
        let mut extra: Vec<(usize, u64)> = Vec::new();
        let mut files = 0u64;
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let info = stat(&meta, self.plan.allocated);
            let path = entry.path();
            if info.dir {
                if info.dev != job.dev || self.plan.skip.contains(&path) || self.plan.roots.contains(&path) {
                    continue;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                let (slot, rule) = self.child_slot(&job, &path, &name);
                children.push(Job { path, dev: info.dev, slot, rule });
            } else if info.file {
                files += 1;
                if info.links > 1 {
                    let mut linked = self.linked.lock().unwrap_or_else(|e| e.into_inner());
                    if !linked.insert((info.dev, info.ino)) {
                        continue;
                    }
                }
                if job.rule.is_some() {
                    let name = entry.file_name().to_string_lossy().to_string();
                    let (slot, _) = self.child_slot(&job, &path, &name);
                    extra.push((slot, info.bytes));
                } else {
                    own += info.bytes;
                }
            }
        }
        let added = own + extra.iter().map(|(_, b)| b).sum::<u64>();
        {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            slots[job.slot].bytes += own;
            for (slot, bytes) in extra {
                slots[slot].bytes += bytes;
            }
        }
        self.progress.files.fetch_add(files, Ordering::Relaxed);
        self.progress.bytes.fetch_add(added, Ordering::Relaxed);
        self.push(children);
    }
}

fn root_rule(plan: &Plan, root: &Path) -> (Kind, String, Option<Rule>) {
    if let Some(rule) = plan.rules.get(root) {
        return (rule.kind, rule.name.clone(), rule.split.then(|| rule.clone()));
    }
    (Kind::System, root.to_string_lossy().to_string(), None)
}

pub fn walk(plan: &Plan, progress: &Progress) -> Option<(Vec<Item>, u64)> {
    let shared = Shared {
        plan,
        progress,
        queue: Mutex::new((Vec::new(), 0)),
        ready: Condvar::new(),
        slots: Mutex::new(Vec::new()),
        linked: Mutex::new(HashSet::new()),
        unreadable: AtomicU64::new(0),
    };
    let mut jobs = Vec::new();
    for root in &plan.roots {
        let Ok(meta) = fs::symlink_metadata(root) else {
            continue;
        };
        let (kind, name, rule) = root_rule(plan, root);
        let slot = shared.slot(kind, name, root.clone());
        jobs.push(Job { path: root.clone(), dev: stat(&meta, plan.allocated).dev, slot, rule });
    }
    shared.push(jobs);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).min(MAX_THREADS);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(job) = shared.next() {
                    shared.visit(job);
                    shared.done();
                }
            });
        }
    });
    if progress.cancel.load(Ordering::Relaxed) {
        return None;
    }
    let slots = shared.slots.into_inner().unwrap_or_else(|e| e.into_inner());
    Some((merge(slots), shared.unreadable.load(Ordering::Relaxed)))
}

fn merge(slots: Vec<Slot>) -> Vec<Item> {
    let mut merged: HashMap<(Kind, String), Item> = HashMap::new();
    for slot in slots.into_iter().filter(|s| s.bytes > 0) {
        let entry = merged.entry((slot.kind, slot.name.clone())).or_insert_with(|| Item {
            kind: slot.kind,
            name: slot.name,
            path: slot.path.clone(),
            bytes: 0,
        });
        if slot.bytes > entry.bytes {
            entry.path = slot.path;
        }
        entry.bytes += slot.bytes;
    }
    let mut items: Vec<Item> = merged.into_values().collect();
    items.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
    let mut kept: HashMap<Kind, usize> = HashMap::new();
    let mut out = Vec::new();
    let mut rest: HashMap<Kind, (u64, PathBuf)> = HashMap::new();
    for item in items {
        let count = kept.entry(item.kind).or_default();
        if *count < ITEMS_PER_KIND {
            *count += 1;
            out.push(item);
        } else {
            let entry = rest.entry(item.kind).or_insert((0, item.path.parent().map(Path::to_path_buf).unwrap_or_default()));
            entry.0 += item.bytes;
        }
    }
    for (kind, (bytes, path)) in rest {
        out.push(Item { kind, name: "…".to_string(), path, bytes });
    }
    out
}

pub fn analyze(progress: &Progress) -> Option<Report> {
    let plan = plan()?;
    let started = Instant::now();
    let (items, unreadable) = walk(&plan, progress)?;
    let (size, used) = crate::platform::disk_usage(&plan.mount)?;
    Some(Report {
        mount: plan.mount.clone(),
        size: size as u64,
        used: used as u64,
        compressed: plan.compressed,
        files: progress.files.load(Ordering::Relaxed),
        unreadable,
        seconds: started.elapsed().as_secs_f32(),
        date: crate::format::now(),
        items,
    })
}

fn report_path() -> Option<PathBuf> {
    crate::platform::cache_base().map(|dir| dir.join("hardware-specs-os").join(FILE_NAME))
}

pub fn load() -> Option<Report> {
    if !SUPPORTED {
        return None;
    }
    let text = fs::read_to_string(report_path()?).ok()?;
    Report::from_json(&serde_json::from_str(&text).ok()?)
}

pub fn save(report: &Report) -> std::io::Result<()> {
    let path = report_path().ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "no cache directory"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serde_json::to_string(&report.to_json()).map_err(std::io::Error::other)?)
}

pub fn spawn(progress: Arc<Progress>, done: impl FnOnce(Option<Report>) + Send + 'static) {
    std::thread::spawn(move || {
        let report = analyze(&progress);
        if let Some(report) = &report {
            let _ = save(report);
        }
        done(report);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    fn bytes_of(report: &[Item], kind: Kind) -> u64 {
        report.iter().filter(|i| i.kind == kind).map(|i| i.bytes).sum()
    }

    #[test]
    fn finds_the_volume_and_its_subvolumes() {
        let text = "\
22 1 0:30 /root / rw,relatime shared:1 - btrfs /dev/nvme0n1p3 rw,compress=zstd:1,subvol=/root
23 22 0:31 /home /home rw,relatime shared:2 - btrfs /dev/nvme0n1p3 rw,compress=zstd:1,subvol=/home
24 22 0:32 /snapshots /.snapshots rw shared:3 - btrfs /dev/nvme0n1p3 rw,subvol=/snapshots
25 22 0:5 / /proc rw shared:4 - proc proc rw
26 22 259:1 / /boot rw shared:5 - ext4 /dev/nvme0n1p2 rw
27 23 0:33 / /home/me/My\\040Drive rw shared:6 - fuse.rclone remote: rw
";
        let mounts = parse_mountinfo(text);
        assert_eq!(mounts.len(), 6);
        assert_eq!(mounts[5].path, PathBuf::from("/home/me/My Drive"));
        let (volume, roots) = volume_of(&mounts, Path::new("/home/me")).unwrap();
        assert_eq!(volume.path, PathBuf::from("/home"));
        assert!(volume.options.contains("compress"));
        assert_eq!(roots, vec![PathBuf::from("/"), PathBuf::from("/home")]);
        assert!(volume_of(&mounts, Path::new("/home/me/My Drive/x")).is_none());
    }

    #[test]
    fn reads_user_dirs_steam_and_desktop_files() {
        let home = Path::new("/home/me");
        let dirs = parse_user_dirs(
            "# comment\nXDG_DESKTOP_DIR=\"$HOME/Escritorio\"\nXDG_DOWNLOAD_DIR=\"$HOME/Descargas\"\nXDG_PUBLICSHARE_DIR=\"$HOME/\"\n",
            home,
        );
        assert_eq!(dirs, vec![("DESKTOP".to_string(), home.join("Escritorio")), ("DOWNLOAD".to_string(), home.join("Descargas"))]);
        let libraries = "\"libraryfolders\"\n{\n\t\"0\"\n\t{\n\t\t\"path\"\t\t\"/home/me/.local/share/Steam\"\n\t}\n\t\"1\"\n\t{\n\t\t\"path\"\t\t\"/mnt/games\"\n\t}\n}";
        assert_eq!(steam_libraries(libraries), vec![PathBuf::from("/home/me/.local/share/Steam"), PathBuf::from("/mnt/games")]);
        let manifest = "\"AppState\"\n{\n\t\"appid\"\t\t\"1222680\"\n\t\"name\"\t\t\"Need for Speed™ Heat\"\n\t\"installdir\"\t\t\"Need for Speed Heat\"\n}";
        assert_eq!(steam_game(manifest), Some(("Need for Speed Heat".into(), "Need for Speed™ Heat".into())));
        let desktop = "[Desktop Action new]\nName=New window\n[Desktop Entry]\nName=Firefox\nName[es]=Firefox\n";
        assert_eq!(desktop_name(desktop), Some("Firefox".into()));
    }

    #[test]
    fn sorts_files_into_categories_and_items() {
        let dir = TempDir::new();
        let root = canonical(dir.path().to_path_buf());
        let home = root.join("home");
        write(&root.join("usr/lib/libc.so"), 4000);
        write(&home.join("Documents/thesis.pdf"), 3000);
        write(&home.join("Documents/notes/a.txt"), 500);
        write(&home.join("Documents/notes/b.txt"), 500);
        write(&home.join(".cache/mesa/shader"), 700);
        write(&home.join(".cargo/registry/crate"), 900);
        write(&home.join("steam/steamapps/common/Heat/game.bin"), 5000);
        write(&home.join("steam/steamapps/appmanifest_1.acf"), 10);
        write(&home.join("loose.iso"), 2000);
        write(&home.join(".cache/repo/skip.bin"), 1);
        let mut games = HashMap::new();
        games.insert("Heat".to_string(), "Need for Speed Heat".to_string());
        let user_dirs = vec![("DOCUMENTS".to_string(), home.join("Documents"))];
        let mut plan = rules_for(&home, &user_dirs, &[(home.join("steam"), games)]);
        plan.rules.insert(root.clone(), Rule { full_names: true, ..Rule::split(Kind::System, "/") });
        plan.roots = vec![root.clone()];
        plan.skip.insert(home.join(".cache/repo"));
        let progress = Progress::default();
        let (items, unreadable) = walk(&plan, &progress).unwrap();
        assert_eq!(unreadable, 0);
        assert_eq!(progress.files.load(Ordering::Relaxed), 9);
        assert_eq!(bytes_of(&items, Kind::System), 4000);
        assert_eq!(bytes_of(&items, Kind::Documents), 4000);
        assert_eq!(bytes_of(&items, Kind::Caches), 700);
        assert_eq!(bytes_of(&items, Kind::Development), 900);
        assert_eq!(bytes_of(&items, Kind::Games), 5010);
        assert_eq!(bytes_of(&items, Kind::Personal), 2000);
        let names: Vec<(&str, u64)> = items.iter().filter(|i| i.kind == Kind::Documents).map(|i| (i.name.as_str(), i.bytes)).collect();
        assert!(names.contains(&("thesis.pdf", 3000)) && names.contains(&("notes", 1000)));
        assert!(items.iter().any(|i| i.kind == Kind::Games && i.name == "Need for Speed Heat" && i.bytes == 5000));
        assert!(items.iter().any(|i| i.kind == Kind::Personal && i.name == "loose.iso"));
        assert!(items.iter().any(|i| i.kind == Kind::System && i.name.ends_with("/usr")));
    }

    #[test]
    fn stops_when_cancelled() {
        let dir = TempDir::new();
        write(&dir.path().join("a/b"), 10);
        let plan = Plan { roots: vec![dir.path().to_path_buf()], ..Plan::default() };
        let progress = Progress::default();
        progress.cancel.store(true, Ordering::Relaxed);
        assert!(walk(&plan, &progress).is_none());
    }

    #[test]
    fn totals_add_the_unmeasured_rest_and_round_trip() {
        let item = |kind, name: &str, bytes| Item { kind, name: name.into(), path: PathBuf::from("/x"), bytes };
        let report = Report {
            mount: "/".into(),
            size: 1000,
            used: 800,
            compressed: false,
            files: 3,
            unreadable: 1,
            seconds: 1.5,
            date: "2026-12-18 10:00".into(),
            items: vec![item(Kind::Games, "a", 400), item(Kind::Documents, "b", 100), item(Kind::Games, "c", 50)],
        };
        assert_eq!(report.totals(), vec![(Kind::Games, 450), (Kind::Unmeasured, 250), (Kind::Documents, 100)]);
        assert_eq!(report.top(Some(Kind::Games)).iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["a", "c"]);
        assert_eq!(report.total(), 800);
        assert_eq!(Report::from_json(&report.to_json()), Some(report));
    }

    #[test]
    fn keeps_the_largest_items_per_category() {
        let slots = (0..ITEMS_PER_KIND as u64 + 5)
            .map(|i| Slot { kind: Kind::Downloads, name: format!("f{i}"), path: PathBuf::from(format!("/d/f{i}")), bytes: i + 1 })
            .collect();
        let items = merge(slots);
        assert_eq!(items.len(), ITEMS_PER_KIND + 1);
        let rest = items.iter().find(|i| i.name == "…").unwrap();
        assert_eq!(rest.bytes, 1 + 2 + 3 + 4 + 5);
        assert_eq!(rest.path, PathBuf::from("/d"));
    }
}

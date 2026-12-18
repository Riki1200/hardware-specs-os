use std::collections::HashMap;
use std::path::{Path, PathBuf};

use super::{DEVELOPMENT, Kind, Plan, Rule, folder_kind, key};

#[derive(Debug, Default)]
pub struct Layout {
    pub drive: PathBuf,
    pub windows: PathBuf,
    pub program_files: Vec<PathBuf>,
    pub program_data: PathBuf,
    pub profile: PathBuf,
    pub local: PathBuf,
    pub roaming: PathBuf,
    pub folders: Vec<(String, PathBuf)>,
    pub steam: Vec<(PathBuf, HashMap<String, String>)>,
    pub epic: Vec<(String, PathBuf)>,
    pub wsl: Vec<(String, PathBuf)>,
    pub apps: Vec<(String, PathBuf)>,
    pub store: HashMap<String, String>,
}

const CACHES: &[(&str, &str)] = &[
    ("Temp", "Temp"),
    ("D3DSCache", "DirectX shader cache"),
    ("NVIDIA/DXCache", "NVIDIA shader cache"),
    ("NVIDIA/GLCache", "NVIDIA shader cache"),
    ("AMD/DxCache", "AMD shader cache"),
    ("AMD/DxcCache", "AMD shader cache"),
    ("Microsoft/Windows/INetCache", "Internet cache"),
    ("CrashDumps", "Crash dumps"),
    ("pip/cache", "pip"),
];

const DEVELOPMENT_LOCAL: &[(&str, &str)] =
    &[("Android/Sdk", "Android SDK"), ("JetBrains", "JetBrains"), ("npm-cache", "npm"), ("Yarn", "Yarn"), ("pnpm", "pnpm"), ("uv", "uv")];

const DEVELOPMENT_ROAMING: &[(&str, &str)] = &[("npm", "npm"), ("JetBrains", "JetBrains")];

const DEVELOPMENT_PROGRAMS: &[(&str, &str)] = &[
    ("Unity/Hub/Editor", "Unity"),
    ("Microsoft Visual Studio", "Visual Studio"),
    ("Windows Kits", "Windows SDK"),
    ("Android/Android Studio", "Android Studio"),
];

const GAMES_PROGRAMS: &[&str] =
    &["Epic Games", "EA Games", "Origin Games", "Rockstar Games", "GOG Galaxy/Games", "Ubisoft/Ubisoft Game Launcher/games", "Riot Games"];

const GAMES_DRIVE: &[&str] = &["XboxGames", "GOG Games", "Riot Games", "Games", "SteamLibrary"];

fn label(path: &Path) -> String {
    path.file_name().map_or_else(|| path.to_string_lossy().to_string(), |n| n.to_string_lossy().to_string())
}

fn system(name: &str) -> Rule {
    Rule { full_names: true, ..Rule::split(Kind::System, name) }
}

pub fn store_name(dir: &str) -> String {
    dir.split('_').next().unwrap_or(dir).to_string()
}

pub fn epic_game(manifest: &str) -> Option<(String, PathBuf)> {
    let value: serde_json::Value = serde_json::from_str(manifest).ok()?;
    let name = value.get("DisplayName")?.as_str()?.trim().to_string();
    let location = value.get("InstallLocation")?.as_str()?.trim();
    (!name.is_empty() && !location.is_empty()).then(|| (name, PathBuf::from(location)))
}

fn games_roots(layout: &Layout) -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> =
        layout.program_files.iter().flat_map(|dir| GAMES_PROGRAMS.iter().map(move |game| dir.join(game))).collect();
    roots.extend(GAMES_DRIVE.iter().map(|game| layout.drive.join(game)));
    roots.extend(layout.steam.iter().map(|(library, _)| library.clone()));
    roots
}

fn installable(path: &Path, layout: &Layout) -> bool {
    let normal = key(path);
    let deep = path.components().filter(|c| matches!(c, std::path::Component::Normal(_))).count() >= 2;
    let protected = [&layout.drive, &layout.windows, &layout.program_data, &layout.profile, &layout.local, &layout.roaming]
        .into_iter()
        .chain(&layout.program_files)
        .any(|p| key(p).starts_with(&*normal));
    deep && !protected && !normal.starts_with(&*key(&layout.windows))
}

pub fn rules(layout: &Layout) -> Plan {
    let mut plan = Plan::default();
    plan.add(&layout.drive, system(&layout.drive.to_string_lossy()));
    plan.add(&layout.windows, system("Windows"));
    plan.unique.insert(key(&layout.windows.join("WinSxS")).into_owned());
    plan.add(&layout.windows.join("Temp"), Rule::whole(Kind::Caches, "Temp"));
    plan.add(&layout.windows.join("SoftwareDistribution/Download"), Rule::whole(Kind::Caches, "Windows Update"));
    plan.add(&layout.program_data, system("ProgramData"));
    plan.add(&layout.program_data.join("Package Cache"), Rule::whole(Kind::Caches, "Package Cache"));
    plan.add(&layout.drive.join("$Recycle.Bin"), Rule::whole(Kind::Trash, "Recycle Bin"));
    for dir in &layout.program_files {
        plan.add(dir, Rule::split(Kind::Apps, &label(dir)));
        for (path, name) in DEVELOPMENT_PROGRAMS {
            plan.add(&dir.join(path), Rule::whole(Kind::Development, name));
        }
    }
    for root in games_roots(layout) {
        plan.add(&root, Rule::split(Kind::Games, &label(&root)));
    }
    plan.add(&layout.profile, Rule::split(Kind::Personal, &label(&layout.profile)));
    for (folder, path) in &layout.folders {
        if let Some(kind) = folder_kind(folder) {
            plan.add(path, Rule::split(kind, &label(path)));
        }
    }
    for dir in [&layout.local, &layout.roaming] {
        plan.add(dir, Rule::split(Kind::Apps, &label(dir)));
    }
    plan.add(&layout.local.join("Programs"), Rule::split(Kind::Apps, "Programs"));
    plan.add(&layout.local.join("Packages"), Rule::named(Kind::Apps, "Packages", layout.store.clone()));
    for (path, name) in CACHES {
        plan.add(&layout.local.join(path), Rule::whole(Kind::Caches, name));
    }
    for (path, name) in DEVELOPMENT_LOCAL {
        plan.add(&layout.local.join(path), Rule::whole(Kind::Development, name));
    }
    for (path, name) in DEVELOPMENT_ROAMING {
        plan.add(&layout.roaming.join(path), Rule::whole(Kind::Development, name));
    }
    for dir in DEVELOPMENT.iter().filter(|d| !d.contains('/')) {
        plan.add(&layout.profile.join(dir), Rule::whole(Kind::Development, dir));
    }
    for (library, games) in &layout.steam {
        plan.add(library, Rule::whole(Kind::Games, "Steam"));
        plan.add(&library.join("steamapps/common"), Rule::named(Kind::Games, "Steam", games.clone()));
    }
    for (name, path) in &layout.epic {
        plan.add(path, Rule::whole(Kind::Games, name));
    }
    let hyper_v = [
        layout.program_data.join("Microsoft/Windows/Virtual Hard Disks"),
        layout.drive.join("Users/Public/Documents/Hyper-V/Virtual hard disks"),
    ];
    for path in hyper_v {
        plan.add(&path, Rule::split(Kind::Virtual, "Hyper-V"));
    }
    plan.add(&layout.profile.join("VirtualBox VMs"), Rule::split(Kind::Virtual, "VirtualBox"));
    plan.add(&layout.profile.join(".vagrant.d"), Rule::whole(Kind::Virtual, "Vagrant"));
    plan.add(&layout.profile.join(".minikube"), Rule::whole(Kind::Virtual, "minikube"));
    plan.add(&layout.local.join("Docker/wsl"), Rule::whole(Kind::Virtual, "Docker"));
    for (name, path) in &layout.wsl {
        plan.add(path, Rule::whole(Kind::Virtual, &format!("{name} (WSL)")));
    }
    let games = games_roots(layout);
    for (name, path) in &layout.apps {
        if plan.has(path) || !installable(path, layout) {
            continue;
        }
        let normal = key(path);
        let kind = if games.iter().any(|root| normal.starts_with(&*key(root))) { Kind::Games } else { Kind::Apps };
        plan.add(path, Rule::whole(kind, name));
    }
    plan.mount = layout.drive.to_string_lossy().to_string();
    plan.roots = vec![layout.drive.clone()];
    plan
}

#[cfg(windows)]
pub fn plan() -> Option<Plan> {
    use std::fs;

    use crate::platform;
    let env = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    let profile = platform::home()?;
    let drive = match profile.components().next()? {
        std::path::Component::Prefix(prefix) => PathBuf::from(format!("{}\\", prefix.as_os_str().to_string_lossy())),
        _ => return None,
    };
    let mut program_files: Vec<PathBuf> = ["ProgramW6432", "ProgramFiles", "ProgramFiles(x86)"].into_iter().filter_map(env).collect();
    program_files.sort_by_key(|p| key(p).into_owned());
    program_files.dedup_by_key(|p| key(p).into_owned());
    let program_data = env("ProgramData").unwrap_or_else(|| drive.join("ProgramData"));
    let local = env("LOCALAPPDATA").unwrap_or_else(|| profile.join("AppData/Local"));
    let mut libraries = Vec::new();
    if let Some(steam) = platform::steam_path() {
        let text = fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        libraries.extend(super::steam_libraries(&text));
        libraries.push(steam);
    }
    libraries.sort_by_key(|p| key(p).into_owned());
    libraries.dedup_by_key(|p| key(p).into_owned());
    let epic = fs::read_dir(program_data.join("Epic/EpicGamesLauncher/Data/Manifests"))
        .map(|entries| entries.flatten().filter_map(|e| epic_game(&fs::read_to_string(e.path()).ok()?)).collect())
        .unwrap_or_default();
    let store = fs::read_dir(local.join("Packages"))
        .map(|entries| {
            entries.flatten().map(|e| e.file_name().to_string_lossy().to_string()).map(|name| (name.clone(), store_name(&name))).collect()
        })
        .unwrap_or_default();
    let layout = Layout {
        windows: env("SystemRoot").or_else(|| env("windir")).unwrap_or_else(|| drive.join("Windows")),
        roaming: env("APPDATA").unwrap_or_else(|| profile.join("AppData/Roaming")),
        program_files,
        program_data,
        folders: platform::known_folders(),
        steam: libraries.into_iter().map(|l| (l.clone(), super::steam_games(&l))).collect(),
        epic,
        wsl: platform::wsl_distros(),
        apps: platform::installed_apps().into_iter().filter_map(|(name, _, location)| Some((name, location?))).collect(),
        store,
        local,
        profile,
        drive,
    };
    Some(rules(&layout))
}

#[cfg(windows)]
pub fn packages() -> Option<super::Packages> {
    let apps = crate::platform::installed_apps().into_iter().map(|(name, bytes, _)| (name, bytes)).collect();
    super::Packages::summarize("windows", apps)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::testing::TempDir;
    use crate::usage::{Progress, walk};

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    #[test]
    fn reads_epic_manifests_and_store_names() {
        let manifest = r#"{"DisplayName": "Fortnite", "InstallLocation": "C:\\Program Files\\Epic Games\\Fortnite", "AppName": "x"}"#;
        assert_eq!(epic_game(manifest), Some(("Fortnite".into(), PathBuf::from(r"C:\Program Files\Epic Games\Fortnite"))));
        assert_eq!(epic_game(r#"{"DisplayName": "Broken"}"#), None);
        assert_eq!(store_name("Microsoft.WindowsTerminal_8wekyb3d8bbwe"), "Microsoft.WindowsTerminal");
    }

    #[test]
    fn sorts_a_windows_drive() {
        let dir = TempDir::new();
        let drive = dir.path().to_path_buf();
        let windows = drive.join("Windows");
        let profile = drive.join("Users/me");
        let local = profile.join("AppData/Local");
        let program_files = drive.join("Program Files");
        write(&windows.join("System32/kernel32.dll"), 700);
        fs::create_dir_all(windows.join("WinSxS/amd64")).unwrap();
        fs::hard_link(windows.join("System32/kernel32.dll"), windows.join("WinSxS/amd64/kernel32.dll")).unwrap();
        write(&windows.join("WinSxS/amd64/backup.dll"), 300);
        write(&windows.join("Temp/setup.log"), 40);
        write(&drive.join("pagefile.sys"), 5000);
        write(&drive.join("$Recycle.Bin/S-1-5/old.zip"), 90);
        write(&program_files.join("Mozilla Firefox/firefox.exe"), 800);
        write(&program_files.join("Epic Games/Fortnite/game.pak"), 9000);
        write(&program_files.join("Microsoft Visual Studio/devenv.exe"), 1200);
        write(&profile.join("Documents/cv.pdf"), 60);
        write(&profile.join("code/app/node_modules/x.js"), 30);
        write(&local.join("Temp/tmp1"), 20);
        write(&local.join("Packages/Microsoft.WindowsTerminal_8wekyb3d8bbwe/state"), 25);
        write(&local.join("Packages/CanonicalGroupLimited.Ubuntu_79rhkp1/LocalState/ext4.vhdx"), 4000);
        let layout = Layout {
            drive: drive.clone(),
            windows: windows.clone(),
            program_files: vec![program_files.clone()],
            program_data: drive.join("ProgramData"),
            profile: profile.clone(),
            local: local.clone(),
            roaming: profile.join("AppData/Roaming"),
            folders: vec![("DOCUMENTS".into(), profile.join("Documents"))],
            epic: vec![("Fortnite".into(), program_files.join("Epic Games/Fortnite"))],
            wsl: vec![("Ubuntu".into(), local.join("Packages/CanonicalGroupLimited.Ubuntu_79rhkp1/LocalState"))],
            apps: vec![("Firefox".into(), program_files.join("Mozilla Firefox")), ("Everything".into(), program_files.clone())],
            store: [("Microsoft.WindowsTerminal_8wekyb3d8bbwe".to_string(), "Microsoft.WindowsTerminal".to_string())].into(),
            steam: Vec::new(),
        };
        let plan = rules(&layout);
        assert_eq!(plan.roots, vec![drive.clone()]);
        let progress = Progress::default();
        let (items, unreadable) = walk(&plan, &progress).unwrap();
        assert_eq!(unreadable, 0);
        assert_eq!(progress.files.load(Ordering::Relaxed), 14);
        let find = |kind, name: &str| items.iter().find(|i| i.kind == kind && i.name == name).map(|i| i.bytes);
        let system = |path: &Path| find(Kind::System, &path.to_string_lossy());
        assert_eq!(system(&windows.join("System32")), Some(700));
        assert_eq!(system(&windows.join("WinSxS")), Some(300));
        assert_eq!(system(&drive.join("pagefile.sys")), Some(5000));
        assert_eq!(find(Kind::Caches, "Temp"), Some(60));
        assert_eq!(find(Kind::Trash, "Recycle Bin"), Some(90));
        assert_eq!(find(Kind::Apps, "Firefox"), Some(800));
        assert_eq!(find(Kind::Apps, "Everything"), None);
        assert_eq!(find(Kind::Games, "Fortnite"), Some(9000));
        assert_eq!(find(Kind::Development, "Visual Studio"), Some(1200));
        assert_eq!(find(Kind::Development, "app/node_modules"), Some(30));
        assert_eq!(find(Kind::Documents, "cv.pdf"), Some(60));
        assert_eq!(find(Kind::Apps, "Microsoft.WindowsTerminal"), Some(25));
        assert_eq!(find(Kind::Virtual, "Ubuntu (WSL)"), Some(4000));
    }
}

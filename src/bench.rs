use std::fs::{self, File, OpenOptions};
use std::hint::black_box;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const FILE_NAME: &str = "benchmarks.txt";
const CPU_TIME: Duration = Duration::from_millis(1500);
const MEMORY_TIME: Duration = Duration::from_millis(1200);
const MEMORY_BUFFER: usize = 64 << 20;
const DISK_FILE: usize = 256 << 20;
const DISK_CHUNK: usize = 4 << 20;
const KEPT_RUNS: usize = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Test {
    CpuSingle,
    CpuMulti,
    Memory,
    DiskWrite,
    DiskRead,
}

impl Test {
    pub const ALL: [Test; 5] = [Test::CpuSingle, Test::CpuMulti, Test::Memory, Test::DiskWrite, Test::DiskRead];

    pub const fn id(self) -> &'static str {
        match self {
            Test::CpuSingle => "cpu-single",
            Test::CpuMulti => "cpu-multi",
            Test::Memory => "memory",
            Test::DiskWrite => "disk-write",
            Test::DiskRead => "disk-read",
        }
    }

    pub const fn unit(self) -> Unit {
        match self {
            Test::CpuSingle | Test::CpuMulti => Unit::Points,
            Test::Memory | Test::DiskWrite | Test::DiskRead => Unit::BytesPerSecond,
        }
    }

    fn parse(value: &str) -> Option<Test> {
        Test::ALL.into_iter().find(|t| t.id() == value)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Points,
    BytesPerSecond,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub date: String,
    pub scores: Vec<(Test, f64)>,
}

impl Run {
    pub fn score(&self, test: Test) -> Option<f64> {
        self.scores.iter().find(|(t, _)| *t == test).map(|(_, s)| *s)
    }
}

pub enum Event {
    Started(Test),
    Finished(Test, f64),
    Failed(String),
    Done,
}

fn mix(mut x: u64, rounds: u64) -> u64 {
    for _ in 0..rounds {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(23);
    }
    x
}

fn cpu_work(duration: Duration, seed: u64) -> u64 {
    let start = Instant::now();
    let mut rounds = 0u64;
    let mut state = seed | 1;
    while start.elapsed() < duration {
        state = black_box(mix(state, 4096));
        rounds += 1;
    }
    black_box(state);
    rounds
}

fn points(rounds: u64, elapsed: Duration) -> f64 {
    rounds as f64 * 4096.0 / elapsed.as_secs_f64() / 1e6
}

pub fn cpu_single(duration: Duration) -> f64 {
    let start = Instant::now();
    let rounds = cpu_work(duration, 0x1234);
    points(rounds, start.elapsed())
}

pub fn cpu_multi(duration: Duration) -> f64 {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let start = Instant::now();
    let rounds: u64 = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|i| scope.spawn(move || cpu_work(duration, i as u64 + 7))).collect();
        handles.into_iter().map(|h| h.join().unwrap_or(0)).sum()
    });
    points(rounds, start.elapsed())
}

pub fn memory(duration: Duration, size: usize) -> f64 {
    let source: Vec<u8> = (0..size).map(|i| i as u8).collect();
    let mut target = vec![0u8; size];
    target.copy_from_slice(&source);
    let start = Instant::now();
    let mut copied = 0usize;
    while start.elapsed() < duration {
        target.copy_from_slice(black_box(&source));
        black_box(&target);
        copied += size;
    }
    copied as f64 / start.elapsed().as_secs_f64()
}

pub fn disk(dir: &Path, size: usize) -> io::Result<(f64, f64)> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("bench-{}.tmp", std::process::id()));
    let result = disk_at(&path, size);
    let _ = fs::remove_file(&path);
    result
}

fn disk_at(path: &Path, size: usize) -> io::Result<(f64, f64)> {
    let chunk: Vec<u8> = (0..DISK_CHUNK.min(size)).map(|i| (i * 31) as u8).collect();
    let start = Instant::now();
    let mut file = OpenOptions::new().create(true).write(true).truncate(true).open(path)?;
    let mut written = 0;
    while written < size {
        file.write_all(&chunk)?;
        written += chunk.len();
    }
    file.sync_all()?;
    let write = written as f64 / start.elapsed().as_secs_f64();
    drop_cache(&file);
    drop(file);
    let mut file = File::open(path)?;
    drop_cache(&file);
    let mut buffer = vec![0u8; chunk.len()];
    let start = Instant::now();
    let mut read = 0;
    loop {
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        read += n;
    }
    let read_rate = read as f64 / start.elapsed().as_secs_f64();
    Ok((write, read_rate))
}

#[cfg(target_os = "linux")]
fn drop_cache(file: &File) {
    use std::os::fd::AsRawFd;
    unsafe {
        libc::posix_fadvise(file.as_raw_fd(), 0, 0, libc::POSIX_FADV_DONTNEED);
    }
}

#[cfg(not(target_os = "linux"))]
fn drop_cache(_file: &File) {}

pub struct Plan {
    pub cpu: Duration,
    pub memory: Duration,
    pub memory_size: usize,
    pub disk_size: usize,
}

pub const FULL: Plan = Plan { cpu: CPU_TIME, memory: MEMORY_TIME, memory_size: MEMORY_BUFFER, disk_size: DISK_FILE };

pub fn run_all(dir: &Path, plan: &Plan, send: &dyn Fn(Event)) {
    send(Event::Started(Test::CpuSingle));
    send(Event::Finished(Test::CpuSingle, cpu_single(plan.cpu)));
    send(Event::Started(Test::CpuMulti));
    send(Event::Finished(Test::CpuMulti, cpu_multi(plan.cpu)));
    send(Event::Started(Test::Memory));
    send(Event::Finished(Test::Memory, memory(plan.memory, plan.memory_size)));
    send(Event::Started(Test::DiskWrite));
    match disk(dir, plan.disk_size) {
        Ok((write, read)) => {
            send(Event::Finished(Test::DiskWrite, write));
            send(Event::Started(Test::DiskRead));
            send(Event::Finished(Test::DiskRead, read));
        }
        Err(error) => send(Event::Failed(error.to_string())),
    }
    send(Event::Done);
}

pub fn parse(text: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        let (Some(date), Some(test), Some(score)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let (Some(test), Ok(score)) = (Test::parse(test), score.parse::<f64>()) else {
            continue;
        };
        match runs.last_mut() {
            Some(run) if run.date == date => run.scores.push((test, score)),
            _ => runs.push(Run { date: date.to_string(), scores: vec![(test, score)] }),
        }
    }
    runs
}

pub fn serialize(runs: &[Run]) -> String {
    let start = runs.len().saturating_sub(KEPT_RUNS);
    runs[start..]
        .iter()
        .flat_map(|run| run.scores.iter().map(move |(test, score)| format!("{}\t{}\t{score:.3}\n", run.date, test.id())))
        .collect()
}

fn path() -> Option<PathBuf> {
    crate::settings::config_dir().map(|dir| dir.join(FILE_NAME))
}

pub fn load() -> Vec<Run> {
    path().and_then(|p| fs::read_to_string(p).ok()).map(|t| parse(&t)).unwrap_or_default()
}

pub fn save(runs: &[Run]) -> io::Result<()> {
    let path = path().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no configuration directory"))?;
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, serialize(runs))
}

pub fn scratch_dir() -> PathBuf {
    std::env::var_os("XDG_CACHE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir)
        .join(env!("CARGO_PKG_NAME"))
}

pub fn best(runs: &[Run], test: Test) -> Option<f64> {
    runs.iter().filter_map(|r| r.score(test)).reduce(f64::max)
}

pub fn change(current: f64, previous: f64) -> f64 {
    if previous > 0.0 { current / previous - 1.0 } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn measures_cpu_and_memory() {
        let short = Duration::from_millis(40);
        assert!(cpu_single(short) > 0.0);
        assert!(cpu_multi(short) > 0.0);
        assert!(memory(short, 1 << 20) > 0.0);
        assert_ne!(mix(1, 4), mix(2, 4));
    }

    #[test]
    fn measures_a_disk_and_cleans_up() {
        let dir = TempDir::new();
        let (write, read) = disk(dir.path(), 1 << 20).expect("disk benchmark");
        assert!(write > 0.0 && read > 0.0);
        assert_eq!(fs::read_dir(dir.path()).expect("dir").count(), 0);
    }

    #[test]
    fn round_trips_history_and_keeps_the_latest_runs() {
        let runs: Vec<Run> = (0..25)
            .map(|i| Run { date: format!("2026-01-{i:02} 10:00"), scores: vec![(Test::CpuSingle, f64::from(i)), (Test::Memory, 1e9)] })
            .collect();
        let back = parse(&serialize(&runs));
        assert_eq!(back.len(), KEPT_RUNS);
        assert_eq!(back.last(), runs.last());
        assert_eq!(best(&back, Test::CpuSingle), Some(24.0));
        assert_eq!(best(&back, Test::DiskRead), None);
        assert!(parse("garbage\nx\ty\tz\n").is_empty());
        assert!((change(110.0, 100.0) - 0.1).abs() < 1e-9);
        assert_eq!(change(5.0, 0.0), 0.0);
    }

    #[test]
    fn runs_every_test_in_order() {
        let dir = TempDir::new();
        let events = std::sync::Mutex::new(Vec::new());
        let record = |event: Event| {
            let name = match event {
                Event::Started(t) => format!("start {}", t.id()),
                Event::Finished(t, _) => format!("done {}", t.id()),
                Event::Failed(error) => format!("fail {error}"),
                Event::Done => "end".into(),
            };
            events.lock().expect("lock").push(name);
        };
        let plan = Plan { cpu: Duration::from_millis(20), memory: Duration::from_millis(20), memory_size: 1 << 16, disk_size: 1 << 16 };
        run_all(dir.path(), &plan, &record);
        let expected: Vec<String> =
            Test::ALL.iter().flat_map(|t| [format!("start {}", t.id()), format!("done {}", t.id())]).chain(["end".to_string()]).collect();
        assert_eq!(*events.lock().expect("lock"), expected);
        assert_eq!(Test::ALL.iter().filter(|t| t.unit() == Unit::Points).count(), 2);
    }
}

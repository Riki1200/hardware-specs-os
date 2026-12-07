<p align="center">
  <img src="assets/icons/hardware-specs-os.svg" width="128" height="128" alt="Hardware Specs OS icon">
</p>

<h1 align="center">hardware-specs-os</h1>

<p align="center">
  <a href="https://github.com/Riki1200/hardware-specs-os/actions/workflows/ci.yml"><img src="https://github.com/Riki1200/hardware-specs-os/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Riki1200/hardware-specs-os/releases/latest"><img src="https://img.shields.io/github/v/release/Riki1200/hardware-specs-os" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License"></a>
</p>

A native hardware inspector for Linux, with preview builds for Windows and macOS, and a fast,
GPU-accelerated interface built on [CPUI](https://github.com/DEEIX-AI/cpui).

On Linux, hardware-specs-os reads everything straight from the kernel (`/sys`, `/proc`, udev and SMBIOS), so it
needs no helper tools like `lshw`, `lspci`, `dmidecode` or `udevadm`. A full scan of a typical desktop takes
about 300 ms.

## Screenshots

![Overview](docs/screenshots/overview.png)

| Processor | Memory |
| --- | --- |
| ![Processor](docs/screenshots/processor.png) | ![Memory](docs/screenshots/memory.png) |
| **Storage** | **Graphics** |
| ![Storage](docs/screenshots/storage.png) | ![Graphics](docs/screenshots/graphics.png) |
| **All devices** | **Light theme** |
| ![All devices](docs/screenshots/devices.png) | ![Light theme](docs/screenshots/overview-light.png) |
| **Device map** | **Devices by category** |
| ![Device map](docs/screenshots/devices-map.png) | ![Devices by category](docs/screenshots/devices-categories.png) |
| **Sensors** | **Activity** |
| ![Sensors](docs/screenshots/sensors.png) | ![Activity](docs/screenshots/activity.png) |
| **Instruction set extensions** | **Spanish interface** |
| ![Instruction set extensions](docs/screenshots/processor-extensions.png) | ![Spanish interface](docs/screenshots/overview-es.png) |
| **Command palette** | **Alerts and pinned sensors** |
| ![Command palette](docs/screenshots/palette.png) | ![Alerts and pinned sensors](docs/screenshots/alerts.png) |
| **Benchmark** | **Settings** |
| ![Benchmark](docs/screenshots/benchmark.png) | ![Settings](docs/screenshots/settings.png) |
| **Compare with another computer** | **Narrow window** |
| ![Compare with another computer](docs/screenshots/compare.png) | ![Narrow window](docs/screenshots/narrow.png) |

## Features

- **Overview**: machine model, OS, kernel, uptime and load, live gauges for CPU, RAM, temperatures and
  the root disk, donut charts of the hardware by category and by connection (PCIe, USB, Bluetooth, ...),
  active alerts, pinned sensors, and quick links to every component.
- **Alerts**: hot components, worn or failing drives, a worn battery, almost full memory or disks, PCIe
  devices running with fewer lanes than they support, RAM running below its rated speed, and hardware changes.
  New alerts also show as a notification, and the bell in the header lists them all.
- **Processor**: per-thread load and frequency bars (performance and efficiency cores are colored apart on
  hybrid CPUs), usage history and a cache table. An "at a glance" card shows the x86-64 microarchitecture
  level and whether key features such as AVX2, AVX-512, AES-NI and hardware virtualization are present, each
  with a line on what it is for. The processor security panel lists known hardware flaws (Spectre, Meltdown,
  SRSO and others) as mitigated, not affected or vulnerable, as reported by the kernel, and says when a BIOS or
  microcode update is needed. Every CPU flag is sorted by purpose (vector/SIMD, cryptography, security,
  virtualization, power, memory, monitoring), with vector extensions grouped by family in generation order.
- **Memory**: installed, usable and maximum capacity, a visual map of the DIMM slots, the channel layout
  (single or dual channel) and configured versus rated speed, and a chart of how RAM is split between
  applications, cache and free memory.
- **Graphics**: graphics cards and monitors in separate sections, with PCIe link, VRAM, driver, GPU
  temperature and EDID details (size, resolution, refresh rate, manufacture date). AMD cards show live
  GPU load, VRAM in use and core and memory clocks; NVIDIA cards show the same plus temperature and power
  through NVML when the proprietary driver is installed.
- **Storage**: capacity by file system and space in use, drives grouped by type (NVMe, SSD, HDD, removable),
  partition maps, mount points, the controllers behind them and live read and write rates. NVMe and SATA
  drives can show their SMART health (life left, spare, temperature, power-on hours, data written, media
  errors, reallocated sectors) after a one-time authorization.
- **Network**: totals for adapters, connections, IP addresses and live traffic, with adapters grouped into
  Ethernet and wireless.
- **Audio**: sound devices grouped into onboard, HDMI/DisplayPort and USB audio, with their jacks.
- **Peripherals**: charts by type and by connection, an interactive USB map with every bus, hub and device
  and its negotiated speed, and sections for keyboards, mice, game controllers, wireless and Bluetooth,
  batteries, hubs, and buttons and ports.
- **Sensors**: every hwmon temperature, fan, voltage, power and current reading grouped by component, with
  limits and temperature history over the last minute, 5 minutes or 30 minutes, plus laptop and wireless
  device batteries with charge, health, cycles and power draw. Pin any reading to show it on the overview.
- **Activity**: CPU and private memory by application as donut charts and top lists, and per-disk read and
  write activity.
- **System**: motherboard, firmware, Secure Boot and boot mode, and hardware changes: save a reference of
  your devices and see what was added or removed since then. You can also open the JSON export of another
  computer and compare the two side by side.
- **Benchmark**: quick single-thread, multi-thread, memory bandwidth and disk read and write tests, with a
  history of your runs and the change from the previous one.
- **All devices**: the complete hardware tree with search and an option to hide bridges and buses, shown
  as a classic tree, a map, or grouped by category with charts and filters. The map nests every device inside
  the bus or controller it hangs from, as blocks you can click for details and collapse or expand one by one
  or all at once. The USB map on the Peripherals page uses the same blocks.
- Everything can be copied: select any text with the mouse, copy a whole device with the button on its card,
  or right-click a device, a gauge, a memory slot or a chart row to copy it.
- Simple and expert detail levels. Simple, the default, shows short product names and plain-language values
  such as "PCIe 4.0 ×16 · 31.5 GB/s", and every technical field has an ⓘ explaining it. Expert adds bus
  addresses, IDs, IRQs, raw flag lists and every other field.
- A command palette (`Ctrl+K`) to jump to any page or device and run any action, search on every page,
  copy a plain-text summary, export the tree as JSON (`Ctrl+E`), and save a styled HTML report of the
  whole machine from the menu.
- A settings sheet for language, appearance, detail level, refresh rate (real time, balanced or power saver),
  alerts and a compact sidebar. Sampling slows down while the window is in the background.
- A layout that adapts to the window, down to 640 × 480: the sidebar turns into icons below 1100 pixels
  (the toggle still opens it when you need the labels), header buttons collapse to icons, grids drop to
  fewer columns, and the device tree and map stack above their details instead of beside them.
- Light, dark and system appearance, and six languages, all remembered between sessions.

## Windows and macOS

Windows and macOS builds are a preview. The interface is the same, but each system exposes less than Linux:

| | Windows | macOS |
| --- | --- | --- |
| Machine, board, firmware and memory modules | SMBIOS through `GetSystemFirmwareTable`, no admin needed | Model, serial number and memory modules from `system_profiler` |
| Processor | Registry, `cpuid` and `GetLogicalProcessorInformationEx`, including hybrid core types | `sysctl`, including performance and efficiency cores |
| Devices | SetupAPI: graphics, monitors with EDID, network, storage controllers, audio, USB, input, Bluetooth, batteries, printers | `system_profiler`: graphics, monitors, storage, network, audio and USB |
| Disks | Every physical drive with size, bus, SSD or HDD, and its volumes | Drives and volumes from `system_profiler` |
| Live CPU, memory, network and processes | Yes | Yes |
| Disk read and write activity | `IOCTL_DISK_PERFORMANCE` | IOKit block storage statistics |
| Temperatures and fans | ACPI thermal zones (where the firmware exposes them) | Every SMC temperature and fan sensor, on Intel and Apple silicon |
| Drive health | NVMe SMART log, no admin needed | No |
| Battery | Charge and state | Charge and state |
| NVIDIA load, VRAM, temperature and power | Yes, through `nvml.dll` | No |
| Boot mode and Secure Boot | Yes | No |

These builds are compiled and checked in CI but have not been tested on real Windows or Mac hardware yet, so please report anything that looks wrong.

## Requirements

- Linux on x86-64, ARM, RISC-V or POWER. Windows 10 or 11 and recent macOS versions are also supported as a
  preview.
- Rust 1.89 or newer.
- On Linux, `pkexec` (polkit) for the optional SMBIOS and drive health reads.

## Install

Download the archive for your architecture from the
[latest release](https://github.com/Riki1200/hardware-specs-os/releases/latest):
`linux-x86_64` for Intel and AMD PCs, or `linux-arm64` for ARM machines such as a Raspberry Pi 4/5. Then:

```sh
tar xzf hardware-specs-os-*-linux-*.tar.gz
cd hardware-specs-os-*/
./install.sh
```

The binaries need glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 or later).

Debian and Ubuntu users can install the `.deb`, and Fedora and openSUSE users the `.rpm`, from the same
release. For Arch Linux, [`packaging/aur/PKGBUILD`](packaging/aur/PKGBUILD) builds the package from source.

On Windows, run `hardware-specs-os-*-windows-x86_64-setup.exe` (or `windows-arm64` on ARM laptops) to install it
with a Start menu entry (no admin rights needed), or extract the `.zip` and run `hardware-specs-os.exe`.

On macOS, open `hardware-specs-os-*-macos-universal.dmg` and drag **Hardware Specs OS** to Applications. It runs
natively on Apple silicon and Intel. The release build is not notarized, so the first time, right-click the app
and choose **Open**, or allow it in **System Settings → Privacy & Security**.

This installs the binary to `~/.local/bin`, plus the desktop entry and icons, so the app shows up in your
launcher. Set `PREFIX=/usr/local` (with `sudo`) for a system-wide install. To run it without installing,
just start `./hardware-specs-os`.

From source, `packaging/install.sh` does the same after `cargo build --release`.

## Build and run

```sh
cargo run --release
```

The binary ends up at `target/release/hardware-specs-os` and can be copied anywhere: the PCI and USB name
databases are embedded in it.

## Package managers

[`packaging/winget/`](packaging/winget) holds the winget manifests and
[`packaging/homebrew/hardware-specs-os.rb`](packaging/homebrew/hardware-specs-os.rb) a Homebrew cask. After a
release, refresh their versions and checksums with:

```sh
packaging/update-manifests.sh 0.7.1
```

Then submit the winget folder to [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs) (for example
with `wingetcreate submit packaging/winget`) and put the cask in a Homebrew tap. Homebrew expects casks to be
signed and notarized, so publish the disk image built with your Developer ID before updating the cask.

## Signing the macOS app

On a Mac with Xcode command line tools and a Developer ID certificate in your keychain:

```sh
# once: save your notarization credentials in the keychain
xcrun notarytool store-credentials hardware-specs-os \
    --apple-id you@example.com --team-id TEAMID --password app-specific-password

SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)" \
NOTARY_PROFILE=hardware-specs-os \
packaging/macos/build-app.sh
```

This builds a universal binary, wraps it in `Hardware Specs OS.app`, signs it with the hardened runtime,
creates a disk image, notarizes it and staples the ticket. The result is in `target/macos/`. Without
`SIGN_IDENTITY` the app is only signed ad hoc, which is what the release workflow does. Set `BUNDLE_ID` to use
your own bundle identifier.

## Command line

```text
Usage: hardware-specs-os [OPTION]

Options:
  (none)           open the graphical interface
  -j, --json       print the hardware tree as JSON (lshw-compatible schema)
      --dump-smbios
                   write the raw SMBIOS table to stdout (requires root)
      --dump-drive-health
                   write the NVMe and SATA SMART data to stdout (requires root)
  -V, --version    print the version
  -h, --help       print this help
```

`hardware-specs-os --json` uses the same schema as `lshw -json`, so existing scripts that parse that output keep
working.

## How it works

| Area | Source |
| --- | --- |
| Device tree | Walks `/sys/devices` and classifies each node by subsystem: PCI, USB, NVMe, block, network, DRM, sound, Bluetooth, power supply, MMC, PnP, PCMCIA, virtio, Thunderbolt and device tree platforms |
| Names | `pci.ids` and `usb.ids`, from `/usr/share/hwdata` when present, otherwise the embedded copies |
| Processor | `/proc/cpuinfo`, the `cpu*/topology`, `cache` and `cpufreq` directories in sysfs, and `cpu/vulnerabilities` |
| Disks and partitions | sysfs block devices, the udev database in `/run/udev/data` and `/proc/self/mounts` |
| Network | sysfs, `getifaddrs` and the `ETHTOOL_GDRVINFO` ioctl |
| Monitors | EDID blobs from the DRM connectors |
| Firmware and board | `/sys/class/dmi/id`, readable without root |
| Memory modules | The SMBIOS table in `/sys/firmware/dmi/tables/DMI`, which is root-only |
| Live data | `/proc/stat`, `/proc/meminfo`, interface counters in `/sys/class/net`, hwmon sensors and `statvfs` |
| Sensors and batteries | `/sys/class/hwmon` and `/sys/class/power_supply` |
| GPU activity | `gpu_busy_percent`, `mem_info_vram_*` and `pp_dpm_*` under `/sys/class/drm` |
| Disk and process activity | `/proc/diskstats` and `/proc/<pid>/stat` and `statm` |
| NVMe health | The SMART / Health Information log page, read with the `NVME_IOCTL_ADMIN_CMD` ioctl |
| SATA health | SMART READ DATA sent as an ATA PASS-THROUGH (16) command with the `SG_IO` ioctl |
| NVIDIA GPUs | NVML (`libnvidia-ml.so.1`), loaded at run time only when present |
| Core types | `cpu_core` and `cpu_atom` PMU devices, or `cpu_capacity` on ARM |

### Reading SMBIOS

Memory modules, empty slots and some firmware details only exist in the SMBIOS table, which the kernel
exposes to root alone. hardware-specs-os never runs as root by default. Clicking **Read SMBIOS** runs
`pkexec hardware-specs-os --dump-smbios`, which copies the table to stdout and exits. The interface then parses it
as your regular user and keeps it in memory for later rescans.

Drive health works the same way: **Check health** on the Storage page runs
`pkexec hardware-specs-os --dump-drive-health`, which prints the health data of each NVMe and SATA drive and exits.
The old `--dump-nvme-health` name still works.

## Languages

English is the default. Spanish, Brazilian Portuguese, French, German and Simplified Chinese are also
included, and you can switch from the sidebar at any time.

Translations are [Fluent](https://projectfluent.org) files in [`locales/`](locales). To add a
language:

1. Copy `locales/en-US.ftl` to `locales/<tag>.ftl` and translate the values. Keep every message id and
   `{ $variable }` unchanged.
2. Add the file to `translations()` and the language to `LANGUAGES` in [`src/i18n.rs`](src/i18n.rs).
3. Run `cargo test`. The `translations_are_complete_and_valid` test fails if any message is missing or
   uses different variables than the English one.

Device descriptions, property names and values come from the scanner in English and are looked up as
`d-*`, `cfg-*` and `v-*` messages. Anything without a translation is shown as is.

## Settings

Open the settings sheet with the gear button at the bottom of the sidebar. Language, appearance, detail level,
refresh rate, alerts, the compact sidebar, pinned sensors and the device view (tree, map or categories) are saved to
`$XDG_CONFIG_HOME/hardware-specs-os/settings.conf` (`~/.config/hardware-specs-os/settings.conf` by default,
`%APPDATA%\hardware-specs-os` on Windows and `~/Library/Application Support/hardware-specs-os` on macOS). The
hardware reference used to detect changes is saved next to it as `baseline.txt`, and benchmark results as
`benchmarks.txt`. HTML reports go to your Downloads folder.

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Open the command palette |
| `Ctrl+R` | Rescan the hardware |
| `Ctrl+E` | Export the hardware tree as JSON to your Downloads folder |
| `Ctrl+B` | Collapse or expand the sidebar |

## Project layout

```text
src/
  main.rs          entry point
  cli.rs           command-line parsing
  model.rs         hardware tree and JSON export
  format.rs        size, frequency and rate formatting
  live.rs          live CPU, memory, network, disk and sensor sampling
  monitor.rs       sensor, battery, GPU, disk I/O and process readers for Linux
  nvidia.rs        NVML bindings loaded at run time
  bench.rs         CPU, memory and disk benchmarks
  i18n.rs          language list and translation lookup
  settings.rs      persisted preferences
  platform/        operating system layer: Linux, Windows and macOS
  scan/            sysfs, SMBIOS, EDID, CPU, network and NVMe and SATA health readers
  app/             interface: pages, cards, widgets, alerts, palette, sidebar and theme
locales/           Fluent translations
data/              embedded pci.ids and usb.ids
assets/icons/      application icon in every size and variant, plus .ico and .icns
packaging/         desktop entry, install script, AUR, winget and Homebrew packages, Windows installer and macOS app bundle
docs/screenshots/  images used in this README
.github/workflows/ CI and release builds
```

## Releases

Pushing a tag such as `v0.7.1` runs the release workflow. It builds Linux archives, `.deb` and `.rpm` packages
for x86-64 and ARM, Windows installers and `.zip` files for x86-64 and ARM, and a universal macOS disk image, and publishes them with
SHA-256 checksums as a GitHub release:

```sh
git tag v0.7.1
git push origin v0.7.1
```

## Development

```sh
cargo fmt
cargo clippy --all-targets
cargo test
```

To refresh the README screenshots, render them from the real hardware into a folder and copy the ones you want into
`docs/screenshots/`. The test samples live data for about 16 seconds first so the charts are filled in:

```sh
mkdir -p target/screens
SCREENSHOT_DIR=$PWD/target/screens cargo test capture_screenshots -- --ignored
```

It writes PPM images; convert them with any image tool, for example `ffmpeg -i overview.ppm overview.png`.

## License

Apache-2.0. See [LICENSE](LICENSE). The embedded ID databases are used under the BSD-3-Clause license.
See [data/README.md](data/README.md).

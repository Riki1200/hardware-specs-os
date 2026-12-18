<p align="center">
  <img src="assets/icons/hardware-specs-os.svg" width="128" height="128" alt="Hardware Specs OS icon">
</p>

<h1 align="center">hardware-specs-os</h1>

<p align="center">
  <a href="https://github.com/Riki1200/hardware-specs-os/actions/workflows/ci.yml"><img src="https://github.com/Riki1200/hardware-specs-os/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/Riki1200/hardware-specs-os/releases/latest"><img src="https://img.shields.io/github/v/release/Riki1200/hardware-specs-os" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License"></a>
</p>

A native hardware inspector for Linux, Windows and macOS. Its interface is built on
[CPUI](https://github.com/DEEIX-AI/cpui) and renders on the CPU, so it is light on memory and needs no GPU
drivers: it also runs in virtual machines, over remote desktops and on machines with a broken graphics stack.

On Linux it reads everything straight from the kernel (`/sys`, `/proc`, udev and SMBIOS), with no helper tools
like `lshw`, `lspci` or `dmidecode`. A full scan of a typical desktop takes about 300 ms.

## Screenshots

![Overview](docs/screenshots/overview.png)

| Processor | Memory |
| --- | --- |
| ![Processor](docs/screenshots/processor.png) | ![Memory](docs/screenshots/memory.png) |
| **Storage** | **Graphics** |
| ![Storage](docs/screenshots/storage.png) | ![Graphics](docs/screenshots/graphics.png) |
| **Device map** | **Devices by category** |
| ![Device map](docs/screenshots/devices-map.png) | ![Devices by category](docs/screenshots/devices-categories.png) |
| **Sensors** | **Activity** |
| ![Sensors](docs/screenshots/sensors.png) | ![Activity](docs/screenshots/activity.png) |
| **Light theme** | **Narrow window** |
| ![Light theme](docs/screenshots/overview-light.png) | ![Narrow window](docs/screenshots/narrow.png) |

## Features

- **Overview**: machine, OS and uptime, live gauges for CPU, RAM, temperatures and disk, the hardware by
  category and by connection, alerts and pinned sensors.
- **Alerts** for hot components, failing drives, worn batteries, full memory or disks, PCIe links running
  below their width, RAM below its rated speed and hardware changes.
- **Processor**: per-thread load and frequency, hybrid core types, caches, the x86-64 level and key
  extensions in plain language, every CPU flag by purpose, and known hardware vulnerabilities.
- **Memory**: capacity, DIMM slots, channel layout, configured versus rated speed and how RAM is used.
- **Graphics**: cards and monitors with PCIe link, VRAM, driver, temperature and EDID details, plus live load
  and clocks on AMD and NVIDIA.
- **Storage**: drives by type, partitions, mount points, live read and write rates and SMART health for NVMe
  and SATA drives. On Linux and Windows it also shows what uses your disk: apps, games, documents, downloads,
  caches, containers and virtual machines and more, with the largest folders and files in each, build folders
  such as `node_modules` or `target` inside your projects, and the largest installed packages.
- **Network, Audio and Peripherals**: adapters with live traffic, sound devices with their jacks, and input
  devices, controllers, batteries and a USB map with negotiated speeds.
- **Sensors and Activity**: every temperature, fan, voltage and power reading with history, device
  batteries, and CPU, memory and disk use by application.
- **System**: board, firmware and Secure Boot, a saved reference to spot added or removed hardware, and a
  side-by-side comparison with another computer's export.
- **Benchmark**: quick CPU, memory and disk tests with a history of your runs.
- **All devices**: the whole hardware tree as a list, a map of nested blocks, or grouped by category.
- Everything can be copied: select any text, use the copy button on a device card, or right-click a device,
  gauge, memory slot or chart row.
- Simple and expert detail levels, a command palette (`Ctrl+K`), JSON export, an HTML report, light and dark
  themes, six languages and a layout that adapts down to 640 × 480.

## Install

Download your build from the [latest release](https://github.com/Riki1200/hardware-specs-os/releases/latest). What
changed in each version is in the [changelog](CHANGELOG.md).

- **Linux**: the `.deb` for Debian and Ubuntu, the `.rpm` for Fedora and openSUSE, or the archive for any
  distribution with glibc 2.35 or newer (`linux-x86_64` or `linux-arm64`):

  ```sh
  tar xzf hardware-specs-os-*-linux-*.tar.gz
  cd hardware-specs-os-*/
  ./install.sh
  ```

  `install.sh` puts the binary in `~/.local/bin` with its desktop entry and icons; set `PREFIX=/usr/local`
  (with `sudo`) for a system-wide install. On Arch Linux, use [`packaging/aur/PKGBUILD`](packaging/aur/PKGBUILD).
- **Windows**: run the `windows-x86_64-setup.exe` (or `windows-arm64`) installer, no admin rights needed, or
  extract the `.zip`.
- **macOS**: open the `macos-universal.dmg` and drag **Hardware Specs OS** to Applications. The build is not
  notarized, so the first time, right-click the app and choose **Open**.

On Linux, the optional SMBIOS and drive health reads use `pkexec` (polkit).

## Windows and macOS

The interface is the same everywhere, but each system exposes less than Linux:

| | Windows | macOS |
| --- | --- | --- |
| Machine, board, firmware and memory modules | SMBIOS, no admin needed | `system_profiler` |
| Processor | Registry and `cpuid`, including hybrid cores | `sysctl`, including performance and efficiency cores |
| Devices | SetupAPI: graphics, monitors, network, storage, audio, USB, input, Bluetooth, batteries, printers | `system_profiler`: graphics, monitors, storage, network, audio and USB |
| Live CPU, memory, network, disks and processes | Yes | Yes |
| Temperatures and fans | ACPI thermal zones, where the firmware exposes them | SMC sensors on Intel and Apple silicon |
| Drive health | NVMe, no admin needed | No |
| NVIDIA load, VRAM, temperature and power | Yes | No |
| Boot mode and Secure Boot | Yes | No |
| What uses the disk | The system drive, with apps and games named from the registry, Steam and Epic, and WSL distributions | No |

## Build from source

Requires Rust 1.89 or newer.

```sh
cargo run --release
```

The binary at `target/release/hardware-specs-os` is self-contained: the PCI and USB name databases are
embedded. `packaging/install.sh` installs it like the release archive does.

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

`--json` uses the same schema as `lshw -json`, so scripts that parse that output keep working.

## How it works

| Area | Source |
| --- | --- |
| Device tree | `/sys/devices`, classified by subsystem: PCI, USB, NVMe, block, network, DRM, sound, Bluetooth, power supply and more |
| Names | `pci.ids` and `usb.ids` from `/usr/share/hwdata`, or the embedded copies |
| Processor | `/proc/cpuinfo` and the `topology`, `cache`, `cpufreq` and `vulnerabilities` directories in sysfs |
| Disks and partitions | sysfs block devices, the udev database and `/proc/self/mounts` |
| Network | sysfs, `getifaddrs` and the `ETHTOOL_GDRVINFO` ioctl |
| Monitors | EDID from the DRM connectors |
| Firmware and board | `/sys/class/dmi/id` |
| Memory modules | The SMBIOS table, which only root can read |
| Live data and sensors | `/proc/stat`, `/proc/meminfo`, `/proc/diskstats`, `/sys/class/net`, `/sys/class/hwmon` and `/sys/class/power_supply` |
| GPUs | `/sys/class/drm` for AMD, NVML for NVIDIA when the driver is installed |
| Drive health | The NVMe SMART log and ATA SMART data, read through ioctls |

The app never runs as root. **Read SMBIOS** and **Check health** run `pkexec hardware-specs-os --dump-smbios`
or `--dump-drive-health`, which print the data and exit; the interface parses it as your regular user.

## Settings and shortcuts

The gear button at the bottom of the sidebar opens the settings for language, appearance, detail level,
refresh rate, alerts and the compact sidebar. They are saved with pinned sensors, the device view, the
hardware reference and benchmark results in `~/.config/hardware-specs-os/` (`%APPDATA%\hardware-specs-os` on
Windows, `~/Library/Application Support/hardware-specs-os` on macOS). Exports and reports go to your
Downloads folder.

| Shortcut | Action |
| --- | --- |
| `Ctrl+K` | Open the command palette |
| `Ctrl+R` | Rescan the hardware |
| `Ctrl+E` | Export the hardware tree as JSON |
| `Ctrl+B` | Collapse or expand the sidebar |

## Translations

English, Spanish, Brazilian Portuguese, French, German and Simplified Chinese are included. Translations are
[Fluent](https://projectfluent.org) files in [`locales/`](locales). To add a language, copy `locales/en-US.ftl`,
translate the values, register it in [`src/i18n.rs`](src/i18n.rs) and run `cargo test`, which fails if a
message is missing or uses different variables.

## Development

```sh
cargo fmt
cargo clippy --all-targets
cargo test
```

Releases, package manifests, macOS signing and screenshots are covered in [docs/RELEASING.md](docs/RELEASING.md).

## License

Apache-2.0. See [LICENSE](LICENSE). The embedded ID databases are used under the BSD-3-Clause license; see
[data/README.md](data/README.md).

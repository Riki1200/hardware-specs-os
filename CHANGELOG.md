# Changelog

All notable changes to Hardware Specs OS. Downloads for every version are on the
[releases page](https://github.com/Riki1200/hardware-specs-os/releases).

## [0.11.0] - 2026-12-18

### Added

- **What is using your disk on Windows.** The Storage page analyzes the system drive and sorts it into the same categories as on Linux: apps and games named from the list of installed programs, Steam and the Epic Games Launcher, WSL distributions, Docker, Hyper-V and VirtualBox disks, caches such as Temp, Windows Update and shader caches, the Recycle Bin, development tools such as Visual Studio and the Windows SDK, and the build folders inside your projects.
- An **Installed apps** card lists the largest programs as Windows settings reports them.
- Files that only live in OneDrive count as the space they really take, compressed files count at their compressed size, and files that Windows keeps in both WinSxS and System32 are counted once.

## [0.10.0] - 2026-12-18

### Added

- **Containers and VMs** on the Storage page: Podman, Docker, libvirt, GNOME Boxes, VirtualBox, systemd-nspawn, Waydroid, LXD, Incus, Vagrant and minikube, with each virtual machine disk listed by name.
- **Installed packages**: the largest dpkg, pacman or rpm packages and their total size.
- Build folders inside your projects count as development and are named after the project: `node_modules` and other JavaScript build caches, Rust `target` folders, Python virtual environments, and Dart, Haskell, Zig and Gradle build folders.
- More development tools are recognized, including Unity and Android SDKs, Ruby gems, Haskell, Julia, Dart, SDKMAN, Yarn, pnpm, uv and PlatformIO, and Flatpak runtimes are listed one by one.

## [0.9.0] - 2026-12-18

### Added

- **What is using your disk** on the Storage page (Linux). One click analyzes the drive that holds your home folder and splits its used space into apps, games, development tools, documents, downloads, pictures, videos, music, caches, trash and system files, plus the space that could not be measured.
- The largest apps, games and folders are listed with their real names from Steam and Flatpak. Click a category to see only its items, or open any of them in the file manager.
- The analysis runs in the background, shows its progress, can be cancelled and is remembered until you run it again. On compressed drives such as Btrfs with zstd the page explains why the measured size can be larger than the used space.

### Changed

- The README describes the interface as rendered on the CPU, which is what it does: it needs no GPU drivers and also runs in virtual machines and over remote desktops.
- Windows and macOS are no longer labelled as previews.

## [0.8.0] - 2026-12-07

### Added

- **Map view** for all devices: every device is a block inside the bus or controller it is connected to, with collapsible groups, search filtering and the details beside it. It replaces the graph view, and a saved graph view opens as the map.
- Text on every page can be selected and copied. Device cards have a copy button, and right-clicking a device, gauge, memory slot or chart row copies it.
- Motion: pages fade and slide in, gauges, donuts and bars fill from zero, and cards highlight on hover.
- The memory, system and other privileged reads also work from sandboxed apps such as an IDE installed as a Flatpak.

### Changed

- The USB map on the Peripherals page uses the same blocks as the device map, spans the full width and hides empty controllers.
- Common sensors get plain names such as Processor, Hotspot or Fan 1, and pinned readings show the device they belong to.
- Mice and game controllers have their own icons, a monitor's manufacture week and year read as one date, and the disk gauge shows the free space without the mount point.
- The Activity page shows a loading card while the first process readings come in, and the six memory tiles fit on one row.

### Fixed

- History charts fill their full width instead of a sliver at the right edge.
- Donuts with more than eight slices group the smallest ones into Others, and similar colors are further apart.
- Pages scroll back to the top when you switch to them.

## [0.7.0] - 2026-12-06

### Added

- **Simple and expert detail levels**, with tooltips that explain technical fields in plain language.
- Processor vulnerabilities reported by the kernel, shown as mitigated, not affected or vulnerable.
- What each key processor feature is for, and PCIe links shown as generation, lanes and bandwidth.
- Responsive layout down to 640 pixels wide: the sidebar and header collapse to icons and panels stack.

### Changed

- Instruction sets are grouped by family with an x86-64 level summary, and caches are shown as one table.
- Device cards use shorter product names and keep technical fields in a collapsible section.
- Sensors are named after the device they belong to, and network links read as connected or not connected.

## [0.6.0] - 2026-12-05

### Added

- Windows on ARM builds.
- winget manifests and a Homebrew cask.

## [0.5.0] - 2026-12-05

### Added

- **Windows and macOS support.** Windows reads SMBIOS without administrator rights and lists devices, drives, NVMe health and thermal zones. macOS reads SMC temperatures and fans, disk activity and memory modules.
- Installers: an Inno Setup installer for Windows, a universal app bundle and disk image for macOS, and `.deb`, `.rpm` and AUR packages for Linux.
- Alerts for hot sensors, failing drives, full memory or disks, worn batteries, hardware changes, slow PCIe links and memory running below its rated speed.
- Command palette (Ctrl+K) for pages, devices and actions.
- Benchmark page with CPU, memory and disk tests, and comparison with another computer from a JSON export.
- Settings for the refresh rate, alert notifications and a compact sidebar.
- Pinned sensors on the overview, a 30 minute sensor history, performance and efficiency cores, memory channel mode, SATA drive health and NVIDIA GPU stats.

## [0.4.0] - 2026-12-05

### Added

- Sensors page with readings grouped by component, temperature history and battery health.
- Activity page with processor and memory use by application and per-disk activity.
- Live GPU load, video memory and clocks on the Graphics page.
- NVMe drive health.
- USB map on the Peripherals page.
- Hardware changes compared with a saved reference on the System page.
- HTML report export.

## [0.3.0] - 2026-12-05

### Added

- Hardware sorted into categories, with charts on every page.
- A categories view for all devices, with filters.
- A graph view for all devices.

### Changed

- The selected device stays in view while you browse all devices.

## [0.2.2] - 2026-12-05

### Added

- Unit tests for the scanner, live readings, export and every page in every language.

## [0.2.1] - 2026-12-05

### Changed

- Release downloads are named `linux-x86_64` and `linux-arm64`.

## [0.2.0] - 2026-12-05

### Added

- First release: a native Linux hardware inspector that reads the system directly, with pages for the overview, processor, memory, graphics, storage, network, audio, peripherals, system and all devices.
- English, Spanish, Portuguese, French, German and Chinese.
- JSON export and a command-line mode.
- Application icon, desktop entry and install script.

[0.11.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Riki1200/hardware-specs-os/compare/v0.2.2...v0.3.0
[0.2.2]: https://github.com/Riki1200/hardware-specs-os/compare/v0.2.1...v0.2.2
[0.2.1]: https://github.com/Riki1200/hardware-specs-os/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Riki1200/hardware-specs-os/releases/tag/v0.2.0

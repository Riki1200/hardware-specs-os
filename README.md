# hwspecs

A native hardware inspector for Linux with a fast, GPU-accelerated interface built on
[CPUI](https://github.com/DEEIX-AI/cpui).

hwspecs reads everything straight from the kernel (`/sys`, `/proc`, udev and SMBIOS), so it needs no
helper tools like `lshw`, `lspci`, `dmidecode` or `udevadm`. A full scan of a typical desktop takes about
300 ms.

## Features

- **Overview**: machine model, OS, kernel, uptime and load, plus live gauges for CPU, RAM, temperatures and
  the root disk, and quick links to every component.
- **Processor**: per-thread load and frequency bars, usage history, the cache hierarchy and every CPU flag.
- **Memory**: installed, usable and maximum capacity, a visual map of the DIMM slots with the module in
  each one, and live RAM and swap usage.
- **Graphics**: GPUs with PCIe link, VRAM and driver, GPU temperature, and connected monitors decoded from
  EDID (size, resolution, refresh rate, manufacture date).
- **Storage**: every drive with a partition map colored by file system, mount points and free space, and
  the controllers behind them.
- **Network**: adapters with MAC, IP addresses, link speed, driver and firmware, plus live download and
  upload charts.
- **Audio, Peripherals and System**: sound cards, USB devices and their inputs, batteries (including
  wireless mice and keyboards), motherboard, firmware, Secure Boot and boot mode.
- **All devices**: the complete hardware tree with search and an option to hide bridges and buses.
- Search on every page, copy a plain-text summary, and export the tree as JSON (`Ctrl+E`).
- Light, dark and system appearance, and six languages, all remembered between sessions.

## Requirements

- Linux on x86-64, ARM, RISC-V or POWER.
- Rust 1.89 or newer.
- `pkexec` (polkit) for the optional SMBIOS read.

## Build and run

```sh
cargo run --release
```

The binary ends up at `target/release/hwspecs` and can be copied anywhere: the PCI and USB name
databases are embedded in it.

## Command line

```text
Usage: hwspecs [OPTION]

Options:
  (none)           open the graphical interface
  -j, --json       print the hardware tree as JSON (lshw-compatible schema)
      --dump-smbios
                   write the raw SMBIOS table to stdout (requires root)
  -V, --version    print the version
  -h, --help       print this help
```

`hwspecs --json` uses the same schema as `lshw -json`, so existing scripts that parse that output keep
working.

## How it works

| Area | Source |
| --- | --- |
| Device tree | Walks `/sys/devices` and classifies each node by subsystem: PCI, USB, NVMe, block, network, DRM, sound, Bluetooth, power supply, MMC, PnP, PCMCIA, virtio, Thunderbolt and device tree platforms |
| Names | `pci.ids` and `usb.ids`, from `/usr/share/hwdata` when present, otherwise the embedded copies |
| Processor | `/proc/cpuinfo` and the `cpu*/topology`, `cache` and `cpufreq` directories in sysfs |
| Disks and partitions | sysfs block devices, the udev database in `/run/udev/data` and `/proc/self/mounts` |
| Network | sysfs, `getifaddrs` and the `ETHTOOL_GDRVINFO` ioctl |
| Monitors | EDID blobs from the DRM connectors |
| Firmware and board | `/sys/class/dmi/id`, readable without root |
| Memory modules | The SMBIOS table in `/sys/firmware/dmi/tables/DMI`, which is root-only |
| Live data | `/proc/stat`, `/proc/meminfo`, interface counters in `/sys/class/net`, hwmon sensors and `statvfs` |

### Reading SMBIOS

Memory modules, empty slots and some firmware details only exist in the SMBIOS table, which the kernel
exposes to root alone. hwspecs never runs as root by default. Clicking **Read SMBIOS** runs
`pkexec hwspecs --dump-smbios`, which copies the table to stdout and exits. The interface then parses it
as your regular user and keeps it in memory for later rescans.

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

Language and appearance are saved to `$XDG_CONFIG_HOME/hwspecs/settings.conf`
(`~/.config/hwspecs/settings.conf` by default).

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+R` | Rescan the hardware |
| `Ctrl+E` | Export the hardware tree as JSON to your Downloads folder |

## Project layout

```text
src/
  main.rs          entry point
  cli.rs           command-line parsing
  model.rs         hardware tree and JSON export
  format.rs        size, frequency and rate formatting
  live.rs          live CPU, memory, network, disk and sensor sampling
  i18n.rs          language list and translation lookup
  settings.rs      persisted preferences
  scan/            sysfs, SMBIOS, EDID, CPU and network readers
  app/             interface: pages, cards, widgets, sidebar and theme
locales/           Fluent translations
data/              embedded pci.ids and usb.ids
```

## Development

```sh
cargo fmt
cargo clippy --all-targets
cargo test
```

## License

Apache-2.0. See [LICENSE](LICENSE). The embedded ID databases are used under the BSD-3-Clause license.
See [data/README.md](data/README.md).

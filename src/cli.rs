use std::io::{self, Write};
use std::process::ExitCode;

use crate::scan;

pub const USAGE: &str = "\
Usage: hardware-specs-os [OPTION]

Options:
  (none)           open the graphical interface
  -j, --json       print the hardware tree as JSON (lshw-compatible schema)
      --dump-smbios
                   write the raw SMBIOS table to stdout (requires root)
      --dump-drive-health
                   write the NVMe and SATA SMART data to stdout (requires root)
  -V, --version    print the version
  -h, --help       print this help";

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    Gui,
    Json,
    DumpSmbios,
    DumpDriveHealth,
    Version,
    Help,
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Command, String> {
    let args: Vec<String> = args.into_iter().collect();
    match args.as_slice() {
        [] => Ok(Command::Gui),
        [arg] => match arg.as_str() {
            "-j" | "--json" => Ok(Command::Json),
            "--dump-smbios" => Ok(Command::DumpSmbios),
            "--dump-drive-health" | "--dump-nvme-health" => Ok(Command::DumpDriveHealth),
            "-V" | "--version" => Ok(Command::Version),
            "-h" | "--help" => Ok(Command::Help),
            other => Err(format!("unknown option '{other}'")),
        },
        _ => Err("expected at most one option".into()),
    }
}

pub fn run(command: Command) -> ExitCode {
    let result = match command {
        Command::Gui => unreachable!("the GUI is started by main"),
        Command::Json => print_json(),
        Command::DumpSmbios => dump_smbios(),
        Command::DumpDriveHealth => dump_drive_health(),
        Command::Version => writeln!(io::stdout(), "{} {}", env!("CARGO_PKG_NAME"), env!("CARGO_PKG_VERSION")),
        Command::Help => writeln!(io::stdout(), "{USAGE}"),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("hardware-specs-os: {e}");
            ExitCode::FAILURE
        }
    }
}

fn print_json() -> io::Result<()> {
    let scan = scan::scan(scan::read_smbios().as_deref());
    let json = serde_json::to_string_pretty(&scan.root.to_json()).map_err(io::Error::other)?;
    writeln!(io::stdout(), "{json}")?;
    eprintln!("{} devices in {} ms", scan.count, scan.millis);
    Ok(())
}

fn dump_smbios() -> io::Result<()> {
    let table =
        std::fs::read(scan::SMBIOS_TABLE).map_err(|e| io::Error::new(e.kind(), format!("cannot read {}: {e}", scan::SMBIOS_TABLE)))?;
    io::stdout().write_all(&table)
}

fn dump_drive_health() -> io::Result<()> {
    let logs = scan::drive_logs();
    if logs.is_empty() && scan::has_smart_drives() {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "cannot read the drive health data"));
    }
    io::stdout().write_all(scan::nvme::encode(&logs).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(args: &[&str]) -> Result<Command, String> {
        parse(args.iter().map(|s| (*s).to_string()))
    }

    #[test]
    fn parses_options() {
        assert_eq!(parse_args(&[]), Ok(Command::Gui));
        assert_eq!(parse_args(&["--json"]), Ok(Command::Json));
        assert_eq!(parse_args(&["-j"]), Ok(Command::Json));
        assert_eq!(parse_args(&["--dump-smbios"]), Ok(Command::DumpSmbios));
        assert_eq!(parse_args(&["--dump-drive-health"]), Ok(Command::DumpDriveHealth));
        assert_eq!(parse_args(&["--dump-nvme-health"]), Ok(Command::DumpDriveHealth));
        assert_eq!(parse_args(&["-V"]), Ok(Command::Version));
        assert_eq!(parse_args(&["--help"]), Ok(Command::Help));
    }

    #[test]
    fn rejects_unknown_input() {
        assert!(parse_args(&["--nope"]).is_err());
        assert!(parse_args(&["--json", "--help"]).is_err());
    }
}

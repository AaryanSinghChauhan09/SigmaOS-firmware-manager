#![forbid(unsafe_code)]

//! sigmaos-firmware-manager — user-facing firmware update manager.
//!
//! Policy/UX layer over the `fwupd` mechanism binary: guided
//! install/verify/rollback workflows, update policy, and a local
//! operation journal.

use sigmaos_firmware_manager_lib::{CommandRunner, FwmanError, Journal, Manager, ProcOutput};
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const PROG: &str = "sigmaos-firmware-manager";
const VERSION: &str = "0.1.0";

fn usage() -> &'static str {
    "Usage: sigmaos-firmware-manager [<option>…] <command> [args…]\n\
     \n\
     Commands:\n\
     \x20 devices                 list firmware devices (via fwupd)\n\
     \x20 updates                 check for available firmware updates\n\
     \x20 check <file>            verify a firmware file signature\n\
     \x20 install <dev> <file>    install firmware on a device\n\
     \x20 rollback <dev>          roll back a device to previous firmware\n\
     \x20 history                 show the manager operation journal\n\
     \n\
     Options:\n\
     \x20 -y, --yes               skip confirmation prompts\n\
     \x20     --dry-run           show what would run; change nothing\n\
     \x20     --config <path>     config file (default /etc/sigmaos/firmware-manager.conf\n\
     \x20                           or ~/.config/sigmaos/firmware-manager.conf)\n\
     \x20     --fwupd-bin <path>  fwupd mechanism binary (default: fwupd)\n\
     \x20     --journal <path>    journal file override\n\
     \x20     --help               show this help\n\
     \x20     --version            show the version\n"
}

fn usage_error(msg: &str) -> i32 {
    eprintln!("{PROG}: error: {msg}");
    eprintln!();
    eprint!("{}", usage());
    2
}

struct Cli {
    command: String,
    positional: Vec<String>,
    yes: bool,
    dry_run: bool,
    config: Option<PathBuf>,
    fwupd_bin: Option<PathBuf>,
    journal: Option<PathBuf>,
}

fn parse_args() -> Result<Cli, i32> {
    let mut cli = Cli {
        command: String::new(),
        positional: Vec::new(),
        yes: false,
        dry_run: false,
        config: None,
        fwupd_bin: None,
        journal: None,
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                print!("{}", usage());
                return Err(0);
            }
            "--version" => {
                println!("{PROG} (SigmaOS) {VERSION}");
                return Err(0);
            }
            "-y" | "--yes" => cli.yes = true,
            "--dry-run" => cli.dry_run = true,
            "--config" => {
                i += 1;
                cli.config = Some(PathBuf::from(
                    args.get(i)
                        .ok_or_else(|| usage_error("--config takes a path"))?,
                ));
            }
            "--fwupd-bin" => {
                i += 1;
                cli.fwupd_bin = Some(PathBuf::from(
                    args.get(i)
                        .ok_or_else(|| usage_error("--fwupd-bin takes a path"))?,
                ));
            }
            "--journal" => {
                i += 1;
                cli.journal = Some(PathBuf::from(
                    args.get(i)
                        .ok_or_else(|| usage_error("--journal takes a path"))?,
                ));
            }
            other if other.starts_with('-') => {
                return Err(usage_error(&format!("unknown option {other}")));
            }
            other => {
                if cli.command.is_empty() {
                    cli.command = other.to_string();
                } else {
                    cli.positional.push(other.to_string());
                }
            }
        }
        i += 1;
    }
    if cli.command.is_empty() {
        return Err(usage_error("missing command"));
    }
    Ok(cli)
}

/// Locate the config file: `--config`, then XDG, then /etc fallback.
fn config_path(cli: &Cli) -> PathBuf {
    if let Some(p) = &cli.config {
        return p.clone();
    }
    if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
        let p = PathBuf::from(xdg).join("sigmaos/firmware-manager.conf");
        if p.exists() {
            return p;
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        let p = PathBuf::from(home).join(".config/sigmaos/firmware-manager.conf");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("/etc/sigmaos/firmware-manager.conf")
}

/// Build the manager, applying CLI overrides.
fn build_manager(cli: &Cli) -> Result<Manager<CommandRunner>, FwmanError> {
    let mut mgr = Manager::from_config_path(
        &config_path(cli),
        cli.journal.clone().unwrap_or_else(Journal::default_path),
        CommandRunner,
    )?;
    if let Some(bin) = &cli.fwupd_bin {
        mgr.set_fwupd_bin(bin.clone());
    }
    Ok(mgr)
}

/// Prompt the user on stderr; reads a line from stdin.
/// Returns true only on an explicit yes. Non-interactive stdin → false.
fn confirm(prompt: &str) -> bool {
    eprint!("{prompt} [y/N] ");
    let _ = io::stderr().flush();
    let stdin = io::stdin();
    let mut line = String::new();
    match stdin.lock().read_line(&mut line) {
        Ok(0) => false, // EOF — non-interactive
        Ok(_) => matches!(line.trim().to_lowercase().as_str(), "y" | "yes"),
        Err(_) => false,
    }
}

fn emit(out: &ProcOutput) {
    print!("{}", String::from_utf8_lossy(&out.stdout));
    eprint!("{}", String::from_utf8_lossy(&out.stderr));
}

fn run(cli: Cli) -> Result<(), FwmanError> {
    let mgr = build_manager(&cli)?;
    match cli.command.as_str() {
        "devices" => {
            if cli.dry_run {
                println!("would run: {} --get-devices", mgr.fwupd_bin_display());
            } else {
                emit(&mgr.devices()?);
            }
        }
        "updates" => {
            if cli.dry_run {
                println!("would run: {} --get-updates", mgr.fwupd_bin_display());
            } else {
                emit(&mgr.updates()?);
            }
        }
        "check" => {
            let Some(file) = cli.positional.first() else {
                eprintln!("{PROG}: error: check takes a file path");
                return Err(FwmanError::Cancelled);
            };
            if cli.dry_run {
                println!("would run: {} --verify {file}", mgr.fwupd_bin_display());
            } else {
                emit(&mgr.verify(Path::new(file))?);
            }
        }
        "install" => {
            let (dev, file) = match cli.positional.as_slice() {
                [d, f] => (d.clone(), f.clone()),
                _ => {
                    eprintln!("{PROG}: error: install takes <device> <file>");
                    return Err(FwmanError::Cancelled);
                }
            };
            if cli.dry_run {
                println!(
                    "would run: {} --install {dev} {file}",
                    mgr.fwupd_bin_display()
                );
                return Ok(());
            }
            if mgr.needs_confirm(&dev)
                && !cli.yes
                && !confirm(&format!("Install firmware {file} on device {dev}?"))
            {
                eprintln!("{PROG}: cancelled");
                return Err(FwmanError::Cancelled);
            }
            emit(&mgr.install(&dev, Path::new(&file))?);
        }
        "rollback" => {
            let dev = match cli.positional.first() {
                Some(d) => d.clone(),
                None => {
                    eprintln!("{PROG}: error: rollback takes <device>");
                    return Err(FwmanError::Cancelled);
                }
            };
            if cli.dry_run {
                println!("would run: {} --rollback {dev}", mgr.fwupd_bin_display());
                return Ok(());
            }
            if mgr.needs_confirm(&dev)
                && !cli.yes
                && !confirm(&format!("Roll back device {dev} to previous firmware?"))
            {
                eprintln!("{PROG}: cancelled");
                return Err(FwmanError::Cancelled);
            }
            emit(&mgr.rollback(&dev)?);
        }
        "history" => {
            for entry in mgr.history()? {
                println!(
                    "{} {} {} {} {}",
                    entry.ts,
                    entry.action,
                    entry.device,
                    entry.result,
                    entry.file.as_deref().unwrap_or("-")
                );
                if !entry.detail.is_empty() && entry.result == "failed" {
                    println!("    {}", entry.detail);
                }
            }
        }
        other => {
            eprintln!("{PROG}: error: unknown command {other:?}");
            return Err(FwmanError::Cancelled);
        }
    }
    Ok(())
}

fn main() -> ExitCode {
    let cli = match parse_args() {
        Ok(c) => c,
        Err(code) => return ExitCode::from(code as u8),
    };
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        Err(FwmanError::Cancelled) => ExitCode::from(1),
        Err(e) => {
            eprintln!("{PROG}: error: {e}");
            ExitCode::from(1)
        }
    }
}

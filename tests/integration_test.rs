//! Integration tests for sigmaos-firmware-manager (CLI level).

use std::process::Command;

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_sigmaos-firmware-manager"))
}

#[test]
fn help_and_version_exit_zero() {
    // Arrange / Act / Assert
    let help = bin().arg("--help").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&help.stdout).contains("install"));

    let ver = bin().arg("--version").output().unwrap();
    assert!(help.status.success());
    assert!(String::from_utf8_lossy(&ver.stdout).contains("0.1.0"));
}

#[test]
fn dry_run_never_invokes_fwupd() {
    // Arrange: point at a nonexistent fwupd binary — dry-run must not spawn it.
    let dir = std::env::temp_dir().join(format!("fwman-it-{}", std::process::id()));
    let journal = dir.join("journal.jsonl");
    let _ = std::fs::remove_dir_all(&dir);
    // Act
    let out = bin()
        .args([
            "--dry-run",
            "--fwupd-bin",
            "/nonexistent/fwupd",
            "--journal",
            journal.to_str().unwrap(),
            "install",
            "nvme0n1",
            "/tmp/fw.cab",
        ])
        .output()
        .unwrap();
    // Assert
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(String::from_utf8_lossy(&out.stdout).contains("--install nvme0n1"));
    assert!(!journal.exists(), "dry-run must not write the journal");
}

#[test]
fn history_on_empty_journal_is_empty() {
    // Arrange
    let dir = std::env::temp_dir().join(format!("fwman-it-hist-{}", std::process::id()));
    let journal = dir.join("journal.jsonl");
    let _ = std::fs::remove_dir_all(&dir);
    // Act
    let out = bin()
        .args(["--journal", journal.to_str().unwrap(), "history"])
        .output()
        .unwrap();
    // Assert
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

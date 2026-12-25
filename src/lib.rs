//! SigmaOS-firmware-manager — user-facing firmware update manager.
//!
//! Policy/UX layer over the `fwupd` mechanism binary: guided
//! install/verify/rollback workflows, per-device update policy
//! (`auto_update` globs, confirmation requirements), and a local
//! JSONL journal of every operation the manager performs.
//!
//! Mechanism/policy separation: all flashing, signature checks, and
//! device enumeration are delegated to `fwupd`; this crate owns
//! *when* and *how* those operations are invoked.

#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// Errors surfaced by the manager layer.
#[derive(Debug, thiserror::Error)]
pub enum FwmanError {
    /// I/O failure (config, journal, process spawn).
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    /// The delegated `fwupd` command exited non-zero.
    #[error("fwupd {args} failed with exit {code}: {stderr}")]
    FwupdFailed {
        /// Joined argv for diagnostics.
        args: String,
        /// Process exit code.
        code: i32,
        /// Captured stderr.
        stderr: String,
    },
    /// User declined a confirmation prompt.
    #[error("operation cancelled by user")]
    Cancelled,
    /// Malformed config line.
    #[error("invalid config line {line}: {msg}")]
    Config {
        /// 1-based line number.
        line: usize,
        /// What was wrong.
        msg: String,
    },
}

/// Result alias.
pub type FwmanResult<T> = Result<T, FwmanError>;

/// Manager configuration (`firmware-manager.conf`, `key = value`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Config {
    /// Path to the fwupd mechanism binary.
    pub fwupd_bin: PathBuf,
    /// Require interactive confirmation before install/rollback.
    pub require_confirm: bool,
    /// Device-id globs allowed to update without confirmation
    /// (still journaled; signature checks still enforced by fwupd).
    pub auto_update: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            fwupd_bin: PathBuf::from("fwupd"),
            require_confirm: true,
            auto_update: Vec::new(),
        }
    }
}

impl Config {
    /// Parse `key = value` lines; `#`/`;` comments; `auto_update` is a
    /// space-separated list of globs.
    pub fn parse(text: &str) -> FwmanResult<Self> {
        let mut cfg = Self::default();
        for (idx, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| FwmanError::Config {
                line: idx + 1,
                msg: "missing '='".to_string(),
            })?;
            let key = key.trim();
            let value = value.trim();
            match key {
                "fwupd_bin" => cfg.fwupd_bin = PathBuf::from(value),
                "require_confirm" => {
                    cfg.require_confirm = match value {
                        "yes" | "true" | "1" | "on" => true,
                        "no" | "false" | "0" | "off" => false,
                        _ => {
                            return Err(FwmanError::Config {
                                line: idx + 1,
                                msg: format!("bad boolean {value:?}"),
                            })
                        }
                    };
                }
                "auto_update" => {
                    cfg.auto_update = value.split_whitespace().map(str::to_string).collect();
                }
                other => {
                    return Err(FwmanError::Config {
                        line: idx + 1,
                        msg: format!("unknown key {other:?}"),
                    })
                }
            }
        }
        Ok(cfg)
    }

    /// Load config from `path`, or defaults when the file is absent.
    pub fn load(path: &Path) -> FwmanResult<Self> {
        match fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Whether `device_id` is covered by an `auto_update` glob.
    pub fn is_auto_update(&self, device_id: &str) -> bool {
        self.auto_update.iter().any(|g| glob_match(g, device_id))
    }

    /// Whether a mutating action needs a prompt for this device.
    pub fn needs_confirm(&self, device_id: &str) -> bool {
        self.require_confirm && !self.is_auto_update(device_id)
    }
}

/// Minimal glob matcher supporting `*` (any run) and `?` (one char).
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = pi;
            star_t = ti;
            pi += 1;
        } else if star_p != usize::MAX {
            pi = star_p + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// One journal record (JSONL).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    /// Unix timestamp (seconds).
    pub ts: u64,
    /// Action name: `install`, `rollback`, `verify`.
    pub action: String,
    /// Target device id (empty for verify).
    pub device: String,
    /// Firmware file involved, if any.
    pub file: Option<String>,
    /// `ok` or `failed`.
    pub result: String,
    /// Human detail (stderr on failure).
    pub detail: String,
}

impl JournalEntry {
    /// Serialize as one JSON line.
    pub fn to_json_line(&self) -> String {
        let file = match &self.file {
            Some(f) => format!("\"{}\"", json_escape(f)),
            None => "null".to_string(),
        };
        format!(
            "{{\"ts\":{},\"action\":\"{}\",\"device\":\"{}\",\"file\":{},\"result\":\"{}\",\"detail\":\"{}\"}}",
            self.ts,
            json_escape(&self.action),
            json_escape(&self.device),
            file,
            json_escape(&self.result),
            json_escape(&self.detail)
        )
    }

    /// Parse one JSONL line; returns `None` for blank/malformed lines.
    pub fn from_json_line(line: &str) -> Option<Self> {
        let v = json_get_fields(line)?;
        Some(Self {
            ts: v.get("ts")?.as_num()?.parse().ok()?,
            action: v.get("action")?.as_str()?,
            device: v.get("device")?.as_str()?,
            file: match v.get("file")? {
                JsonField::Null => None,
                f => Some(f.as_str()?),
            },
            result: v.get("result")?.as_str()?,
            detail: v.get("detail")?.as_str()?,
        })
    }
}

/// A decoded JSON field value (strings already unescaped).
#[derive(Debug, Clone, PartialEq, Eq)]
enum JsonField {
    Str(String),
    Null,
    Num(String),
}

impl JsonField {
    fn as_str(&self) -> Option<String> {
        match self {
            JsonField::Str(s) => Some(s.clone()),
            _ => None,
        }
    }
    fn as_num(&self) -> Option<&str> {
        match self {
            JsonField::Num(s) => Some(s),
            _ => None,
        }
    }
}

fn json_escape(s: &str) -> String {
    s.chars()
        .flat_map(|c| match c {
            '"' => "\\\"".chars().collect::<Vec<_>>(),
            '\\' => "\\\\".chars().collect(),
            '\n' => "\\n".chars().collect(),
            '\r' => "\\r".chars().collect(),
            '\t' => "\\t".chars().collect(),
            c if (c as u32) < 0x20 => format!("\\u{:04x}", c as u32).chars().collect(),
            c => vec![c],
        })
        .collect()
}

/// Extract `"key":value` pairs from a flat JSON object line.
fn json_get_fields(line: &str) -> Option<std::collections::HashMap<String, JsonField>> {
    let line = line.trim();
    if !line.starts_with('{') || !line.ends_with('}') {
        return None;
    }
    let inner = &line[1..line.len() - 1];
    let mut map = std::collections::HashMap::new();
    let mut rest = inner;
    loop {
        rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if !rest.starts_with('"') {
            return None;
        }
        let (key, after_key) = parse_json_string(rest)?;
        rest = after_key.trim_start();
        rest = rest.strip_prefix(':')?.trim_start();
        if rest.starts_with('"') {
            let (val, after_val) = parse_json_string(rest)?;
            map.insert(key, JsonField::Str(val));
            rest = after_val;
        } else if rest.starts_with("null") {
            map.insert(key, JsonField::Null);
            rest = &rest[4..];
        } else {
            let end = rest.find([',', '}']).unwrap_or(rest.len());
            let val = rest[..end].trim().to_string();
            if val.is_empty() {
                return None;
            }
            map.insert(key, JsonField::Num(val));
            rest = &rest[end..];
        }
        rest = rest.trim_start();
        if let Some(stripped) = rest.strip_prefix(',') {
            rest = stripped;
        } else if !rest.is_empty() {
            return None;
        }
    }
    Some(map)
}

/// Parse a JSON string starting at `s` (which begins with `"`).
/// Returns (decoded value, remainder after the closing quote).
fn parse_json_string(s: &str) -> Option<(String, &str)> {
    debug_assert!(s.starts_with('"'));
    let bytes = s.as_bytes();
    let mut out = String::new();
    let mut i = 1;
    while i < bytes.len() {
        match bytes[i] {
            b'"' => return Some((out, &s[i + 1..])),
            b'\\' => {
                i += 1;
                if i >= bytes.len() {
                    return None;
                }
                match bytes[i] {
                    b'"' => out.push('"'),
                    b'\\' => out.push('\\'),
                    b'/' => out.push('/'),
                    b'n' => out.push('\n'),
                    b'r' => out.push('\r'),
                    b't' => out.push('\t'),
                    b'b' => out.push('\u{8}'),
                    b'f' => out.push('\u{c}'),
                    b'u' => {
                        if i + 4 >= bytes.len() {
                            return None;
                        }
                        let hex = std::str::from_utf8(&bytes[i + 1..i + 5]).ok()?;
                        let cp = u32::from_str_radix(hex, 16).ok()?;
                        // Handle surrogate pairs.
                        if (0xD800..0xDC00).contains(&cp) {
                            if bytes.get(i + 5) == Some(&b'\\')
                                && bytes.get(i + 6) == Some(&b'u')
                                && i + 10 < bytes.len()
                            {
                                let hex2 = std::str::from_utf8(&bytes[i + 7..i + 11]).ok()?;
                                let lo = u32::from_str_radix(hex2, 16).ok()?;
                                if (0xDC00..0xE000).contains(&lo) {
                                    let c = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(c)?);
                                    i += 11;
                                    continue;
                                }
                            }
                            return None;
                        }
                        out.push(char::from_u32(cp)?);
                        i += 5;
                        continue;
                    }
                    _ => return None,
                }
                i += 1;
            }
            b if b < 0x80 => {
                out.push(b as char);
                i += 1;
            }
            _ => {
                // Multi-byte UTF-8: advance by char boundary.
                let ch = s[i..].chars().next()?;
                out.push(ch);
                i += ch.len_utf8();
            }
        }
    }
    None
}

/// Journal of manager-level operations (JSONL, append-only).
#[derive(Debug, Clone)]
pub struct Journal {
    path: PathBuf,
}

impl Journal {
    /// Journal at `path`.
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Default journal path under XDG state (or `~/.local/state`).
    pub fn default_path() -> PathBuf {
        let base = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("sigmaos/firmware/journal.jsonl")
    }

    /// Append an entry, creating parent dirs as needed.
    pub fn append(&self, entry: &JournalEntry) -> FwmanResult<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut line = entry.to_json_line();
        line.push('\n');
        use std::io::Write;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        f.write_all(line.as_bytes())?;
        Ok(())
    }

    /// Read all parseable entries (malformed lines skipped).
    pub fn read_all(&self) -> FwmanResult<Vec<JournalEntry>> {
        match fs::read_to_string(&self.path) {
            Ok(text) => Ok(text
                .lines()
                .filter_map(JournalEntry::from_json_line)
                .collect()),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e.into()),
        }
    }
}

/// Captured result of a delegated process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcOutput {
    /// Exit status code.
    pub code: i32,
    /// stdout bytes.
    pub stdout: Vec<u8>,
    /// stderr bytes.
    pub stderr: Vec<u8>,
}

impl ProcOutput {
    /// Whether the process exited 0.
    pub fn success(&self) -> bool {
        self.code == 0
    }
}

/// Process executor — abstracted for offline tests.
pub trait Runner: Send + Sync {
    /// Run `prog args...`, returning captured output.
    fn run(&self, prog: &Path, args: &[String]) -> io::Result<ProcOutput>;
}

/// Real runner using `std::process::Command`.
pub struct CommandRunner;

impl Runner for CommandRunner {
    fn run(&self, prog: &Path, args: &[String]) -> io::Result<ProcOutput> {
        let out = Command::new(prog).args(args).output()?;
        Ok(ProcOutput {
            code: out.status.code().unwrap_or(-1),
            stdout: out.stdout,
            stderr: out.stderr,
        })
    }
}

/// Firmware manager: policy layer over the fwupd binary.
pub struct Manager<R: Runner> {
    config: Config,
    journal: Journal,
    runner: R,
}

impl<R: Runner> Manager<R> {
    /// Build a manager with explicit config/journal/runner.
    pub fn new(config: Config, journal: Journal, runner: R) -> Self {
        Self {
            config,
            journal,
            runner,
        }
    }

    /// Build a manager from on-disk config + default journal.
    pub fn from_config_path(
        config_path: &Path,
        journal_path: PathBuf,
        runner: R,
    ) -> FwmanResult<Self> {
        Ok(Self::new(
            Config::load(config_path)?,
            Journal::new(journal_path),
            runner,
        ))
    }

    /// Delegate to fwupd; non-zero exit → `FwupdFailed`.
    fn fwupd(&self, args: &[&str]) -> FwmanResult<ProcOutput> {
        let argv: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        let out = self.runner.run(&self.config.fwupd_bin, &argv)?;
        if out.success() {
            Ok(out)
        } else {
            Err(FwmanError::FwupdFailed {
                args: argv.join(" "),
                code: out.code,
                stderr: String::from_utf8_lossy(&out.stderr).trim().to_string(),
            })
        }
    }

    /// `fwupd --get-devices` passthrough.
    pub fn devices(&self) -> FwmanResult<ProcOutput> {
        self.fwupd(&["--get-devices"])
    }

    /// `fwupd --get-updates` passthrough.
    pub fn updates(&self) -> FwmanResult<ProcOutput> {
        self.fwupd(&["--get-updates"])
    }

    /// Verify a firmware file (`fwupd --verify`), journaled.
    pub fn verify(&self, file: &Path) -> FwmanResult<ProcOutput> {
        let out = self.fwupd(&["--verify", &file.to_string_lossy()]);
        self.journal_entry("verify", "", Some(file), &out);
        out
    }

    /// Install firmware on a device, journaled. Caller must have
    /// resolved confirmation via [`Manager::needs_confirm`] + prompt.
    pub fn install(&self, device: &str, file: &Path) -> FwmanResult<ProcOutput> {
        let out = self.fwupd(&["--install", device, &file.to_string_lossy()]);
        self.journal_entry("install", device, Some(file), &out);
        out
    }

    /// Roll back a device, journaled.
    pub fn rollback(&self, device: &str) -> FwmanResult<ProcOutput> {
        let out = self.fwupd(&["--rollback", device]);
        self.journal_entry("rollback", device, None, &out);
        out
    }

    /// Journal history, newest first.
    pub fn history(&self) -> FwmanResult<Vec<JournalEntry>> {
        let mut entries = self.journal.read_all()?;
        entries.reverse();
        Ok(entries)
    }

    /// Override the fwupd mechanism binary path.
    pub fn set_fwupd_bin(&mut self, path: PathBuf) {
        self.config.fwupd_bin = path;
    }

    /// Display path of the configured fwupd binary (for dry-run output).
    pub fn fwupd_bin_display(&self) -> String {
        self.config.fwupd_bin.display().to_string()
    }

    /// Whether this device still needs an interactive confirmation.
    pub fn needs_confirm(&self, device: &str) -> bool {
        self.config.needs_confirm(device)
    }

    fn journal_entry(
        &self,
        action: &str,
        device: &str,
        file: Option<&Path>,
        out: &FwmanResult<ProcOutput>,
    ) {
        let (result, detail) = match out {
            Ok(o) => (
                "ok".to_string(),
                String::from_utf8_lossy(&o.stdout).trim().to_string(),
            ),
            Err(FwmanError::FwupdFailed { stderr, .. }) => ("failed".to_string(), stderr.clone()),
            Err(e) => ("failed".to_string(), e.to_string()),
        };
        let _ = self.journal.append(&JournalEntry {
            ts: now_secs(),
            action: action.to_string(),
            device: device.to_string(),
            file: file.map(|p| p.to_string_lossy().into_owned()),
            result,
            detail,
        });
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Exit-code mapping shared by the CLI.
pub fn exit_code(result: &FwmanResult<()>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(FwmanError::Cancelled) => 1,
        Err(_) => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Fake runner recording invocations and returning canned output.
    struct FakeRunner {
        calls: Mutex<Vec<(PathBuf, Vec<String>)>>,
        code: i32,
        stdout: String,
        stderr: String,
    }

    impl FakeRunner {
        fn ok(stdout: &str) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                code: 0,
                stdout: stdout.to_string(),
                stderr: String::new(),
            }
        }
        fn fail(code: i32, stderr: &str) -> Self {
            Self {
                calls: Mutex::new(Vec::new()),
                code,
                stdout: String::new(),
                stderr: stderr.to_string(),
            }
        }
    }

    impl Runner for FakeRunner {
        fn run(&self, prog: &Path, args: &[String]) -> io::Result<ProcOutput> {
            self.calls
                .lock()
                .unwrap()
                .push((prog.to_path_buf(), args.to_vec()));
            Ok(ProcOutput {
                code: self.code,
                stdout: self.stdout.clone().into_bytes(),
                stderr: self.stderr.clone().into_bytes(),
            })
        }
    }

    fn tmpdir() -> PathBuf {
        static COUNTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let d = std::env::temp_dir().join(format!(
            "fwman-test-{}-{}-{}",
            std::process::id(),
            now_secs(),
            n
        ));
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn config_parse_defaults_and_overrides() {
        // Arrange
        let text = "# comment\nfwupd_bin = /usr/bin/fwupd\nrequire_confirm = no\nauto_update = nvme* usb:*\n";
        // Act
        let cfg = Config::parse(text).unwrap();
        // Assert
        assert_eq!(cfg.fwupd_bin, PathBuf::from("/usr/bin/fwupd"));
        assert!(!cfg.require_confirm);
        assert_eq!(cfg.auto_update, vec!["nvme*", "usb:*"]);
    }

    #[test]
    fn config_parse_rejects_bad_lines() {
        // Arrange / Act / Assert
        assert!(Config::parse("bogus line").is_err());
        assert!(Config::parse("require_confirm = maybe").is_err());
        assert!(Config::parse("unknown_key = 1").is_err());
    }

    #[test]
    fn config_load_missing_file_gives_defaults() {
        // Arrange
        let path = tmpdir().join("nonexistent.conf");
        // Act
        let cfg = Config::load(&path).unwrap();
        // Assert
        assert_eq!(cfg, Config::default());
    }

    #[test]
    fn glob_match_star_and_question() {
        // Arrange / Act / Assert
        assert!(glob_match("nvme*", "nvme0n1"));
        assert!(glob_match("usb:?", "usb:0"));
        assert!(!glob_match("nvme*", "sata0"));
        assert!(glob_match("*", "anything"));
        assert!(!glob_match("a*b", "abx"));
    }

    #[test]
    fn needs_confirm_respects_auto_update() {
        // Arrange
        let cfg = Config {
            auto_update: vec!["nvme*".to_string()],
            ..Default::default()
        };
        // Act / Assert
        assert!(!cfg.needs_confirm("nvme0n1"));
        assert!(cfg.needs_confirm("sata0"));
        let cfg = Config {
            require_confirm: false,
            ..cfg
        };
        assert!(!cfg.needs_confirm("sata0"));
    }

    #[test]
    fn journal_roundtrip() {
        // Arrange
        let dir = tmpdir();
        let journal = Journal::new(dir.join("journal.jsonl"));
        let entry = JournalEntry {
            ts: 1700000000,
            action: "install".to_string(),
            device: "nvme0n1".to_string(),
            file: Some("/tmp/fw.cab".to_string()),
            result: "ok".to_string(),
            detail: "flashed".to_string(),
        };
        // Act
        journal.append(&entry).unwrap();
        journal.append(&entry).unwrap();
        let entries = journal.read_all().unwrap();
        // Assert
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0], entry);
    }

    #[test]
    fn journal_skips_malformed_lines() {
        // Arrange
        let dir = tmpdir();
        let path = dir.join("journal.jsonl");
        fs::write(&path, "{\"ts\":1,\"action\":\"verify\",\"device\":\"\",\"file\":null,\"result\":\"ok\",\"detail\":\"\"}\ngarbage\n").unwrap();
        let journal = Journal::new(path);
        // Act
        let entries = journal.read_all().unwrap();
        // Assert
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].action, "verify");
    }

    #[test]
    fn manager_delegates_devices_and_updates() {
        // Arrange
        let runner = FakeRunner::ok("Device List\n  nvme0n1\n");
        let mgr = Manager::new(
            Config::default(),
            Journal::new(tmpdir().join("j.jsonl")),
            runner,
        );
        // Act
        let out = mgr.devices().unwrap();
        let _ = mgr.updates().unwrap();
        // Assert
        assert!(String::from_utf8_lossy(&out.stdout).contains("nvme0n1"));
    }

    #[test]
    fn manager_install_journals_entry() {
        // Arrange
        let dir = tmpdir();
        let journal_path = dir.join("journal.jsonl");
        let runner = FakeRunner::ok("installed");
        let mgr = Manager::new(
            Config::default(),
            Journal::new(journal_path.clone()),
            runner,
        );
        // Act
        mgr.install("nvme0n1", Path::new("/tmp/fw.cab")).unwrap();
        let history = mgr.history().unwrap();
        // Assert
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].action, "install");
        assert_eq!(history[0].device, "nvme0n1");
        assert_eq!(history[0].result, "ok");
        assert_eq!(history[0].file.as_deref(), Some("/tmp/fw.cab"));
    }

    #[test]
    fn manager_install_journals_fwupd_failure() {
        // Arrange
        let dir = tmpdir();
        let journal_path = dir.join("journal.jsonl");
        let runner = FakeRunner::fail(1, "signature verification failed");
        let mgr = Manager::new(Config::default(), Journal::new(journal_path), runner);
        // Act
        let result = mgr.install("nvme0n1", Path::new("/tmp/bad.cab"));
        let history = mgr.history().unwrap();
        // Assert
        assert!(matches!(result, Err(FwmanError::FwupdFailed { .. })));
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].result, "failed");
        assert!(history[0].detail.contains("signature verification failed"));
    }

    #[test]
    fn journal_entry_json_roundtrip_with_escapes() {
        // Arrange
        let entry = JournalEntry {
            ts: 1,
            action: "verify".to_string(),
            device: String::new(),
            file: Some("/tmp/a\"b\\c\nd".to_string()),
            result: "ok".to_string(),
            detail: "quote \" and backslash \\ and tab \t".to_string(),
        };
        // Act
        let parsed = JournalEntry::from_json_line(&entry.to_json_line()).unwrap();
        // Assert
        assert_eq!(parsed, entry);
    }
}

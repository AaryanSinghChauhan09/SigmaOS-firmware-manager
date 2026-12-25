---
name: sigmaos-firmware-manager-maintenance
description: Maintenance rules, current status, competitor gap analysis, and verification gates for SigmaOS-firmware-manager.
---

# SigmaOS-firmware-manager — Component Maintenance Skill

Use this skill whenever modifying `SigmaOS-firmware-manager` code, tests,
manifests, or documentation.

## 1. Component Identity

| Field | Value |
|-------|-------|
| **Name** | `SigmaOS-firmware-manager` |
| **Kebab** | `firmware-manager` |
| **Description** | User-facing firmware update manager — guided install/verify/rollback workflows, update policy, and journal over the fwupd mechanism |
| **Version** | 0.1.0 |
| **Kind** | component |
| **Category** | System |
| **Language** | rust |
| **License** | GPL-3.0-or-later |
| **Tier** | Tier 2 |
| **Provides** | firmware-manager, update-policy, firmware-journal |
| **Depends on** | SigmaOS-fwupd |

## 2. Current Status

- **Working State:** Implemented — `src/lib.rs` (`Config` parser,
  `glob_match`, `Journal` JSONL, `Runner`/`ProcOutput` abstraction,
  `Manager` delegating to the `fwupd` mechanism binary) +
  `src/main.rs` CLI (`devices`, `updates`, `check`, `install`,
  `rollback`, `history`; `--yes`, `--dry-run`, `--config`,
  `--fwupd-bin`, `--journal`).
- **Maturity:** Beta
- **Test Evidence:** 11 AAA lib tests (config parse/reject, glob,
  confirm policy, journal roundtrip incl. JSON escapes, delegation,
  failure journaling) + 3 CLI integration tests (`--help`/`--version`,
  dry-run never spawns fwupd nor writes journal, empty history);
  fmt/clippy clean; end-to-end smoke-tested against a fake `fwupd`
  script (devices passthrough, `--yes` install, interactive decline,
  journal + history output verified).
- **Next Milestone:** LVFS metadata cache / `get-updates` device
  matching against local journal, scheduled/auto-update daemon mode,
  desktop-notification hook, `.changes`-style multi-file firmware
  bundles.
- **CI Workflows:** see `.github/workflows/component-ci.yml`
- **Git State:** `main`; GitHub repo pending rate-limit cooldown at
  time of writing (committed locally).

## 3. Rules & Guidelines

### 3.1 Non-Negotiable Directives (all SigmaOS repos)

- **SigmaOS Identity Only:** no upstream distro names in shipped code/CLI/docs.
- **No Demo, No Stub:** real tested code only.
- **No Unsafe Code:** `#![forbid(unsafe_code)]` enforced.
- **GPL-3.0-or-later.**
- **Zero Hardcoded Secrets.**

### 3.2 Component-Specific Rules

- **Mechanism/policy separation:** flashing, signature verification,
  and device enumeration belong to `SigmaOS-fwupd`; this component
  only decides *when* and *how* to invoke it. Never reimplement flash
  logic here.
- **Fail-safe defaults:** `require_confirm = true` unless the device
  matches an `auto_update` glob; non-interactive stdin (EOF) always
  declines prompts; `--dry-run` must never spawn fwupd or write the
  journal.
- **Journal integrity:** entries are append-only JSONL; every mutating
  or verifying action is journaled with result `ok`/`failed` and the
  delegated stderr on failure. Malformed journal lines are skipped on
  read, never fatal.
- **Test isolation:** all process execution goes through the `Runner`
  trait; tests use `FakeRunner` or `--fwupd-bin` pointing at fixtures.
  Never flash real hardware in tests.
- **Config surface:** only `fwupd_bin`, `require_confirm`,
  `auto_update` keys; unknown keys and bad booleans are hard errors
  (fail-fast, no silent ignore).

### 3.3 Build & Test Commands

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo build
cargo test
```

### 3.4 Competitor Gap Analysis (fwupd + firmware-manager row)

| Capability | firmware-manager-class | SigmaOS-firmware-manager |
|---|---|---|
| Device enumeration | fwupdmgr device list | implemented (delegates to fwupd) |
| Signature verify | detached GPG/cab check | implemented (`check` → `--verify`) |
| Guided install | confirm + flash + journal | implemented (`install`, policy-gated) |
| Rollback | previous-version restore | implemented (`rollback`) |
| Update policy | auto-update rules | implemented (`auto_update` globs) |
| Operation journal | history/audit log | implemented (JSONL journal) |
| LVFS refresh/metadata | remote catalog | missing (next) |
| GUI/TUI frontend | GTK/QML app | missing (next) |

### 3.5 Security & Documentation Notes

- The manager never bypasses fwupd signature verification;
  `--no-signature`-style escapes are deliberately not exposed here.
- Journal lives under `$XDG_STATE_HOME/sigmaos/firmware/` (or
  `~/.local/state`); `--journal` overrides for tests/containers.
- Config resolution: `--config` > `$XDG_CONFIG_HOME/sigmaos/` >
  `~/.config/sigmaos/` > `/etc/sigmaos/firmware-manager.conf`.

## 4. Verification Checklist Before Commit

- [ ] `cargo fmt --all -- --check` clean
- [ ] `cargo clippy --all-targets --all-features -- -D warnings` clean
- [ ] `cargo test` green (AAA tests for every new path)
- [ ] `COMPONENT.toml` maturity/test_evidence updated
- [ ] `STATUS.md` / `AI-AGENT-STATUS.md` regenerated
- [ ] Commit on `main`, push `origin main` (once GitHub repo exists)

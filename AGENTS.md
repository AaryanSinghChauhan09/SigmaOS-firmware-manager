# AGENTS.md — SigmaOS-firmware-manager

## Build & Test

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

## Rules

- No unsafe code (`#![forbid(unsafe_code)]`).
- No hardcoded secrets — env vars or secret manager only.
- GPL-3.0-or-later. SigmaOS identity only; no upstream project references.
- Single `main` branch; feature branches only for work needing tests.
- Tests follow AAA pattern.
- Component manifest: `COMPONENT.toml`. Interconnect: `tools-sigmaos.sh`.
- NO DEMO & NO STUB — real working code only.

## Component notes

- User-facing firmware update manager — policy/UX layer over the
  `SigmaOS-fwupd` mechanism binary (mechanism vs policy separation:
  never reimplement flashing or signature verification here).
- `src/lib.rs`: `Config` (`fwupd_bin`, `require_confirm`,
  `auto_update` globs), `glob_match`, `Journal` (append-only JSONL),
  `Runner`/`ProcOutput` process abstraction, `Manager` (`devices`,
  `updates`, `verify`, `install`, `rollback`, `history`).
- `src/main.rs`: `sigmaos-firmware-manager` CLI — `devices`,
  `updates`, `check <file>`, `install <dev> <file>`, `rollback <dev>`,
  `history`; `--yes`, `--dry-run`, `--config`, `--fwupd-bin`,
  `--journal`.
- Fail-safe defaults: confirmation required unless device matches an
  `auto_update` glob; non-interactive stdin declines; `--dry-run`
  never spawns fwupd nor writes the journal; every mutating/verify
  action is journaled.

## Repository Skill

- Read `.agents/skills/sigmaos-firmware-manager-maintenance/SKILL.md` before changing code, tests, manifests, or documentation.
- Also load `~/.agents/skills/sigmaos-universal-component-maintenance/SKILL.md` (universal rules for all SigmaOS repos).
- Also load `~/.agents/skills/sigmaos-engineering-principles-extended/SKILL.md` (domain-specific rules).
- Also load `.agents/skills/sigmaos-debian-mint-parity/SKILL.md`, `.agents/skills/sigmaos-testing-and-verification/SKILL.md`, and `.agents/skills/sigmaos-docs-wiki-and-security/SKILL.md`.

## Debian / Mint Track (Stability & Packaging)

- [ ] Signed .deb publish into trixie-sigmaos via SigmaOS-pkgs-deb/scripts/publish-deb.sh
- [ ] Installed-system verification on clean trixie: apt install sigmaos-firmware-manager
- [ ] Output byte-identical to Debian reference implementation on trixie

Maintenance & R&D (Debian-like stability):

- Track Debian stable releases and backport safe semantics compatible with SigmaOS identity.
- Maintain a compatibility matrix: every flag/option vs. Debian reference behavior.
- Regression watch: run differential tests on every Debian point release in CI; record results in wiki/Regression-matrix.md.

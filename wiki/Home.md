# SigmaOS-firmware-manager

User-facing firmware update manager — guided install/verify/rollback workflows, update policy, and journal over the fwupd mechanism

**Status:** Beta · stability `beta` · rust · GPL-3.0-or-later

## Component Contract

- **Provides:** `firmware-manager`, `update-policy`, `firmware-journal`
- **Depends on:** `SigmaOS-fwupd`
- **Test evidence:** `11 AAA lib tests + 3 CLI integration tests; fmt/clippy clean; e2e smoke-tested against fake fwupd (delegation, confirm policy, journal, history)`
- **Next milestone:** LVFS metadata cache / get-updates matching, scheduled auto-update mode, desktop notification hook

## Overview

User-facing firmware update manager for SigmaOS — guided
install/verify/rollback workflows, per-device update policy, and an
operation journal layered over the `SigmaOS-fwupd` mechanism.

Mechanism/policy separation: `SigmaOS-fwupd` owns device enumeration,
firmware parsing, signature verification, atomic flash, and rollback.
This component owns *when* and *how* those operations run —
confirmation policy, auto-update globs, dry-run safety, and an
append-only JSONL audit journal.

## CLI

```sh
sigmaos-firmware-manager devices              # list firmware devices
sigmaos-firmware-manager updates              # check for updates
sigmaos-firmware-manager check <file>         # verify firmware signature
sigmaos-firmware-manager install <dev> <file> # guided install (journaled)
sigmaos-firmware-manager rollback <dev>       # guided rollback (journaled)
sigmaos-firmware-manager history              # show operation journal
```

Options: `-y/--yes` (skip prompts), `--dry-run` (never spawns fwupd,
never writes the journal), `--config <path>`, `--fwupd-bin <path>`,
`--journal <path>`.

## Configuration

`firmware-manager.conf` (`key = value`, `#`/`;` comments):

```ini
fwupd_bin = /usr/bin/fwupd
require_confirm = yes
auto_update = nvme* usb:*
```

Search order: `--config` → `$XDG_CONFIG_HOME/sigmaos/` →
`~/.config/sigmaos/` → `/etc/sigmaos/firmware-manager.conf`.
Devices matching an `auto_update` glob skip the interactive prompt;
all operations are still journaled and signature checks still apply.

## Journal

Append-only JSONL at
`$XDG_STATE_HOME/sigmaos/firmware/journal.jsonl`
(`~/.local/state` fallback). Records `{ts, action, device, file,
result, detail}` for every `install`/`rollback`/`verify`.

## Development

```sh
cargo build
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

See `AGENTS.md` and `.agents/skills/sigmaos-firmware-manager-maintenance/SKILL.md`.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector & registry
- [SigmaOS-meta](https://github.com/AaryanSinghChauhan09/SigmaOS-meta) — fleet status & agent guide
- [SigmaOS-ISO](https://github.com/AaryanSinghChauhan09/SigmaOS-ISO) — bootable images + installers

## Depends on

- [SigmaOS-fwupd](https://github.com/AaryanSinghChauhan09/SigmaOS-fwupd) — declared dependency

## Links

- [Repository](https://github.com/AaryanSinghChauhan09/SigmaOS-firmware-manager)
- [README](../README.md) · [AGENTS](../AGENTS.md) · [COMPONENT.toml](../COMPONENT.toml)
- [SigmaOS Fleet Registry](https://github.com/AaryanSinghChauhan09/SigmaOS)
- [SigmaOS Documentation](https://github.com/AaryanSinghChauhan09/SigmaOS/wiki)

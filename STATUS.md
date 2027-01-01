# SigmaOS-firmware-manager — Status, Connections & AI Agent Rules

> **Last Inspected:** 2026-12-25 · **License:** `GPL-3.0-or-later` · **Maturity:** `Beta`

## 1. Current Working Status

- **Description:** User-facing firmware update manager — guided install/verify/rollback workflows, update policy, and journal over the fwupd mechanism
- **Category / Domain:** `system` (Kernel, Bootloader & Hardware Abstraction)
- **Primary Language:** `Rust` · **Source Files:** 2 (1029 non-empty LOC) · **Dedicated Test Files:** 1
- **Rust Safety Guard (`#![forbid(unsafe_code)]`):** Yes

## 2. Connections

- **Provides:** `firmware-manager`, `update-policy`, `firmware-journal`
- **Depends On:** `SigmaOS-fwupd`

## 3. AI Agent Rules & Competitor Parity

- Read `.agents/skills/sigmaos-firmware-manager-maintenance/SKILL.md` before making changes.
- **Comparable Open-Source OS Benchmarks:** Arch/Linux LTS & hardened kernels, FreeBSD/OpenBSD kernel isolation, Redox/seL4 capability microkernel & Tock capsule patterns, systemd-boot/GRUB/Limine.
- Follow SigmaOS engineering standards: no stubs, SigmaOS identity only, single `main` branch, zero hardcoded secrets, AAA + FIRST tests.

<!-- sigmaos-whats-next:begin -->

## What's next

- **Declared maturity:** `Beta`
- **Next milestone:** LVFS metadata cache / get-updates matching, scheduled auto-update mode, desktop notification hook
- **Test evidence:** 11 AAA lib tests + 3 CLI integration tests; fmt/clippy clean; e2e smoke-tested against fake fwupd (delegation, confirm policy, journal, history)
- Declared next milestone: LVFS metadata cache / get-updates matching, scheduled auto-update mode, desktop notification hook
- Harden edge cases, extend differential tests against the reference behavior, and wire the component into the ISO image / dependent suites.
- Agent entry points: `AGENTS.md` (rules), `STATUS.md` (current state + fleet connections), `COMPONENT.toml` (contract), `wiki/` (full docs).

<!-- sigmaos-whats-next:end -->

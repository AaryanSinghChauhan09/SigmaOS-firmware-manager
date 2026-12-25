# SigmaOS-firmware-manager

User-facing firmware update manager — guided install/verify/rollback workflows, update policy, and journal over the fwupd mechanism

## Overview

`SigmaOS-firmware-manager` is a SigmaOS component repository (tier 2, Beta maturity).
It follows the fleet-wide engineering principles: single responsibility,
fail-fast errors, secure defaults, AAA-tested code, and SigmaOS identity
only.

## Component Contract

See `COMPONENT.toml` for the machine-readable contract (`provides`,
`depends_on`, maturity). See `AGENTS.md` for agent/contributor rules.

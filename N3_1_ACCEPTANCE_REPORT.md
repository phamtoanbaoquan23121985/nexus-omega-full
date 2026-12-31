# Phase N3.1 — Acceptance Report

**Date:** 2026-12-31

## Completion Flags
- **N3.1 IMPLEMENTED:** **YES**
- **N3.1 TESTED ON CURRENT HOST (Env A):** **YES** (`N3.1-AT10` PASS; `AT01..AT09` ignored)
- **N3.1 TESTED ON DELEGATED CGROUP HOST (Env B):** **NO**
- **N3.1 ACCEPTED:** **NO** (pending Environment B run)

## Acceptance Matrix

| Test ID | Criteria | Env A (Current Host) | Env B (Delegated Host) |
|---|---|---|---|
| N3.1-AT01 | Memory hard limit (`memory.max`) | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT02 | Memory high pressure (`memory.high`) | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT03 | OOM event detection (`memory.events`) | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT04 | CPU quota enforcement (`cpu.max`) | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT05 | CPU throttling verification (`cpu.stat`) | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT06 | PID maximum enforcement (`pids.max`) | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT07 | PID event verification (`pids.events`) | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT08 | Concurrent CIU resource isolation | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT09 | Cgroup cleanup | IGNORED (NOT TESTED) | NOT TESTED |
| N3.1-AT10 | Delegation unavailable — fail-closed | **PASS** | NOT TESTED |

## Policy Note
SIMD/GPU integration through CIU remains **locked / fail-closed** until `N3.1` (on a delegated cgroups v2 host) and `TERNiS-24` Acceptance both pass.

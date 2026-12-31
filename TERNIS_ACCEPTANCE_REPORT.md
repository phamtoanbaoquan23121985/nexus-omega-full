# TERNIS-24 Phase X1 Acceptance Report — NEXUS Ω v0.4

**Date:** 2026-12-31  
**CI Status:** **ZERO-WARNING CI VERIFIED**  
**Phase X1 Status:** **NOT YET FULLY ACCEPTED** (see items 5 & 7 below)

## Acceptance Matrix (X1-AT01 .. X1-AT08)

| ID | Requirement | Test | Status | Evidence & Honest Limits |
|---|---|---|---|---|
| X1-AT01 | Model digest verification | `x1_at01_invalid_model_digest` | **PASS** | Rejects SHA-256 mismatch and malformed digest prefix (`md5:...`). |
| X1-AT02 | Compact encoding validation | `x1_at02_invalid_compact_state` | **PASS** | Rejects all invalid State IDs `24..=31`. |
| X1-AT03 | Native encoding validation | `x1_at03_invalid_native_encoding` | **PASS** | Rejects POS `6/7` and non-zero reserved bits. |
| X1-AT04 | Unsupported backend fail-closed | `x1_at04_unsupported_simd_gpu_backend` | **PASS** | Rejects `avx2` and `neon` until Phase X1.7; allows only `auto`/`scalar` → `scalar`. |
| X1-AT05 | Actual peak-memory enforcement | `x1_at05_memory_limit_enforcement` | **NOT TESTED (kernel cgroup)** | 6-component `MemoryBreakdown` sum and config budget checks (`total <= compute.maxMemory <= ciu.resources.memory.limit`) **PASS**. Kernel-level cgroups v2 OOM enforcement is **NOT TESTED** until Phase N3. |
| X1-AT06 | Numerical correctness vs independent dense reference | `x1_at06_numerical_correctness_and_scale_semantics` | **PASS** | Exact match across scales `+`, `-`, `0`, `1e-30`, `1e20`; rejects `NaN`, `+Inf`, `-Inf`; safe on `i32::MIN`; Compact == Native == Dense. |
| X1-AT07 | Real CIU process isolation | `x1_at07_process_isolation_boundary` | **NOT TESTED (kernel namespaces/seccomp)** | User-space child process `ulimit -f 0` boundary check **PASS** (cannot write file, clean exit). Full Linux namespaces / cgroups v2 / seccomp isolation via `nexus-exec` is **NOT TESTED** until Phase N3. |
| X1-AT08 | Execution receipt verification & tamper detection | `x1_at08_execution_receipt_verification_and_reproducibility` | **PASS** | Verifies `ciu_identity`, `model_digest`, `execution_contract_digest`, `output_digest`, `result_status == "ok"`, `receipt_digest` integrity hash (distinct from digital signature), tamper detection, and reproducibility. |

## Recommendation

- **SIMD/GPU through CIU (`X1.7`)** remains **locked / fail-closed** until items 5 and 7 are verified under real kernel cgroups v2 and namespaces/seccomp in **Phase N3**.

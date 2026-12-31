# Changelog

## v0.4 (Phase X1 Remediation)
- **Memory Accounting (`runtime/ternis-adapter/src/resource.rs`)**: Replaced single-value estimate with 6-component `MemoryBreakdown` (`model_bytes`, `decoded_bytes`, `activation_bytes`, `output_bytes`, `workspace_bytes`, `metadata_bytes`) enforced against both `compute.maxMemory` and `ciu.resources.memory.limit`.
- **Scale Validation (`runtime/ternis-adapter/src/executor.rs`, `lib.rs`)**: Added fail-closed rejection for non-finite scales (`NaN`, `+Inf`, `-Inf`).
- **Execution Receipt (`runtime/ternis-adapter/src/receipt.rs`)**: Added `execution_contract_digest`, `output_digest`, `result_status`, and `memory_breakdown`. Documented that `receipt_digest` is a SHA-256 integrity hash (distinct from a digital signature).
- **Acceptance Tests (`runtime/ternis-adapter/tests/acceptance.rs`)**: Added dedicated tests `X1-AT01` through `X1-AT08`, including `x1_at07_process_isolation_boundary` and `x1_at08_execution_receipt_verification_and_reproducibility`.

## v0.3 (Phase X1 Clean Architecture)
- Reverted temporary `ExecutionType::Ternis24`.
- Added `ComputeWorkload` contract (`engine`, `formatVersion`, `modelDigest`, `encoding`, `backend`, `scaleFormat`, `maxMemory`, `deterministic`) to `Ciu` and `ExecutionSpec` in `runtime/ciu-spec`, preserving exact backward-compatible identity hashes for existing CIUs without `compute`.
- Added `runtime/ternis-adapter` crate (Scalar-only, fail-closed for SIMD/GPU).

## v0.2 (TERNIS-24 Upgrade + N1/N2 Unlock)
- Added root `Cargo.toml` for `nexus-omega-full`, fixed `nexus-exec` path dependency, and derived `Default` for `NetworkMode` and `RestartPolicy`.
- Synced upgraded `compute/ternis-24` with fast 40-bit chunked Compact decoder, `compact_to_native` LUT, `Avx2Kernel` / `NeonKernel`, zero-allocation `dot_compact_fused_i64`, per-channel GEMM scalar reference, and Gate C benchmark suite.

## v0.1
- Initial unified package combining NEXUS Ω skeletons and TERNIS-24 v0.1.

# Worker D Handoff — Phase D: Compute Integration (TERNIS-24, Gate G10)

## 1. Observation
- Inspected `runtime/execution/src/adapters/ternis.rs` (contained `TernisInstance` implementing `ExecutionInstance`), `runtime/execution/src/core/ues.rs` (`ComputeBackend` trait), `runtime/execution/src/core/proof.rs` (`ExecutionProof`, `ControlState`, `ControlEvidence`, `PROOF_SCHEMA_VERSION`), `runtime/execution/src/core/capability.rs`, `runtime/execution/src/core/manifest.rs`, `runtime/execution/src/core/identity.rs`, and `runtime/ternis-adapter/src/receipt.rs`.
- `InstanceId` is a tuple struct `pub struct InstanceId(pub String)` (confirmed by compiler error E0599 on initial build and fixed to `InstanceId("ternis-24".to_string())`).

## 2. Logic Chain
1. Preserved `TernisInstance` and its `ExecutionInstance` implementation in `runtime/execution/src/adapters/ternis.rs` untouched so all N4 tests (`n4_at13_native_and_ternis_shared_contract`, `n4_at14_unsupported_backend_behavior`) continue to pass.
2. Added `TernisComputeBackend` implementing `crate::core::ues::ComputeBackend`:
   - `name() -> "ternis-24"`, `contract_version() -> "ternis24/0.1"`.
   - `capabilities()` reports process isolation controls (`pid_isolation`, `net_isolation`, `fs_isolation`, `syscall_filter`, `pid_limit`), `cpu_limit`, and `gpu_limit` as `ResourceEnforcement::Unsupported`, `memory_limit` as `Enforced`, and `resource_controller` as `Verified` (scalar-only; SIMD/AVX2/GPU unsupported/fail-closed).
   - `submit()` rejects unsupported backend hints (`avx2`, `gpu`, etc.) fail-closed, parses the CIU compute contract (`inputs["ciu.json"]` or `compute_contract`), executes `ternis_adapter::execute_scalar`, and returns an `ExecutionResult` with real peak memory/elapsed accounting.
3. Added `receipt_to_proof(receipt, identity, requested_policy, resource_limits) -> ExecutionProof` converting a TERNIS-24 `ExecutionReceipt` + `ExecutionIdentity` into a structured JSON-serializable `ExecutionProof` that explicitly records all six distinct `ControlState` values (`Requested`, `Supported`, `Configured`, `Enforced`, `Verified`, `Observed`).
4. Added `runtime/execution/tests/ternis_compute_backend.rs` with 3 targeted tests covering honest capability reporting, real scalar execution + `ExecutionProof` JSON round-trip, and fail-closed rejection of `avx2`/`gpu`.

## 3. Caveats
- No changes made outside `runtime/execution/src/adapters/ternis.rs` and `runtime/execution/tests/ternis_compute_backend.rs`.
- No `git commit` run (per dispatch instructions).
- 4 pre-existing Linux cgroup v2 tests in `n4_r2_hardening.rs` (3) and `n4_r3_lifecycle.rs` (1) remain ignored on this host (requires delegated cgroup v2).

## 4. Conclusion
Phase D (TERNIS-24 `ComputeBackend` integration and `receipt_to_proof` conversion) is complete and verified.

### Files Modified / Created
- `runtime/execution/src/adapters/ternis.rs` (modified)
- `runtime/execution/tests/ternis_compute_backend.rs` (created)

## 5. Verification Method
Run in `/home/antigravity/nexus-omega-full`:
```bash
cargo fmt --all && cargo clippy -p execution --all-targets --all-features -- -D warnings && cargo test -p execution
```
Observed result (exit code 0):
- `clippy`: clean (`-D warnings`)
- `backends_conformance.rs`: 6 passed; 0 failed
- `core_contract.rs`: 7 passed; 0 failed
- `n4_acceptance.rs`: 14 passed; 0 failed
- `n4_r2_hardening.rs`: 8 passed; 0 failed; 3 ignored
- `n4_r3_lifecycle.rs`: 16 passed; 0 failed; 1 ignored
- `ternis_compute_backend.rs`: 3 passed; 0 failed

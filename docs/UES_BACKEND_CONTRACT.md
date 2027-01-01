# UES Backend Contract (Phase N5-C)

Every execution backend implements `PlatformBackend` (`runtime/execution/src/core/backend.rs`):
- `name(&self) -> &'static str`
- `capabilities(&self) -> BackendCapabilities` (strictly OS-agnostic)
- `validate(&self, req: &SpawnRequest) -> Result<()>` (fail-closed)
- `spawn(&self, req: SpawnRequest) -> Result<Box<dyn ExecutionInstance>>`

## Honest Capability Reporting
- Backends MUST NOT report `Enforced` or `Verified` for controls that are not actively probed and enforced on the current host.
- Unsupported runtimes (`OCIBackend` without `runc`, `WASMBackend` without `wasmtime`/`wasmer`, `WindowsBackend`/`MacOSBackend` on Linux) MUST return `ResourceEnforcement::Unsupported` and reject execution fail-closed.
- `ComputeBackend` (e.g., TERNIS-24) is distinct from process execution backends.

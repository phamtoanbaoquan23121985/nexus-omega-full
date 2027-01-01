# OCI / `OCIBackend` Verification Against Real `/usr/bin/runc`

## Scope

This document records the real host verification of `runtime/oci` and `OCIBackend` (`runtime/execution/src/backends/oci.rs`) against `/usr/bin/runc` on Environment A.

Rules followed:
- Zero mocks, zero fake metrics, zero fabricated security guarantees.
- Blocked or unimplemented capabilities are reported honestly as `BLOCKED` (never `PASS`).
- Zero `#[ignore]` tests.

## Host Metadata

| Property | Value |
|---|---|
| OS / Kernel | Linux 6.18.65, x86_64, 4 CPU cores |
| User | `uid=1001(antigravity) gid=1001(antigravity) groups=1001(antigravity),27(sudo),990(docker)` |
| Effective Capabilities | `CapEff: 0000000000000000` (unprivileged) |
| Cgroup v2 Root | `dr-xr-xr-x 10 root root 0 Dec 31 06:11 /sys/fs/cgroup` (`cgroup2fs`, read-only for `uid=1001`) |
| Runtime Binary | `/usr/bin/runc` (`runc version 1.5.3`) |

## Real Host Probes (Verbatim)

### `/usr/bin/runc --version`
```text
runc version 1.5.3
commit: v1.5.3-0-g46365c62
spec: 1.3.0
go: go1.27.4
libseccomp: 2.5.5
EXIT=0
```

### `/usr/bin/runc --root <tempdir> list` (existing empty temp dir)
```text
ID          PID         STATUS      BUNDLE      CREATED     OWNER
EXIT=0
```

### `/usr/bin/runc --root <tempdir>/root list` (nonexistent directory)
```text
time="2027-01-01T04:36:52Z" level=error msg="open /tmp/tmp.z8CiZ8B6vc/root: no such file or directory"
EXIT=1
```

### `/usr/bin/runc spec --rootless` (first 40 lines of generated `config.json`)
```json
{
	"ociVersion": "1.3.0",
	"process": {
		"terminal": true,
		"user": {
			"uid": 0,
			"gid": 0
		},
		"args": [
			"sh"
		],
		"env": [
			"PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
			"TERM=xterm"
		],
		"cwd": "/",
		"capabilities": {
			"bounding": [
				"CAP_AUDIT_WRITE",
				"CAP_KILL",
				"CAP_NET_BIND_SERVICE"
			],
			"effective": [
				"CAP_AUDIT_WRITE",
				"CAP_KILL",
				"CAP_NET_BIND_SERVICE"
			],
			"permitted": [
				"CAP_AUDIT_WRITE",
				"CAP_KILL",
				"CAP_NET_BIND_SERVICE"
			]
		},
		"rlimits": [
			{
				"type": "RLIMIT_NOFILE",
				"hard": 1024,
				"soft": 1024
			}
		],
```
```text
EXIT=0
```

### `id`
```text
uid=1001(antigravity) gid=1001(antigravity) groups=1001(antigravity),27(sudo),990(docker)
EXIT=0
```

### `grep Cap /proc/self/status`
```text
CapInh:	0000000000000000
CapPrm:	0000000000000000
CapEff:	0000000000000000
CapBnd:	000001ffffffffff
CapAmb:	0000000000000000
EXIT=0
```

### `ls -ld /sys/fs/cgroup`
```text
dr-xr-xr-x 10 root root 0 Dec 31 06:11 /sys/fs/cgroup
EXIT=0
```

## Automated Test Results

Command:
```bash
cargo fmt --all && cargo test -p oci && cargo test -p execution --test backends_conformance
```

Exit code: `0` (0 errors, 0 warnings).

### `oci` unit tests
```text
running 10 tests
test tests::oci_cwd_inside_rootfs_resolved ... ok
test tests::oci_empty_args_fails ... ok
test tests::oci_cwd_escape_fails ... ok
test tests::oci_env_bad_format_fails ... ok
test tests::oci_missing_rootfs_fails ... ok
test tests::oci_missing_config_fails ... ok
test tests::oci_malformed_json_fails ... ok
test tests::oci_unknown_namespace_fails ... ok
test tests::oci_valid_bundle ... ok
test tests::oci_namespace_flags_map_and_reject_unsupported ... ok

test result: ok. 10 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

### `execution::backends_conformance` integration tests
```text
running 8 tests
test macos_backend_reports_unsupported_and_fails_closed ... ok
test oci_backend_missing_binary_reports_unsupported_and_fails_closed ... ok
test oci_backend_creates_valid_bundle_and_config_json ... ok
test oci_backend_bundle_emits_namespaces_rejected_by_oci_namespace_flags ... ok
test wasm_backend_reports_unsupported_and_fails_closed ... ok
test oci_backend_with_explicit_runc_binary_reports_best_effort ... ok
test oci_backend_discovery_reports_honest_capabilities ... ok
test real_runc_list_with_temp_root_exits_zero ... ok

test result: ok. 8 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
```

## Status Matrix

| Check | Status | Notes |
|---|---|---|
| `OCIBackend::discover()` / `with_binary("/usr/bin/runc")` | `PASS` | Discovers `runc 1.5.3` with `libseccomp: 2.5.5`; reports honest `BestEffort` capabilities (never `Verified`). |
| `OCIBackend::create_bundle()` config generation | `PASS` | Generates OCI `1.0.2` `config.json` with `rootfs`, `noNewPrivileges`, `rlimits`, and `linux.resources`. |
| Namespace contract check (`mount`/`ipc`/`uts` emitted, no `user` ns) | `PASS` | Verified directly in `config.json`; `runtime/oci::namespace_flags()` rejects `mount`/`ipc`/`uts` fail-closed. |
| Real `/usr/bin/runc --root <tempdir> list` | `PASS` | Exits `0` with table header `ID PID STATUS BUNDLE CREATED OWNER`. |
| Real `/usr/bin/runc spec --rootless` | `PASS` | Exits `0`, emits OCI `1.3.0` rootless spec. |
| `OCIBackend::spawn()` end-to-end execution | `BLOCKED` | Unimplemented by design; returns `ExecutionError::UnsupportedCapability`. |
| Privileged `runc run` | `BLOCKED` | Host process is unprivileged (`uid=1001`, `CapEff=0000000000000000`). `OCIBackend::create_bundle()` does not emit a `user` namespace (`uidMappings`/`gidMappings`). |
| Cgroup v2 resource enforcement via `runc` | `BLOCKED` | `/sys/fs/cgroup` is `dr-xr-xr-x root:root` (read-only `cgroup2fs` for `uid=1001`, no delegated cgroup v2 subtree). |

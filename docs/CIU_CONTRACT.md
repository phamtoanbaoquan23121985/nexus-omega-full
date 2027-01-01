# CIU Contract (Phase N5-C)

The **Computational Isolation Unit (CIU)** is the fundamental workload boundary in NEXUS Ω (`runtime/execution/src/core/`).

## Lifecycle State Machine
Legal transitions:
- `Created` → `Running` | `Failed`
- `Running` → `Stopped` | `Failed`
- `Stopped` → `Destroyed`
- `Failed` → `Destroyed`

`Destroyed` is terminal and must only be entered after process/cgroup cleanup succeeds.

## Resource Semantics
| Field | Enforcement Mechanism (Linux) |
| :--- | :--- |
| `memory_max_bytes` | `RLIMIT_AS` (virtual address space) |
| `hard_memory_max_bytes` | cgroup v2 `memory.max` (requires `resource_controller`) |
| `cpu_time_seconds` | `RLIMIT_CPU` (CPU time limit) |
| `cpu_quota_us` + `cpu_period_us` | cgroup v2 `cpu.max` (requires both > 0 and `resource_controller`) |
| `pids_max` | cgroup v2 `pids.max` (requires `resource_controller`) |
| `gpu_memory_bytes` | `gpu_limit` (currently `Unsupported` / fail-closed) |

Schema: [`schemas/ciu.schema.json`](../schemas/ciu.schema.json)

# HELLGATE Acceptance Matrix (Phase N5-B)

| Test ID | Control / Adversarial Scenario | Status (Env A) |
| :--- | :--- | :--- |
| `HG-AT01` | Strict tier rejected when required isolation is unsupported | PASS |
| `HG-AT02` | `NoNewPrivs` active on spawned child workload | PASS |
| `HG-AT03` | `SIGTERM`-ignoring descendant killed via escalation | PASS |
| `HG-AT04` | `resource_controller` rejects delegated budgets when read-only | PASS |
| `HG-AT05` | GPU budget rejected fail-closed | PASS |
| `HG-AT06` | Incomplete or zero CPU quota rejected before spawn | PASS |
| `HG-AT07` | Delegated cgroups v2 `cgroup.kill` / `memory.max` / `pids.max` | BLOCKED (Env B required) |

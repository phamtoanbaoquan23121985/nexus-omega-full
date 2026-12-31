# CIU Specification v0.1

**Status**: Architecture Freeze  
**Project**: NEXUS Ω — Post-Docker Execution Engine

## 1. Design Goals

- **Reproducible**: Same CIU → same Identity → same behaviour (under declared kernel/hardware constraints)
- **Fail-closed**: Isolation and security settings that cannot be applied → execution is refused
- **Rootless-first**: Default path does not require real root
- **Daemonless**: No central long-lived daemon required to run a CIU
- **Content-addressed Identity**: Identity is derived only from the parts that affect execution

## 2. Identity Rules (Locked)

```
Identity = SHA-256( Canonical JSON of Execution Specification )
```

### Included in Identity (Execution Specification)
- `execution` (type, executable, args, env, workingDir, user, terminal)
- `isolation` (namespaces, seccomp, landlock, capabilities, noNewPrivileges, maskedPaths, readonlyPaths)
- `resources`
- `filesystem`
- `networking`
- `lifecycle`

### Explicitly Excluded from Identity
- `identity.name`
- `identity.labels`
- `identity.signature`
- `integrity.signature` (the outer signature)

This guarantees that renaming or labelling a CIU does not change its cryptographic identity.

## 3. Canonical Serialization

- Use deterministic key ordering (BTreeMap / sorted keys)
- No insignificant whitespace
- Only the Execution Specification portion is hashed

## 4. Execution Pipeline (Locked Order)

```
CIU JSON
  → Schema Validation
  → Canonical Serialization
  → Identity Calculation
  → Kernel Compatibility Check
  → Security Preflight
  → Resource Preparation
  → Namespace Creation
  → Filesystem Preparation
  → Security Enforcement          ← must succeed before any workload code runs
  → Direct Exec
  → pidfd Supervision
  → Resource Accounting
  → Reclamation
```

If any isolation or security step fails, the workload must never start.

## 5. Minimal CLI Surface (v0.1)

```bash
nexus-exec validate <file.ciu.json>
nexus-exec inspect  <file.ciu.json>
nexus-exec hash     <file.ciu.json>
nexus-exec run      <file.ciu.json>
nexus-exec status
nexus-exec logs     <ciu-id>
nexus-exec stop     <ciu-id>
```

No Docker, containerd, or runc in the execution path.

## 6. Out of Scope for v0.1

- DREAM predictive engine
- GPU virtualization
- MicroVM backend
- Distributed execution
- Kubernetes integration
- Remote content graph

These will attach to the Universal Execution Substrate later without breaking the CIU contract.

## 7. Acceptance Criteria (Security first)

| Test              | Pass Condition                                      |
|-------------------|-----------------------------------------------------|
| Validation        | Invalid specs are rejected                          |
| Identity          | Same input → same digest                            |
| Namespace         | Workload cannot see host namespaces                 |
| Filesystem        | Cannot access paths outside policy                  |
| Seccomp           | Forbidden syscalls are denied                       |
| Landlock          | Paths outside rules are inaccessible                |
| Resources         | cgroups limits are enforced                         |
| Process           | Exit code and status are correctly observed         |
| Rootless          | Works without real root when profile allows         |
| Recovery          | Child processes handled according to policy on supervisor failure |

Security tests must pass before any performance claims are made.

# NEXUS Ω Global Test Fleet — Architecture and Onboarding

Status: DESIGN BASELINE / NOT YET CONNECTED TO ANY EXTERNAL MACHINE
Base commit: 22246a450b6adb18c253f048f25c3839b2bf6a97
Target branch: feature/global-runner-federation

## 1. Objective

Build a consent-based, auditable fleet of real machines for NEXUS Ω build, compatibility, security, and performance verification. GitHub is the source-control and CI orchestration entry point; it is not a global machine-discovery service and does not grant access to arbitrary computers.

The fleet has two distinct execution sources:

1. GitHub-hosted runners: fresh GitHub-managed virtual machines selected by workflow labels. Use these for repeatable baseline CI across supported operating systems and architectures.
2. NEXUS-authorized self-hosted nodes: machines whose owners explicitly install and register a runner or, in a later phase, the NEXUS node agent. Use these only for hardware- or kernel-specific tests that hosted runners cannot prove.

Never describe a machine as connected until GitHub reports its runner online and a successful attested test job has executed on it.

## 2. Fleet topology

```text
GitHub repository
  └── GitHub Actions workflows
       ├── Hosted runner matrix
       │    ├── Linux x64 / ARM64
       │    ├── Windows x64 / ARM64 (where available)
       │    └── macOS ARM64 / Intel (where available)
       └── Restricted self-hosted runner groups
            ├── Linux delegated-cgroup-v2 lab
            ├── Windows isolation lab
            ├── GPU/CUDA lab
            ├── OCI/WASM lab
            └── MicroVM/KVM lab

NEXUS Ω Control Plane (future phase)
  └── authenticated node registry, capability claims, leases,
      policy enforcement, execution records and revocation
```

GitHub Actions runners are CI workers, not automatically NEXUS execution nodes. A future NEXUS node agent must use a separate authenticated protocol and must never inherit GitHub runner credentials as its identity.

## 3. Trust and admission model

- Only machines explicitly controlled by the project owner or a consenting operator may join the self-hosted fleet.
- No internet-wide scanning, implicit enrollment, or use of third-party machines without permission.
- Do not attach self-hosted runners to workflows that execute untrusted fork pull-request code.
- Keep self-hosted runner groups restricted to approved repositories and trusted branches.
- Prefer ephemeral or just-in-time runners; one job per runner, then destroy/reimage the worker.
- Do not place long-lived deployment credentials, signing keys, personal tokens, or production secrets on test runners.
- Use minimum workflow token permissions, pin third-party actions to immutable commit SHAs, and isolate artifact handling.
- Treat runner labels as routing hints, not proof of hardware or security capability.
- Verify capabilities at job runtime and upload signed, machine-readable evidence.
- Provide an immediate revocation path for a compromised or retired node.

## 4. Node identity and evidence

Each enrolled node must have:

- Stable random node ID (not hostname or public IP as identity).
- Operator/owner approval record.
- OS, kernel, architecture, CPU and memory inventory.
- GPU and driver inventory where relevant.
- Runtime/toolchain versions.
- Runner version and ephemeral/persistent mode.
- Last-seen time and health state.
- Capability probe results with probe version and timestamp.
- Test job IDs and immutable artifact references.

Do not collect secrets, user files, unrelated environment variables, or unnecessary personal data.

Evidence states:

- DISCOVERED: visible in a GitHub inventory or supplied by operator; not trusted.
- REGISTERED: owner-approved registration exists.
- ONLINE: GitHub reports the runner online.
- CAPABILITY_VERIFIED: required runtime probe completed on that node.
- TEST_VERIFIED: named test passed on that node and evidence was retained.
- QUARANTINED: node is blocked pending investigation.
- REVOKED: node is no longer authorized.

## 5. Test tiers

### Tier A — GitHub-hosted baseline

Use hosted runners for reproducible cross-platform build and test coverage. The current workflow only runs `scripts/ci_gate.sh` on `ubuntu-latest`; expand coverage only after the script and workspace are made portable for each target OS.

### Tier B — Authorized self-hosted integration

Use restricted, ephemeral self-hosted runners for tests requiring:

- Writable delegated cgroups v2.
- Windows-specific Job Object and token behavior.
- Real GPU/CUDA devices.
- KVM/Firecracker or other MicroVM facilities.
- Hardware-specific performance measurements.

A test that lacks its required hardware or privilege must report BLOCKED, not PASS.

### Tier C — NEXUS node execution (future)

Implement a separate node agent and Control Plane protocol. The agent must authenticate using short-lived credentials, accept only signed workload leases, enforce local policy, return bounded evidence, and support revocation. Do not tunnel arbitrary shell access through GitHub Actions.

## 6. Enrollment procedure

1. Operator confirms ownership/control and authorizes the machine for the named repository or organization.
2. Administrator creates a restricted runner group and limits repository access.
3. Generate a short-lived registration/JIT configuration through GitHub's supported runner management API or UI. Never commit registration tokens or JIT configuration.
4. Install the official runner on the operator-controlled machine.
5. Register it with minimal labels that describe the intended test class, e.g. `nexus-linux-cgroupv2`, `nexus-windows-isolation`, `nexus-gpu-cuda`.
6. Run a non-secret inventory probe and verify the runner is online.
7. Execute a harmless smoke test and retain the run ID plus evidence artifact.
8. Execute the relevant NEXUS integration test only after preflight checks pass.
9. After the job, de-register and wipe/reimage ephemeral workers.
10. Revoke and quarantine nodes that fail integrity or capability checks.

The project must not publish a self-hosted runner registration token in documentation, issues, workflow logs, chat, or source control.

## 7. Workflow security requirements

- Pull-request workflows from forks run only on GitHub-hosted runners.
- Self-hosted jobs require trusted branch/event conditions and restricted runner groups.
- Use `permissions: contents: read` by default.
- Do not use `pull_request_target` to check out or execute untrusted PR code.
- Pin actions to full commit SHAs.
- Set job timeouts and concurrency groups.
- Upload test evidence even on failure, without uploading secrets or raw sensitive host state.
- Separate build/test jobs from signing/release jobs.
- Never run arbitrary user-provided scripts on persistent self-hosted machines.

## 8. Initial implementation sequence

1. Keep the existing Ubuntu quality gate unchanged as the known baseline.
2. Add a hosted-runner compatibility matrix after verifying each target's build commands.
3. Add a manual, restricted self-hosted workflow for trusted branches only.
4. Add node inventory and capability-probe artifacts.
5. Add dedicated delegated-cgroup-v2, Windows, GPU, OCI/WASM and MicroVM runner labels as operators enroll suitable machines.
6. Add fleet status reporting based on actual GitHub runner and workflow API results.
7. Later, implement the independent NEXUS node agent and authenticated Control Plane registration.

## 9. Acceptance criteria

A fleet integration is not accepted merely because a workflow YAML file exists.

For each runner class, retain:

- GitHub runner ID/name and runner group (never expose registration secrets).
- OS, architecture, kernel/runtime versions from the actual job.
- Workflow run ID, job ID, commit SHA and timestamp.
- Capability probe output.
- Test command and exit status.
- Raw test summary and artifact digest.
- Cleanup/de-registration evidence for ephemeral workers.

Global fleet status must report actual counts by state and class. If no eligible machine is connected, report zero. Never infer worldwide machine availability from GitHub's public runner catalog.

## 10. Current baseline facts

- Repository branch baseline: `feature/global-runner-federation`.
- Baseline commit: `22246a450b6adb18c253f048f25c3839b2bf6a97`.
- Existing workflow: `.github/workflows/ci.yml`.
- Existing workflow runs `bash scripts/ci_gate.sh` on `ubuntu-latest` for push and pull request events.
- No evidence in this design document that any external self-hosted machine is enrolled or online.
- Prior project blocker: remote GitHub Actions execution was reported as blocked by billing. Re-check actual repository Actions status before treating hosted CI as available.

## 11. References

- GitHub self-hosted runner requirements and autoscaling: https://docs.github.com/en/actions/reference/runners/self-hosted-runners
- Adding self-hosted runners: https://docs.github.com/en/actions/how-tos/manage-runners/self-hosted-runners/add-runners
- Secure use of GitHub Actions: https://docs.github.com/en/actions/reference/security/secure-use
- GitHub-hosted runners: https://docs.github.com/en/actions/concepts/runners/github-hosted-runners
- Runner scale sets: https://docs.github.com/en/actions/concepts/runners/runner-scale-sets

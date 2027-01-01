## 2026-12-31T10:16:51Z
You are the Project Orchestrator for NEXUS Ω Mission N5 (Production Hardening, Verifiable Security, Interoperability & Global Adoption).

Working directory: /home/antigravity/nexus-omega-full
State folder: /home/antigravity/nexus-omega-full/.agents/teamwork/orch_n5_1
Original request file: /home/antigravity/nexus-omega-full/.agents/teamwork/ORIGINAL_REQUEST.md

Read ORIGINAL_REQUEST.md first to get the full requirements. Key rules:
1. Verify actual Git HEAD, branch, and dirty state before assuming baseline `231ad51`.
2. Work on a feature branch. Never force-push. Never overwrite `main` without checking HEAD. Never publish a release without approval.
3. Execute phases in order: N5-A → N5-B → N5-C → N5-D → N5-E → N5-F → N5-G → N5-H → N5-I → N5-J → N5-K → N5-L.
4. Track all acceptance gates N5-G01 through N5-G18 strictly using allowed statuses: PASS, FAIL, BLOCKED, NOT IMPLEMENTED, NOT VERIFIED. Never mark BLOCKED or NOT VERIFIED as PASS.
5. Respect Environment A constraints: Linux 6.18.65, x86_64, unprivileged user, /sys/fs/cgroup is cgroup2fs mounted read-only (dr-xr-xr-x root:root), rootless unshare -Ur works, seccomp-BPF works. Remote GitHub Actions CI run 52933814569 failed due to account billing lock.
6. Keep your `progress.md` and `BRIEFING.md` updated in your state folder `/home/antigravity/nexus-omega-full/.agents/teamwork/orch_n5_1` so the Sentinel can monitor your progress.
7. Coordinate subagents cleanly with explicit file ownership, acceptance criteria, and verification requirements.
8. When all milestones are complete (or blocked with documented evidence), produce `docs/N5_FINAL_REPORT.md` and send a completion message back to the Sentinel. Do NOT claim victory on gates that are BLOCKED or NOT VERIFIED.

# NEXUS Ω Packaging & Deployment

Docker / OCI is an **optional packaging target** only — NEXUS Ω Core does not depend on Docker Engine.

## Build (Multi-stage)
```bash
docker build -f deploy/Dockerfile.nexus -t nexus-omega:local .
```

## Run (Non-root, Read-only rootfs, `no-new-privileges`)
```bash
docker compose -f deploy/nexus-compose.example.yml up -d
```

## Native (No Docker required)
```bash
bash scripts/release.sh
```
Outputs verified release binaries and `SHA256SUMS` under `dist/`.

# Local Legura PostgreSQL pilot

This is an isolated Windows smoke test, not a supported database switch for an existing Legura installation. It runs Legura's real setup action and setup loader, a PostgreSQL identity migration, and the existing Pages migration. The fixture uses a minimal plain-text editor and public renderer. It does not load media, plugins, the production admin, or backups.

Run in a fresh PowerShell process with PostgreSQL binaries and Axonyx tools available locally. The CLI must include `db pull --schema` (framework PR #477).

```powershell
pwsh -NoProfile -File scripts/pilot-postgres.ps1 `
  -PgBin F:/path/to/pgsql/bin `
  -AxCli F:/path/to/cargo-axonyx.exe `
  -Scaffold F:/path/to/create-axonyx.exe `
  -Scratch F:/Temp
```

The script creates a fresh loopback-only PostgreSQL cluster, puts the database tables in the `legura` schema, and starts a compiled pilot server bound to `127.0.0.1`. It verifies HTTP installation, owner-only page writes, anonymous list and detail filtering, and persistence after restarting both processes. It stops both processes and retains the scratch directory and logs for inspection. No existing installation, hosted database, or publication credentials are required.

# PostgreSQL development

The PostgreSQL baseline is for a **new local database**. It is not a supported switch for existing Legura installations, a SQLite data importer, or a production installation guide. Do not point the CMS at PostgreSQL yet: the native services and maintenance commands still use SQLite.

SQLite continues to use `db/migrations` with its existing history. `db/postgres-migrations` is a separate ledger for new PostgreSQL databases. Do not apply both directories to the same database. The baseline includes the product tables, seeded settings, account and media constraints, and the PostgreSQL session-store schema that Axonyx expects.

## Verify the baseline on Windows

Run the smoke test in a new PowerShell process, passing local PostgreSQL binaries and the Axonyx CLI. It starts its own loopback cluster, provisions a `legura` schema, applies the baseline twice, tests its behavior, and verifies rollback and reapplication. It stops the cluster and retains the scratch log. It does not use your `.env` or an existing database.

```powershell
pwsh -NoProfile -File tests/postgres-baseline.ps1 `
  -PgBin F:/path/to/pgsql/bin `
  -AxCli F:/path/to/cargo-axonyx.exe `
  -Scratch F:/Temp
```

## Before switching the application

- Route the native modules through PostgreSQL repositories instead of opening the SQLite file. Keep authorization and related writes in the same transaction; do not silently disable plugins or media on PostgreSQL.
- Audit raw SQL and case-insensitive credential lookups. Typed Axonyx queries already use the selected driver, but raw SQL retains database-specific syntax.
- Verify setup and all supported admin/public flows with the actual compiled server, then add PostgreSQL backup, restore and recovery procedures. Media bytes can still live in the configured object storage; their catalog and access rules belong in PostgreSQL.

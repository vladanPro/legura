# PostgreSQL development

The PostgreSQL profile is for a **new local installation** using the compiled server, a direct loopback connection, and the `legura` schema as the role's search path. It is not a switch for an existing installation, a SQLite data importer, or a production installation guide. PostgreSQL mode does not open a SQLite database. SQLite remains the default for the existing installer and maintenance tools.

SQLite continues to use `db/migrations` with its existing history. `db/postgres-migrations` is a separate ledger for new PostgreSQL databases. Do not apply both directories to the same database. The baseline includes the product tables, seeded settings, account and media constraints, and the PostgreSQL session-store schema that Axonyx expects.

## Verify the baseline on Windows

Run the smoke test in a new PowerShell process, passing local PostgreSQL binaries and the Axonyx CLI. It starts its own loopback cluster, provisions a `legura` schema, applies the baseline twice, tests its behavior, and verifies rollback and reapplication. It stops the cluster and retains the scratch log. It does not use your `.env` or an existing database.

```powershell
pwsh -NoProfile -File tests/postgres-baseline.ps1 `
  -PgBin F:/path/to/pgsql/bin `
  -AxCli F:/path/to/cargo-axonyx.exe `
  -Scratch F:/Temp
```

## Verify the real CMS

Add `-Cms` to the same command from a dedicated checkout without any `.env` files. The smoke builds the regular Legura app and starts it against the test database. It uses temporary private disk storage, while metadata and permissions use the PostgreSQL catalog. The app and PostgreSQL processes are stopped at the end. Use `-BuildTarget` with a dedicated absolute Cargo target path to reuse build artifacts between smoke runs.

For the native PostgreSQL path, use `AX_SECRET_DB_DIALECT=postgres`, `AX_SECRET_DB_TRANSPORT=direct`, and a PostgreSQL URL with an IP loopback host and `sslmode=disable`; remote targets are intentionally rejected. Set the database role's `search_path` to `legura` and run `cargo ax db migrate --dir db/postgres-migrations` before starting the server. Do not use the existing SQLite `local.ps1` launcher for this profile.

Before offering PostgreSQL as a production installation option, verify the complete role and content matrix, add remote TLS configuration, and provide backup, restore and offline account recovery for the PostgreSQL database and media together.

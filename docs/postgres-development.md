# PostgreSQL development

The PostgreSQL profile uses the compiled server, a direct connection, and the `legura` schema as the role's search path. PostgreSQL mode does not open a SQLite database. To move an existing installation, use the separate offline [SQLite migration](#migrate-an-existing-sqlite-installation) into a new database rather than switching the driver in place. This is not a production installation guide. SQLite remains the default for the existing installer and maintenance tools.

SQLite continues to use `db/migrations` with its existing history. `db/postgres-migrations` is a separate ledger for new PostgreSQL databases. Do not apply both directories to the same database. The baseline includes the product tables, seeded settings, account and media constraints, and the PostgreSQL session-store schema that Axonyx expects.

## Verify the baseline locally

Run the smoke test in a new PowerShell process, passing local PostgreSQL binaries and the Axonyx CLI. It starts its own loopback cluster, provisions a `legura` schema, applies the baseline twice, tests its behavior, and verifies rollback and reapplication. It stops the cluster and retains the scratch log. It does not use your `.env` or an existing database.

```powershell
pwsh -NoProfile -File tests/postgres-baseline.ps1 `
  -PgBin F:/path/to/pgsql/bin `
  -AxCli F:/path/to/cargo-axonyx.exe `
  -Scratch F:/Temp
```

## Verify the real CMS

Add `-Cms` to the same command from a dedicated checkout without any `.env` files. The smoke builds the regular Legura app and starts it against the test database. It uses temporary private disk storage, while metadata and permissions use the PostgreSQL catalog. The app and PostgreSQL processes are stopped at the end. Use `-BuildTarget` with a dedicated absolute Cargo target path to reuse build artifacts between smoke runs.

For the native PostgreSQL path, use `AX_SECRET_DB_DIALECT=postgres`, `AX_SECRET_DB_TRANSPORT=direct`, and either an IP loopback URL with `sslmode=disable` or a URL with `sslmode=verify-full&sslrootcert=<URL-encoded-path-to-PEM-CA>`. The TLS profile requires an explicit CA file and accepts only those two query parameters. The URL host must match the server certificate. Set the database role's `search_path` to `legura` and run `cargo ax db migrate --dir db/postgres-migrations` before starting the server. Do not use the existing SQLite `local.ps1` launcher for either profile.

For an isolated TLS rehearsal, add `-Cms -TlsOpenSsl <path-to-openssl>` to the local smoke command without any recovery or migration flags. It generates disposable certificates, requires TLS on the cluster, checks that the published Axonyx CLI can apply and roll back migrations over verified TLS, and tests CMS startup and content with the trusted CA as well as rejection of a different CA and a name mismatch. Offline backup, restore, and SQLite migration remain loopback-only without TLS.

Legura CI runs this rehearsal as **Local PostgreSQL Verified TLS** on Ubuntu with PostgreSQL 16 and the published Axonyx CLI. It is separate from the backup and restore job and does not require external databases or secrets.

## Back up and rehearse recovery

Use the `legura-maintenance` binary with local PostgreSQL client tools from the server's major version. Stop the CMS and all other database and media writers first. `--offline` confirms that operator step; it does not stop a process. Use a private parent directory for the bundle and restored media, especially on Windows where access controls are inherited.

Set the source connection in `AX_SECRET_DB_URL` and `AX_SECRET_DB_DIALECT=postgres` before backup. For restore, connect to a local maintenance database on the destination server with a role allowed to create a database. Do not put the password in the command arguments.

```text
legura-maintenance postgres-backup <pg-bin> <store-id> <private-media-dir> <new-bundle-dir> --offline
legura-maintenance postgres-verify <bundle-dir>
legura-maintenance postgres-restore <pg-bin> <bundle-dir> <new-db-name> <new-private-media-dir> --offline
```

The bundle contains a custom PostgreSQL dump and the exact media files referenced by its catalog. Pending media cleanup must be resolved before backup. The bundle does not contain live session rows, server roles, configuration or session secrets. Protect it as private data: it contains unpublished content and password hashes. Checksums verify integrity, not authenticity; restore only trusted Legura backups.

Restore never overwrites a database or directory. If it fails after creating a destination, the partial destination stays inactive for inspection; use a new name and directory to retry. A successful restore also stays inactive until you explicitly configure the CMS. Keep the same media store ID, set the database as the new app target, and use fresh independent session secrets.

Add `-Cms -Recovery` to the smoke to build Legura, generate a real backup, reject tampering and existing destinations, and boot the CMS on the restored database and media. Legura CI runs the same smoke on Ubuntu with PostgreSQL 16 and the published Axonyx CLI. Before offering PostgreSQL as a production installation option, verify the complete role and content matrix, backup and restore against a remote TLS deployment, and PostgreSQL offline account recovery.

## Migrate an existing SQLite installation

This is a local, offline copy operation. Stop Legura and other writers first. Use an existing SQLite file or a frozen copy that includes committed WAL data, and the private media directory from the same installation. For an installation with no media, provide an existing empty directory. Set the source installation's actual media store ID. The PostgreSQL connection must target a loopback maintenance database with permission to create a new database.

```text
legura-maintenance sqlite-to-postgres <sqlite-file> <store-id> <source-media-dir> <new-db-name> <new-private-media-dir> --offline
```

The importer validates the SQLite snapshot and upgrades **only its temporary copy** when needed. It copies product rows and verified images, preserving IDs, credentials, publication state and media links. It does not import SQLite migration history, sessions, or unreferenced files. Pending media cleanup, unsupported schemas, missing/corrupt images, broken links and existing destinations cause the command to refuse. Use a new name and directory to retry a failed import; partial destinations are left inactive.

After verification, point a separate Legura configuration at the new PostgreSQL database and media directory and use new independent session secrets. Keep the SQLite installation and its media as a rollback source. `-Cms -Migration` runs a real SQLite-to-PostgreSQL rehearsal locally, including login, draft privacy and private/public media access. The Ubuntu CI job runs both rehearsals with `-Cms -Recovery -Migration` on the same isolated PostgreSQL cluster, with separate destination databases and media directories.

Add `-Cms -MigrationRecovery` to the local smoke command to test the entire chain on the same fixture: migrate the SQLite site and image, verify a backup of the migrated PostgreSQL database and media, then restore to another new database and directory. The test boots the restored site, checks image bytes against the SQLite source, and confirms that the public post image, private draft, and owner login still work but live sessions were not transferred. It also checks that the original SQLite file and image are unchanged.
